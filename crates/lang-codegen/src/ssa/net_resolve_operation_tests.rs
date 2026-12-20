//! SPEC-1032（NET3）：`Resolve` 的类型合同、loan 边界与渲染。`Resolve` 是第一个借用 String 的网络
//! 原语：主机名必须是 String 的共享 loan，地址数组必须是 `Array<UByte>` 的独占 loan，两者调用时都活跃；
//! 结果为 Long，不取 token。SPEC-1045 的 `ResolveTimed` 取同样的两个 loan，再取一个 Long 截止时间。
use super::{
    model::{
        EntityType, LoanKind, NetCall, Operation, Program, ScalarConstant, SequentialContainerKind,
        SsaTypeKind, TerminatorKind,
    },
    net_operation_tests::{append, borrow, end, origin, value},
    render::render_program,
    verify::{VerifyErrorKind, verify_program},
};
use crate::test_support::diagnostics::assert_diagnostic;

/// `shape == broken` 时取 `bad`，否则取 `good`。
fn pick<T>(shape: &str, broken: &str, bad: T, good: T) -> T {
    if shape == broken { bad } else { good }
}

/// 字面量主机名（共享借）→ 地址数组（独占借）→ resolve → 归还 → 释放；`shape` 指定一处破坏。
/// `timed` 时改为 SPEC-1045 的 `ResolveTimed`，截止时间是一个 Long 常量（`int-deadline` 时为 Int）。
fn resolve_program(shape: &str) -> Program {
    resolve_program_with(shape, false)
}

fn resolve_program_with(shape: &str, timed: bool) -> Program {
    let origin = origin();
    let mut program = Program::default();
    let id = program.add_module("net");
    let module = program.module_mut(id).unwrap();
    let string = module.add_string_owner_type();
    let byte = module.intern_type(SsaTypeKind::Integer {
        bits: 8,
        signed: false,
    });
    let long = module.intern_type(SsaTypeKind::Integer {
        bits: 64,
        signed: true,
    });
    let int = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let bytes = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::Array,
        element: byte,
    });
    let id = module
        .add_function("main", Vec::new(), origin.clone())
        .unwrap();
    let function = module.function_mut(id).unwrap();
    let entry = function.add_block(Vec::new(), origin.clone()).unwrap();
    let host = value(
        append(
            function,
            entry,
            Operation::StringLiteral {
                string,
                bytes: b"localhost".to_vec(),
            },
            vec![EntityType::Value(string)],
            &origin,
        )[0],
    );
    let array = |function: &mut super::model::Function| {
        value(
            append(
                function,
                entry,
                Operation::ContainerConstruct {
                    container: bytes,
                    elements: vec![],
                },
                vec![EntityType::Value(bytes)],
                &origin,
            )[0],
        )
    };
    let raw = array(function);
    let other = array(function);
    let name = if shape == "host-bytes" {
        borrow(function, entry, other, (bytes, LoanKind::Shared), &origin)
    } else {
        borrow(
            function,
            entry,
            host,
            (
                string,
                pick(
                    shape,
                    "host-exclusive",
                    LoanKind::Exclusive,
                    LoanKind::Shared,
                ),
            ),
            &origin,
        )
    };
    let out = borrow(
        function,
        entry,
        raw,
        (
            bytes,
            pick(shape, "raw-shared", LoanKind::Shared, LoanKind::Exclusive),
        ),
        &origin,
    );
    if shape == "raw-ended" {
        end(function, entry, out, &origin);
    }
    let call = if timed {
        let deadline = value(
            append(
                function,
                entry,
                Operation::Constant(ScalarConstant::Integer(1)),
                vec![EntityType::Value(pick(shape, "int-deadline", int, long))],
                &origin,
            )[0],
        );
        NetCall::ResolveTimed {
            host: name,
            raw: out,
            deadline,
        }
    } else {
        NetCall::Resolve {
            host: name,
            raw: out,
        }
    };
    append(
        function,
        entry,
        Operation::Net(call),
        vec![EntityType::Value(pick(shape, "int-result", int, long))],
        &origin,
    );
    if shape != "raw-ended" {
        end(function, entry, out, &origin);
    }
    end(function, entry, name, &origin);
    for owner in [host, raw, other] {
        append(function, entry, Operation::Drop { owner }, vec![], &origin);
    }
    function
        .set_terminator(entry, TerminatorKind::Return { values: vec![] }, origin)
        .unwrap();
    program
}

#[test]
fn resolve_verifies_and_renders_deterministically() {
    let program = resolve_program("");
    verify_program(&program).unwrap_or_else(|errors| panic!("{errors:?}"));
    let rendered = render_program(&program);
    assert!(rendered.contains("net.resolve "), "{rendered}");
    assert_eq!(rendered, render_program(&resolve_program("")));
}

#[test]
fn resolve_contract_rejects_wrong_loans_and_results() {
    for shape in ["host-exclusive", "host-bytes", "raw-shared", "int-result"] {
        let errors = verify_program(&resolve_program(shape)).expect_err(shape);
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
fn resolve_needs_a_live_array_loan() {
    let errors = verify_program(&resolve_program("raw-ended")).expect_err("ended raw loan");
    assert_diagnostic!(
        errors
            .errors
            .iter()
            .any(|error| matches!(error.kind, VerifyErrorKind::LoanInactive { .. })),
        "{errors:?}"
    );
}

/// SPEC-1045：`ResolveTimed` 与 `Resolve` 的 loan 规则相同，截止时间必须是 Long。
#[test]
fn resolve_timed_verifies_and_rejects_like_resolve() {
    let program = resolve_program_with("", true);
    verify_program(&program).unwrap_or_else(|errors| panic!("{errors:?}"));
    let rendered = render_program(&program);
    assert!(rendered.contains("net.resolve_timed "), "{rendered}");
    assert_eq!(rendered, render_program(&resolve_program_with("", true)));
    for shape in [
        "host-exclusive",
        "host-bytes",
        "raw-shared",
        "int-result",
        "int-deadline",
    ] {
        let errors = verify_program(&resolve_program_with(shape, true)).expect_err(shape);
        assert_diagnostic!(
            errors
                .errors
                .iter()
                .any(|error| matches!(error.kind, VerifyErrorKind::OperationContract { .. })),
            "{shape}: {errors:?}"
        );
    }
    let errors =
        verify_program(&resolve_program_with("raw-ended", true)).expect_err("ended raw loan");
    assert_diagnostic!(
        errors
            .errors
            .iter()
            .any(|error| matches!(error.kind, VerifyErrorKind::LoanInactive { .. })),
        "{errors:?}"
    );
}
