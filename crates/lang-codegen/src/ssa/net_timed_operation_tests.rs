//! SPEC-1034（NET3 超时）：`Deadline` 与五个带时限形态的类型合同、loan 边界与渲染。截止时间是
//! Koven Long 值；`ReadTimed`/`ReceiveFromTimed` 独占借用数组（接收的两个数组必须不同），
//! `WriteTimed` 共享借用，token 一律共享借用。SPEC-1044 的 `SendToTimed`/`SendTimed` 同 `WriteTimed`
//! 共享借用数组。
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

/// deadline → connect_timed → adopt → accept/write/send_to/send/read/receive_from（各自借用 token 与
/// 数组）→ close；
/// `shape` 指定一处破坏。
fn timed_program(shape: &str) -> Program {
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
    let result = |broken: &str| EntityType::Value(pick(shape, broken, int, long));
    let timeout = constant(function, pick(shape, "int-timeout", int, long), 1_000_000);
    let computed = value(
        append(
            function,
            entry,
            Operation::Net(NetCall::Deadline { timeout }),
            vec![result("deadline-int-result")],
            &origin,
        )[0],
    );
    let deadline = if shape == "int-deadline" {
        constant(function, int, 1)
    } else {
        computed
    };
    let high = constant(function, long, 0);
    let low = constant(function, long, 0x7f00_0001);
    // SPEC-1033 合流：端点字 `scope << 32 | family << 16 | port` 为 Long；Int 被拒绝。
    let family_port = constant(
        function,
        pick(shape, "connect-int-port", int, long),
        (4 << 16) | 9,
    );
    let start = constant(function, int, 0);
    let stop = constant(function, int, 1);
    let fd = value(
        append(
            function,
            entry,
            Operation::Net(NetCall::TcpConnectTimed {
                high,
                low,
                family_port,
                deadline,
            }),
            vec![result("connect-int-result")],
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
    let array = |function: &mut Function| {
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
    let data = array(function);
    let raw_array = array(function);
    let token_kind = pick(
        shape,
        "exclusive-token",
        LoanKind::Exclusive,
        LoanKind::Shared,
    );
    let token = borrow(function, entry, handle, (handle_type, token_kind), &origin);
    append(
        function,
        entry,
        Operation::Net(NetCall::AcceptTimed {
            handle: token,
            deadline,
        }),
        vec![result("accept-int-result")],
        &origin,
    );
    let shared_kind = pick(
        shape,
        "write-exclusive-bytes",
        LoanKind::Exclusive,
        LoanKind::Shared,
    );
    let shared = borrow(function, entry, data, (bytes, shared_kind), &origin);
    if shape == "ended-shared" {
        end(function, entry, shared, &origin);
    }
    append(
        function,
        entry,
        Operation::Net(NetCall::WriteTimed {
            handle: token,
            bytes: shared,
            start,
            end: stop,
            deadline,
        }),
        vec![result("write-int-result")],
        &origin,
    );
    // SPEC-1044：UDP 发送的带时限形态与 `WriteTimed` 共用同一个共享 loan。
    let send_to_port = constant(
        function,
        pick(shape, "send-to-int-port", int, long),
        (4 << 16) | 9,
    );
    let send_to_deadline = if shape == "send-to-int-deadline" {
        constant(function, int, 1)
    } else {
        deadline
    };
    append(
        function,
        entry,
        Operation::Net(NetCall::SendToTimed {
            handle: token,
            bytes: shared,
            start,
            end: stop,
            high,
            low,
            family_port: send_to_port,
            deadline: send_to_deadline,
        }),
        vec![result("send-to-int-result")],
        &origin,
    );
    let send_start = if shape == "send-long-start" {
        high
    } else {
        start
    };
    append(
        function,
        entry,
        Operation::Net(NetCall::SendTimed {
            handle: token,
            bytes: shared,
            start: send_start,
            end: stop,
            deadline,
        }),
        vec![result("send-int-result")],
        &origin,
    );
    if shape != "ended-shared" {
        end(function, entry, shared, &origin);
    }
    let read_kind = pick(
        shape,
        "read-shared-buffer",
        LoanKind::Shared,
        LoanKind::Exclusive,
    );
    let buffer = borrow(function, entry, data, (bytes, read_kind), &origin);
    append(
        function,
        entry,
        Operation::Net(NetCall::ReadTimed {
            handle: token,
            buffer,
            start,
            end: stop,
            deadline,
        }),
        vec![result("read-int-result")],
        &origin,
    );
    let raw_kind = pick(
        shape,
        "receive-shared-raw",
        LoanKind::Shared,
        LoanKind::Exclusive,
    );
    let raw = borrow(function, entry, raw_array, (bytes, raw_kind), &origin);
    append(
        function,
        entry,
        Operation::Net(NetCall::ReceiveFromTimed {
            handle: token,
            buffer,
            raw: pick(shape, "receive-same-array", buffer, raw),
            deadline,
        }),
        vec![result("receive-int-result")],
        &origin,
    );
    end(function, entry, raw, &origin);
    end(function, entry, buffer, &origin);
    end(function, entry, token, &origin);
    for owner in [data, raw_array] {
        append(function, entry, Operation::Drop { owner }, vec![], &origin);
    }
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
fn timed_operations_verify_and_render_deterministically() {
    let program = timed_program("");
    verify_program(&program).unwrap_or_else(|errors| panic!("{errors:?}"));
    let rendered = render_program(&program);
    for name in [
        "net.deadline ",
        "net.tcp_connect_timed ",
        "net.accept_timed ",
        "net.write_timed ",
        "net.send_to_timed ",
        "net.send_timed ",
        "net.read_timed ",
        "net.receive_from_timed ",
    ] {
        assert!(rendered.contains(name), "{name} missing in:\n{rendered}");
    }
    assert_eq!(rendered, render_program(&timed_program("")));
}

#[test]
fn timed_contract_rejects_wrong_scalars_loans_and_results() {
    for shape in [
        "int-timeout",
        "deadline-int-result",
        "int-deadline",
        "connect-int-result",
        "connect-int-port",
        "exclusive-token",
        "accept-int-result",
        "write-exclusive-bytes",
        "write-int-result",
        "send-to-int-port",
        "send-to-int-deadline",
        "send-to-int-result",
        "send-long-start",
        "send-int-result",
        "read-shared-buffer",
        "read-int-result",
        "receive-shared-raw",
        "receive-same-array",
        "receive-int-result",
    ] {
        let errors = verify_program(&timed_program(shape)).expect_err(shape);
        assert_diagnostic!(
            errors
                .errors
                .iter()
                .any(|error| matches!(error.kind, VerifyErrorKind::OperationContract { .. })),
            "{shape}: {errors:?}"
        );
    }
}

/// 超时原语的数组 loan 必须在调用时活跃。
#[test]
fn timed_operations_need_live_array_loans() {
    let errors = verify_program(&timed_program("ended-shared")).expect_err("ended loan");
    assert_diagnostic!(
        errors
            .errors
            .iter()
            .any(|error| matches!(error.kind, VerifyErrorKind::LoanInactive { .. })),
        "{errors:?}"
    );
}
