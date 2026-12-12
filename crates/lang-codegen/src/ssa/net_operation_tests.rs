//! SPEC-0927：`Operation::Net` 的类型合同、`NetHandle` 的 MoveOnly 所有权与渲染。
use lang_frontend::source::SourceMap;

use super::{
    model::{
        BlockId, EntityId, EntityType, Function, NetCall, Operation, Origin, Program,
        ScalarConstant, SsaTypeId, SsaTypeKind, TerminatorKind, ValueId,
    },
    render::render_program,
    verify::{VerifyErrorKind, verify_program},
};
use crate::test_support::diagnostics::assert_diagnostic;

fn origin() -> Origin {
    let mut sources = SourceMap::default();
    let source = sources
        .add_source("net.ko", "fun main(): Unit")
        .expect("source");
    Origin::Source(sources.span(source, 0, 3).expect("span"))
}

fn append(
    function: &mut Function,
    block: BlockId,
    operation: Operation,
    results: Vec<EntityType>,
    origin: &Origin,
) -> Vec<EntityId> {
    function
        .append_instruction(block, operation, results, origin.clone())
        .expect("instruction")
        .1
}

fn value(entity: EntityId) -> ValueId {
    let EntityId::Value(value) = entity else {
        panic!("expected value")
    };
    value
}

struct Types {
    long: SsaTypeId,
    int: SsaTypeId,
    handle: SsaTypeId,
}

/// 一段 open → adopt → localAddr → close 的函数；`shape` 指定一处破坏。
fn net_program(shape: &str) -> Program {
    let origin = origin();
    let mut program = Program::default();
    let id = program.add_module("net");
    let module = program.module_mut(id).unwrap();
    let types = Types {
        long: module.intern_type(SsaTypeKind::Integer {
            bits: 64,
            signed: true,
        }),
        int: module.intern_type(SsaTypeKind::Integer {
            bits: 32,
            signed: true,
        }),
        handle: module.intern_type(SsaTypeKind::NetHandle),
    };
    let id = module
        .add_function("main", Vec::new(), origin.clone())
        .unwrap();
    let function = module.function_mut(id).unwrap();
    let entry = function.add_block(Vec::new(), origin.clone()).unwrap();
    let constant = |function: &mut Function, ty: SsaTypeId, number: i128| {
        value(
            append(
                function,
                entry,
                Operation::Constant(ScalarConstant::Integer(number)),
                vec![EntityType::Value(ty)],
                &origin,
            )[0],
        )
    };
    let high = constant(function, types.long, 0);
    let low = constant(function, types.long, 0x7f00_0001);
    let family_port = constant(
        function,
        if shape == "open-long-port" {
            types.long
        } else {
            types.int
        },
        4 << 16,
    );
    let part = constant(
        function,
        if shape == "local-long-part" {
            types.long
        } else {
            types.int
        },
        0,
    );
    let fd = value(
        append(
            function,
            entry,
            Operation::Net(NetCall::TcpOpen {
                high,
                low,
                family_port,
            }),
            vec![EntityType::Value(types.long)],
            &origin,
        )[0],
    );
    let handle = value(
        append(
            function,
            entry,
            Operation::Net(NetCall::Adopt { descriptor: fd }),
            vec![EntityType::Value(if shape == "adopt-long" {
                types.long
            } else {
                types.handle
            })],
            &origin,
        )[0],
    );
    append(
        function,
        entry,
        Operation::Net(NetCall::LocalAddr {
            descriptor: if shape == "local-handle" { handle } else { fd },
            part,
        }),
        vec![EntityType::Value(types.long)],
        &origin,
    );
    match shape {
        "drop" => {
            append(
                function,
                entry,
                Operation::Drop { owner: handle },
                vec![],
                &origin,
            );
        }
        "close-descriptor" => {
            append(
                function,
                entry,
                Operation::Net(NetCall::Close { handle: fd }),
                vec![EntityType::Value(types.int)],
                &origin,
            );
            append(
                function,
                entry,
                Operation::Drop { owner: handle },
                vec![],
                &origin,
            );
        }
        _ => {
            let closes = if shape == "close-twice" { 2 } else { 1 };
            for _ in 0..closes {
                append(
                    function,
                    entry,
                    Operation::Net(NetCall::Close { handle }),
                    vec![EntityType::Value(types.int)],
                    &origin,
                );
            }
        }
    }
    function
        .set_terminator(entry, TerminatorKind::Return { values: vec![] }, origin)
        .unwrap();
    program
}

#[test]
fn net_operations_verify_and_render_deterministically() {
    for shape in ["", "drop"] {
        let program = net_program(shape);
        verify_program(&program).unwrap_or_else(|errors| panic!("{shape}: {errors:?}"));
    }
    let rendered = render_program(&net_program(""));
    for name in [
        "net.tcp_open ",
        "net.adopt ",
        "net.local_addr ",
        "net.close ",
        "net_handle",
    ] {
        assert!(rendered.contains(name), "{name} missing in:\n{rendered}");
    }
    assert_eq!(rendered, render_program(&net_program("")));
}

#[test]
fn net_operation_contract_rejects_wrong_scalar_and_token_types() {
    for shape in [
        "open-long-port",
        "adopt-long",
        "local-long-part",
        "local-handle",
        "close-descriptor",
    ] {
        let errors = verify_program(&net_program(shape)).expect_err(shape);
        assert_diagnostic!(
            errors
                .errors
                .iter()
                .any(|error| matches!(error.kind, VerifyErrorKind::OperationContract { .. })),
            "{shape}: {errors:?}"
        );
    }
}

#[test]
fn net_close_consumes_the_move_only_token() {
    let errors = verify_program(&net_program("close-twice")).expect_err("close twice");
    assert_diagnostic!(
        errors
            .errors
            .iter()
            .any(|error| matches!(error.kind, VerifyErrorKind::ValueUnavailable { .. })),
        "{errors:?}"
    );
}
