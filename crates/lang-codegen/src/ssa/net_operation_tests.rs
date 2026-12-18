//! SPEC-0927：`Operation::Net` 的类型合同、`NetHandle` 的 MoveOnly 所有权、`LocalAddr` 的
//! loan 边界与渲染。
use lang_frontend::source::SourceMap;

use super::{
    model::{
        BlockId, EntityId, EntityType, Function, LoanId, LoanKind, NetCall, Operation, Origin,
        Program, ScalarConstant, SequentialContainerKind, SsaTypeId, SsaTypeKind, TerminatorKind,
        ValueId,
    },
    render::render_program,
    verify::{VerifyErrorKind, verify_program},
};
use crate::test_support::diagnostics::assert_diagnostic;

pub(super) fn origin() -> Origin {
    let mut sources = SourceMap::default();
    let source = sources
        .add_source("net.ko", "fun main(): Unit")
        .expect("source");
    Origin::Source(sources.span(source, 0, 3).expect("span"))
}

pub(super) fn append(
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

pub(super) fn value(entity: EntityId) -> ValueId {
    let EntityId::Value(value) = entity else {
        panic!("expected value")
    };
    value
}

/// 借出 `owner` 的根位置；`ended` 时随即归还。
pub(super) fn borrow(
    function: &mut Function,
    block: BlockId,
    owner: ValueId,
    (target, kind): (SsaTypeId, LoanKind),
    origin: &Origin,
) -> LoanId {
    let EntityId::Place(place) = append(
        function,
        block,
        Operation::RootPlace { owner },
        vec![EntityType::Place(target)],
        origin,
    )[0] else {
        panic!("expected place")
    };
    let EntityId::Loan(loan) = append(
        function,
        block,
        Operation::BorrowBegin { place, kind },
        vec![EntityType::Loan { kind, target }],
        origin,
    )[0] else {
        panic!("expected loan")
    };
    loan
}

pub(super) fn end(function: &mut Function, block: BlockId, loan: LoanId, origin: &Origin) {
    append(
        function,
        block,
        Operation::BorrowEnd { loan },
        vec![],
        origin,
    );
}

struct Types {
    long: SsaTypeId,
    int: SsaTypeId,
    handle: SsaTypeId,
    bytes: SsaTypeId,
}

/// 一段 open → connect → adopt → localAddr、accept、peerAddr、read、write、shutdownWrite（借 token 与数组）
/// → 归还 → close 的函数；`shape` 指定一处破坏。
fn net_program(shape: &str) -> Program {
    let origin = origin();
    let mut program = Program::default();
    let id = program.add_module("net");
    let module = program.module_mut(id).unwrap();
    let byte = module.intern_type(SsaTypeKind::Integer {
        bits: 8,
        signed: false,
    });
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
        bytes: module.intern_type(SsaTypeKind::SequentialContainer {
            kind: SequentialContainerKind::Array,
            element: byte,
        }),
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
        // SPEC-1033：端点字 `scope << 32 | family << 16 | port` 为 Long；Int 被拒绝。
        if shape == "open-int-port" {
            types.int
        } else {
            types.long
        },
        4 << 16,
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
    // NET1：connect 与 open 同一标量合同，返回描述符。
    append(
        function,
        entry,
        Operation::Net(NetCall::TcpConnect {
            high,
            low,
            family_port,
        }),
        vec![EntityType::Value(if shape == "connect-int-result" {
            types.int
        } else {
            types.long
        })],
        &origin,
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
    let raw = value(
        append(
            function,
            entry,
            Operation::ContainerConstruct {
                container: types.bytes,
                elements: vec![],
            },
            vec![EntityType::Value(types.bytes)],
            &origin,
        )[0],
    );
    let token = borrow(
        function,
        entry,
        handle,
        (
            types.handle,
            if shape == "local-exclusive-handle" {
                LoanKind::Exclusive
            } else {
                LoanKind::Shared
            },
        ),
        &origin,
    );
    let buffer = borrow(
        function,
        entry,
        raw,
        (
            types.bytes,
            if shape == "local-shared-raw" {
                LoanKind::Shared
            } else {
                LoanKind::Exclusive
            },
        ),
        &origin,
    );
    if shape == "local-ended" {
        end(function, entry, token, &origin);
    }
    append(
        function,
        entry,
        Operation::Net(NetCall::LocalAddr {
            handle: token,
            raw: buffer,
        }),
        vec![EntityType::Value(if shape == "local-long-result" {
            types.long
        } else {
            types.int
        })],
        &origin,
    );
    // NET1：accept 只共享借用监听 token，返回新描述符。
    append(
        function,
        entry,
        Operation::Net(NetCall::Accept { handle: token }),
        vec![EntityType::Value(if shape == "accept-int-result" {
            types.int
        } else {
            types.long
        })],
        &origin,
    );
    // NET1：peerAddr 与 localAddr 同一合同；read 共享借 token、独占借数组，返回 Long。
    append(
        function,
        entry,
        Operation::Net(NetCall::PeerAddr {
            handle: token,
            raw: buffer,
        }),
        vec![EntityType::Value(if shape == "peer-long-result" {
            types.long
        } else {
            types.int
        })],
        &origin,
    );
    append(
        function,
        entry,
        Operation::Net(NetCall::Read {
            handle: token,
            raw: buffer,
        }),
        vec![EntityType::Value(if shape == "read-int-result" {
            types.int
        } else {
            types.long
        })],
        &origin,
    );
    end(function, entry, buffer, &origin);
    // NET1：write 共享借 token 与数组，偏移为 Int，返回 Long；shutdownWrite 只借 token。
    let shared = borrow(
        function,
        entry,
        raw,
        (
            types.bytes,
            if shape == "write-exclusive-bytes" {
                LoanKind::Exclusive
            } else {
                LoanKind::Shared
            },
        ),
        &origin,
    );
    let offset = constant(
        function,
        if shape == "write-long-offset" {
            types.long
        } else {
            types.int
        },
        0,
    );
    append(
        function,
        entry,
        Operation::Net(NetCall::Write {
            handle: token,
            bytes: shared,
            offset,
        }),
        vec![EntityType::Value(types.long)],
        &origin,
    );
    end(function, entry, shared, &origin);
    append(
        function,
        entry,
        Operation::Net(NetCall::ShutdownWrite { handle: token }),
        vec![EntityType::Value(if shape == "shutdown-long-result" {
            types.long
        } else {
            types.int
        })],
        &origin,
    );
    if shape != "local-ended" && shape != "close-while-borrowed" {
        end(function, entry, token, &origin);
    }
    append(
        function,
        entry,
        Operation::Drop { owner: raw },
        vec![],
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
        "net.tcp_connect ",
        "net.accept ",
        "net.adopt ",
        "net.local_addr ",
        "net.peer_addr ",
        "net.read ",
        "net.write ",
        "net.shutdown_write ",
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
        "open-int-port",
        "adopt-long",
        "local-shared-raw",
        "local-exclusive-handle",
        "local-long-result",
        "close-descriptor",
        "connect-int-result",
        "accept-int-result",
        "peer-long-result",
        "read-int-result",
        "write-exclusive-bytes",
        "write-long-offset",
        "shutdown-long-result",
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

/// C8：`LocalAddr` 只在 token 借用活跃时可调用；借用未归还时 token 不能被 `Close` 消费，
/// 归还后父 owner 仍可关闭（`net_operations_verify_and_render_deterministically` 的正例）。
#[test]
fn net_local_addr_loans_end_before_the_token_is_consumed() {
    let errors = verify_program(&net_program("local-ended")).expect_err("ended token loan");
    assert_diagnostic!(
        errors
            .errors
            .iter()
            .any(|error| matches!(error.kind, VerifyErrorKind::LoanInactive { .. })),
        "{errors:?}"
    );
    let errors =
        verify_program(&net_program("close-while-borrowed")).expect_err("close while borrowed");
    assert_diagnostic!(
        errors
            .errors
            .iter()
            .any(|error| matches!(error.kind, VerifyErrorKind::OwnerLoanConflict { .. })),
        "{errors:?}"
    );
}
