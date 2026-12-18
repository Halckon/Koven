//! SPEC-0992（NET2）：`UdpOpen`、`SendTo` 与 `ReceiveFrom` 的类型合同、loan 边界与渲染。
//! `ReceiveFrom` 是第一个同时取两个独占数组 loan 的网络原语：两者必须是不同的、调用时活跃的
//! 独占 loan；同一数组的第二个独占借用由所有权 verifier 拒绝。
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

/// open → adopt → sendTo（共享借 token 与数组）→ receiveFrom（共享借 token，独占借两个数组）→
/// 归还 → close；`shape` 指定一处破坏。
fn datagram_program(shape: &str) -> Program {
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
    let constant = |function: &mut super::model::Function, ty, number: i128| {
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
    let high = constant(function, pick(shape, "send-int-high", int, long), 0);
    let low = constant(function, long, 0x7f00_0001);
    let family_port = constant(
        function,
        pick(shape, "send-int-port", int, long),
        (4 << 16) | 9,
    );
    let open_high = constant(function, long, 0);
    let fd = value(
        append(
            function,
            entry,
            Operation::Net(NetCall::UdpOpen {
                high: open_high,
                low,
                family_port,
            }),
            vec![EntityType::Value(pick(shape, "open-int-result", int, long))],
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
    let payload = array(function);
    let buffer = array(function);
    let raw = array(function);
    let token = borrow(
        function,
        entry,
        handle,
        (handle_type, LoanKind::Shared),
        &origin,
    );
    let shared = borrow(
        function,
        entry,
        payload,
        (
            bytes,
            pick(
                shape,
                "send-exclusive-bytes",
                LoanKind::Exclusive,
                LoanKind::Shared,
            ),
        ),
        &origin,
    );
    append(
        function,
        entry,
        Operation::Net(NetCall::SendTo {
            handle: token,
            bytes: shared,
            high,
            low,
            family_port,
        }),
        vec![EntityType::Value(pick(shape, "send-int-result", int, long))],
        &origin,
    );
    end(function, entry, shared, &origin);
    let into = borrow(
        function,
        entry,
        buffer,
        (
            bytes,
            pick(
                shape,
                "receive-shared-buffer",
                LoanKind::Shared,
                LoanKind::Exclusive,
            ),
        ),
        &origin,
    );
    // 地址数组：正常为另一数组的独占 loan；`receive-aliased` 再独占借同一个调用方数组。
    let address_owner = pick(shape, "receive-aliased", buffer, raw);
    let address = borrow(
        function,
        entry,
        address_owner,
        (
            bytes,
            pick(
                shape,
                "receive-shared-raw",
                LoanKind::Shared,
                LoanKind::Exclusive,
            ),
        ),
        &origin,
    );
    if shape == "receive-ended-buffer" {
        end(function, entry, into, &origin);
    }
    append(
        function,
        entry,
        Operation::Net(NetCall::ReceiveFrom {
            handle: token,
            buffer: into,
            raw: if shape == "receive-same-loan" {
                into
            } else {
                address
            },
        }),
        vec![EntityType::Value(pick(
            shape,
            "receive-int-result",
            int,
            long,
        ))],
        &origin,
    );
    end(function, entry, address, &origin);
    if shape != "receive-ended-buffer" {
        end(function, entry, into, &origin);
    }
    end(function, entry, token, &origin);
    for owner in [payload, buffer, raw] {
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
fn datagram_operations_verify_and_render_deterministically() {
    let program = datagram_program("");
    verify_program(&program).unwrap_or_else(|errors| panic!("{errors:?}"));
    let rendered = render_program(&program);
    for name in ["net.udp_open ", "net.send_to ", "net.receive_from "] {
        assert!(rendered.contains(name), "{name} missing in:\n{rendered}");
    }
    assert_eq!(rendered, render_program(&datagram_program("")));
}

#[test]
fn datagram_contract_rejects_wrong_scalars_loans_and_results() {
    for shape in [
        "open-int-result",
        "send-int-high",
        "send-int-port",
        "send-exclusive-bytes",
        "send-int-result",
        "receive-shared-buffer",
        "receive-shared-raw",
        "receive-same-loan",
        "receive-int-result",
    ] {
        let errors = verify_program(&datagram_program(shape)).expect_err(shape);
        assert_diagnostic!(
            errors
                .errors
                .iter()
                .any(|error| matches!(error.kind, VerifyErrorKind::OperationContract { .. })),
            "{shape}: {errors:?}"
        );
    }
}

/// 两个独占数组 loan 都必须在调用时活跃，且不能落在同一数组上。
#[test]
fn receive_from_needs_two_live_disjoint_exclusive_loans() {
    let errors =
        verify_program(&datagram_program("receive-ended-buffer")).expect_err("ended buffer loan");
    assert_diagnostic!(
        errors
            .errors
            .iter()
            .any(|error| matches!(error.kind, VerifyErrorKind::LoanInactive { .. })),
        "{errors:?}"
    );
    let errors =
        verify_program(&datagram_program("receive-aliased")).expect_err("aliased buffer loans");
    assert_diagnostic!(
        errors
            .errors
            .iter()
            .any(|error| matches!(error.kind, VerifyErrorKind::BorrowConflict { .. })),
        "{errors:?}"
    );
}
