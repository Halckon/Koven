//! SPEC-1031（NET3）：`UdpConnect`、`WriteRange`、`ReadRange`、`SendToRange` 与 `Send` 的类型合同、
//! loan 边界与渲染。区间端点是 Koven Int 值；`ReadRange` 独占借用数组，其余区间形态共享借用。
use super::{
    model::{
        EntityType, Function, LoanKind, NetCall, Operation, Program, ScalarConstant,
        SequentialContainerKind, SsaTypeKind, TerminatorKind,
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

/// connect → adopt → 四个区间原语（各自借用 token 与数组）→ close；`shape` 指定一处破坏。
fn range_program(shape: &str) -> Program {
    let origin = origin();
    let mut program = Program::default();
    let id = program.add_module("net");
    let module = program.module_mut(id).unwrap();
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
    let handle_type = module.intern_type(SsaTypeKind::NetHandle);
    let bytes = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::Array,
        element: byte,
    });
    let id = module
        .add_function("main", Vec::new(), origin.clone())
        .unwrap();
    let function = module.function_mut(id).unwrap();
    let entry = function.add_block(Vec::new(), origin.clone()).unwrap();
    let constant = |function: &mut Function, ty, number: i128| {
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
    let high = constant(function, pick(shape, "connect-int-high", int, long), 0);
    let low = constant(function, long, 0x7f00_0001);
    let family_port = constant(
        function,
        pick(shape, "connect-int-port", int, long),
        (4 << 16) | 9,
    );
    let start = constant(function, pick(shape, "long-start", long, int), 0);
    let stop = constant(function, pick(shape, "long-end", long, int), 1);
    let fd = value(
        append(
            function,
            entry,
            Operation::Net(NetCall::UdpConnect {
                high,
                low,
                family_port,
            }),
            vec![EntityType::Value(pick(
                shape,
                "connect-int-result",
                int,
                long,
            ))],
            &origin,
        )[0],
    );
    let handle = value(
        append(
            function,
            entry,
            Operation::Net(NetCall::Adopt { descriptor: fd }),
            vec![EntityType::Value(handle_type)],
            &origin,
        )[0],
    );
    let array = value(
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
    );
    let result = |broken: &str| EntityType::Value(pick(shape, broken, int, long));
    let token = borrow(
        function,
        entry,
        handle,
        (handle_type, LoanKind::Shared),
        &origin,
    );
    let shared_kind = pick(
        shape,
        "shared-exclusive",
        LoanKind::Exclusive,
        LoanKind::Shared,
    );
    let shared = borrow(function, entry, array, (bytes, shared_kind), &origin);
    if shape == "ended-shared" {
        end(function, entry, shared, &origin);
    }
    for (call, broken) in [
        (
            NetCall::WriteRange {
                handle: token,
                bytes: shared,
                start,
                end: stop,
            },
            "write-int-result",
        ),
        (
            NetCall::SendToRange {
                handle: token,
                bytes: shared,
                start,
                end: stop,
                high: low,
                low,
                family_port,
            },
            "send-to-int-result",
        ),
        (
            NetCall::Send {
                handle: token,
                bytes: shared,
                start,
                end: stop,
            },
            "send-int-result",
        ),
    ] {
        append(
            function,
            entry,
            Operation::Net(call),
            vec![result(broken)],
            &origin,
        );
    }
    if shape != "ended-shared" {
        end(function, entry, shared, &origin);
    }
    let exclusive_kind = pick(
        shape,
        "read-shared-buffer",
        LoanKind::Shared,
        LoanKind::Exclusive,
    );
    let buffer = borrow(function, entry, array, (bytes, exclusive_kind), &origin);
    append(
        function,
        entry,
        Operation::Net(NetCall::ReadRange {
            handle: token,
            buffer,
            start,
            end: stop,
        }),
        vec![result("read-int-result")],
        &origin,
    );
    end(function, entry, buffer, &origin);
    end(function, entry, token, &origin);
    append(
        function,
        entry,
        Operation::Drop { owner: array },
        vec![],
        &origin,
    );
    append(
        function,
        entry,
        Operation::Net(NetCall::Close { handle }),
        vec![EntityType::Value(int)],
        &origin,
    );
    function
        .set_terminator(entry, TerminatorKind::Return { values: vec![] }, origin)
        .unwrap();
    program
}

#[test]
fn range_and_connected_operations_verify_and_render_deterministically() {
    let program = range_program("");
    verify_program(&program).unwrap_or_else(|errors| panic!("{errors:?}"));
    let rendered = render_program(&program);
    for name in [
        "net.udp_connect ",
        "net.write_range ",
        "net.send_to_range ",
        "net.send ",
        "net.read_range ",
    ] {
        assert!(rendered.contains(name), "{name} missing in:\n{rendered}");
    }
    assert_eq!(rendered, render_program(&range_program("")));
}

#[test]
fn range_contract_rejects_wrong_scalars_loans_and_results() {
    for shape in [
        "connect-int-high",
        "connect-int-port",
        "connect-int-result",
        "long-start",
        "long-end",
        "shared-exclusive",
        "write-int-result",
        "send-to-int-result",
        "send-int-result",
        "read-shared-buffer",
        "read-int-result",
    ] {
        let errors = verify_program(&range_program(shape)).expect_err(shape);
        assert_diagnostic!(
            errors
                .errors
                .iter()
                .any(|error| matches!(error.kind, VerifyErrorKind::OperationContract { .. })),
            "{shape}: {errors:?}"
        );
    }
}

/// 区间原语的数组 loan 必须在调用时活跃。
#[test]
fn range_operations_need_live_array_loans() {
    let errors = verify_program(&range_program("ended-shared")).expect_err("ended loan");
    assert_diagnostic!(
        errors
            .errors
            .iter()
            .any(|error| matches!(error.kind, VerifyErrorKind::LoanInactive { .. })),
        "{errors:?}"
    );
}
