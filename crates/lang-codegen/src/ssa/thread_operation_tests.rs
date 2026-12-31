//! SPEC-0918：`ThreadSpawn`/`ThreadJoin` 的 verifier 合同。
//!
//! 共享捕获借用调用方栈帧，跨线程会悬垂；join 必须交付句柄声明的结果类型。这些约束由
//! verifier 拒绝，而不是在 LLVM 边界才发现。
use lang_frontend::source::SourceMap;

use super::{
    model::{
        ClosureCaptureMode, ClosureCaptureType, EntityId, EntityType, Module, Operation, Origin,
        Program, SsaTypeId, SsaTypeKind, TerminatorKind,
    },
    verify::{VerifyErrorKind, verify_program},
};

fn origin() -> Origin {
    let mut sources = SourceMap::default();
    let source = sources
        .add_source("thread-ssa.ko", "thread(move { value })")
        .expect("test source must be unique");
    Origin::Source(sources.span(source, 0, 6).expect("test span must be valid"))
}

/// 一个以闭包值为参数的函数：spawn、join（结果类型为 `joined`），返回 `returned`。
fn spawn_and_join(capture: ClosureCaptureMode, joined_is_result: bool) -> Program {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("threads");
    let module: &mut Module = program.module_mut(module_id).expect("module must exist");
    let integer = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let boolean = module.intern_type(SsaTypeKind::Boolean);
    let environment_field = match capture {
        ClosureCaptureMode::Owned => integer,
        ClosureCaptureMode::Shared => module
            .add_shared_reference_type(integer)
            .expect("shared reference must be local"),
        ClosureCaptureMode::Exclusive => module
            .add_exclusive_reference_type(integer)
            .expect("exclusive reference must be local"),
    };
    let environment = module
        .add_aggregate_type("Env", vec![environment_field])
        .expect("environment must be valid");
    let closure = module
        .add_concrete_closure_type(
            "Body",
            Vec::new(),
            vec![integer],
            environment,
            vec![ClosureCaptureType {
                mode: capture,
                ty: integer,
            }],
        )
        .expect("closure must be valid");
    let thread = module.intern_type(SsaTypeKind::Thread { result: integer });
    let joined: SsaTypeId = if joined_is_result { integer } else { boolean };
    let id = module
        .add_function("spawn_and_join", vec![joined], origin.clone())
        .expect("function must be valid");
    let function = module.function_mut(id).expect("function must exist");
    let entry = function
        .add_block(vec![EntityType::Value(closure)], origin.clone())
        .expect("entry must be valid");
    let EntityId::Value(body) = function.block(entry).expect("entry").parameters[0] else {
        panic!("closure parameter must be a value");
    };
    let (_, spawned) = function
        .append_instruction(
            entry,
            Operation::ThreadSpawn { closure: body },
            vec![EntityType::Value(thread)],
            origin.clone(),
        )
        .expect("spawn must append");
    let EntityId::Value(handle) = spawned[0] else {
        panic!("spawn must produce a value");
    };
    let (_, joined_values) = function
        .append_instruction(
            entry,
            Operation::ThreadJoin { thread: handle },
            vec![EntityType::Value(joined)],
            origin.clone(),
        )
        .expect("join must append");
    let EntityId::Value(result) = joined_values[0] else {
        panic!("join must produce a value");
    };
    function
        .set_terminator(
            entry,
            TerminatorKind::Return {
                values: vec![result],
            },
            origin,
        )
        .expect("return must be valid");
    program
}

fn operation_contract_rejected(program: &Program) -> bool {
    verify_program(program)
        .expect_err("program must fail verification")
        .errors
        .iter()
        .any(|error| matches!(error.kind, VerifyErrorKind::OperationContract { .. }))
}

#[test]
fn owned_closure_spawn_and_join_verify() {
    verify_program(&spawn_and_join(ClosureCaptureMode::Owned, true))
        .expect("an owned-capture closure may cross threads and join yields its result");
}

#[test]
fn shared_capture_cannot_cross_threads() {
    assert!(operation_contract_rejected(&spawn_and_join(
        ClosureCaptureMode::Shared,
        true
    )));
}

#[test]
fn join_must_deliver_the_declared_result_type() {
    assert!(operation_contract_rejected(&spawn_and_join(
        ClosureCaptureMode::Owned,
        false
    )));
}
