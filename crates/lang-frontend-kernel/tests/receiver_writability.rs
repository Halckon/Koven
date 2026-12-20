//! 不可变 handle 上的 Inout receiver（字段级 place 提案 K3）。Guide 08：普通 class 的不可变 handle 可在
//! owner 可独占时调用 Inout method，callee 修改的是 payload 而非 handle（前端 `is_mutable_receiver_place`，
//! L0134）。宿主以 `Argument.receiver` 标出普通 class handle 的 Inout receiver：只要求根能力不是 `Shared`，
//! 不要求根可变。其余 receiver 与显式 `&parser` 不带标志，仍按整根可变性判定（Guide 10 禁止经
//! `&node` 替换整个 handle）。标志只改可写性，不改可用性与借用冲突。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, Field, FieldAccess, FieldPlace, Input, Local, Mode, Op,
    Parameter, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::check_flow;

/// 根的三种能力及其可变性：可变与不可变的拥有局部、Inout 形参槽、Borrow 形参槽。
const ROOTS: [(Root, bool); 4] = [
    (Root::Owned, true),
    (Root::Owned, false),
    (Root::Exclusive, true),
    (Root::Shared, false),
];

fn argument(start: usize, receiver: bool) -> Argument {
    Argument {
        local: 0,
        span: Span {
            start,
            end: start + 3,
        },
        field: None,
        element: None,
        receiver,
        name: None,
    }
}

/// 根槽 0 入口初始化，`before` 之后调用一次；`arguments` 均指向根槽 0，形参依次取 `modes`。
fn input((root, mutable): (Root, bool), before: &[Op], arguments: &[(Mode, bool)]) -> Input {
    let mut statements: Vec<Statement> = [Op::Init(0)]
        .into_iter()
        .chain(before.iter().cloned())
        .map(|op| Statement {
            op,
            span: Span { start: 20, end: 21 },
        })
        .collect();
    statements.push(Statement {
        op: Op::CallUnit {
            reserved_receiver: false,
            callee: 0,
            arguments: (0..arguments.len())
                .map(|index| argument(31 + 5 * index, arguments[index].1))
                .collect(),
        },
        span: Span { start: 30, end: 60 },
    });
    Input {
        source_len: 100,
        types: vec![TypeClass::PureMoveOnly],
        locals: vec![Local {
            ty: 0,
            mutable,
            scoped: false,
            root,
        }],
        callees: vec![
            arguments
                .iter()
                .map(|&(mode, _)| Parameter { ty: 0, mode })
                .collect(),
        ],
        entry: 0,
        blocks: vec![Block {
            statements,
            edge: Edge::Return,
            span: Span { start: 0, end: 100 },
        }],
    }
}

fn verdict(input: Input) -> Option<(&'static str, usize)> {
    match check_flow(input) {
        Ok(()) => None,
        Err(Failure::Reject { code, span, .. }) => Some((code, span.start)),
        Err(other) => panic!("{other:?}"),
    }
}

#[test]
fn a_handle_receiver_needs_only_a_non_shared_root() {
    // 各列依次对应 ROOTS：可变拥有、不可变拥有、Inout 槽、Borrow 槽。
    for (receiver, writable) in [
        // `val parser` 的 `parser.parseAll()` 可写，Borrow 形参 `p` 的 `p.parseAll()` 不可写。
        (true, [true, true, true, false]),
        // 内联 value 的 receiver 与显式 `&parser`：`val point` 的 `point.shift()` 不可写。
        (false, [true, false, true, false]),
    ] {
        for (root, writable) in ROOTS.into_iter().zip(writable) {
            assert_eq!(
                verdict(input(root, &[], &[(Mode::Inout, receiver)])),
                (!writable).then_some(("LOAN_IMMUTABLE", 31)),
                "receiver={receiver} {root:?}"
            );
        }
    }
}

#[test]
fn a_handle_receiver_still_needs_an_available_root() {
    // `val parser` 移出后 `parser.parseAll()`：可写，报不可用（前端 L0131）；不带标志时按原次序先报不可写。
    let moved = (Root::Owned, false);
    assert_eq!(
        verdict(input(moved, &[Op::Move(0)], &[(Mode::Inout, true)])),
        Some(("LOAN_UNAVAILABLE", 31))
    );
    assert_eq!(
        verdict(input(moved, &[Op::Move(0)], &[(Mode::Inout, false)])),
        Some(("LOAN_IMMUTABLE", 31))
    );
}

#[test]
fn a_handle_receiver_still_conflicts_with_later_arguments() {
    // `parser.feed(parser)`：receiver 的独占借用持续到调用结束，同根的后续实参冲突（前端 L0135）；
    // 后续的显式 `&parser` 不带标志，在不可变根上先报不可写（前端 L0134）。
    let root = (Root::Owned, false);
    for (later, code) in [
        (Mode::Shared, "LOAN_CONFLICT"),
        (Mode::Own, "LOAN_CONFLICT"),
        (Mode::Inout, "LOAN_IMMUTABLE"),
    ] {
        assert_eq!(
            verdict(input(root, &[], &[(Mode::Inout, true), (later, false)])),
            Some((code, 36)),
            "{later:?}"
        );
    }
}

#[test]
fn the_receiver_flag_marks_only_a_whole_inout_first_argument() {
    let root = (Root::Owned, true);
    for arguments in [
        // 形参不是 Inout。
        &[(Mode::Shared, true)][..],
        &[(Mode::Own, true)],
        // 不是第一个实参。
        &[(Mode::Shared, false), (Mode::Inout, true)],
    ] {
        assert!(
            matches!(
                check_flow(input(root, &[], arguments)),
                Err(Failure::Invalid(_))
            ),
            "{arguments:?}"
        );
    }
    // 落在字段上（字段 receiver `h.p.step()` 首版不投影）。
    let mut field = input(root, &[], &[(Mode::Inout, true)]);
    field.types.push(TypeClass::Copyable);
    field.callees[0][0].ty = 1;
    let Op::CallUnit { arguments, .. } = &mut field.blocks[0].statements[1].op else {
        unreachable!()
    };
    arguments[0].field = Some(FieldPlace {
        field: Field {
            owner: 0,
            ty: 1,
            span: Span { start: 1, end: 5 },
        },
        access: FieldAccess::Payload,
    });
    assert!(matches!(
        check_flow(field.clone()),
        Err(Failure::Invalid(_))
    ));
    // 去掉标志即是有效的字段实参。
    let Op::CallUnit { arguments, .. } = &mut field.blocks[0].statements[1].op else {
        unreachable!()
    };
    arguments[0].receiver = false;
    assert_eq!(verdict(field), None);
}

#[test]
fn only_call_arguments_carry_the_receiver_flag() {
    // 资源赋值的 RHS 与借用局部的来源不是调用 receiver。
    for receiver in [true, false] {
        for ops in [
            vec![Op::ReplaceFrom {
                source: argument(22, receiver),
                to: 0,
            }],
            vec![
                Op::BorrowOpen {
                    tail: Box::default(),
                    borrow: 0,
                    kind: BorrowKind::Shared,
                    source: argument(22, receiver),
                },
                Op::BorrowClose(0),
            ],
        ] {
            let mut flow = input((Root::Owned, true), &[], &[(Mode::Shared, false)]);
            for op in ops.into_iter().rev() {
                flow.blocks[0].statements.insert(
                    1,
                    Statement {
                        op,
                        span: Span { start: 21, end: 29 },
                    },
                );
            }
            let invalid = matches!(check_flow(flow), Err(Failure::Invalid(_)));
            assert_eq!(invalid, receiver);
        }
    }
}
