//! 字段复制。Copyable 字段交给 Own 形参是复制（与 K4 的 Copyable 局部相同）：一次瞬时读取，只与同一
//! 调用中已生效、且与该字段重叠的 Inout 借用冲突；不进入活跃借用表，不清空根槽，也不是从借用根移出。
//! 只有 `check_flow` 接纳它。前端对照见注释（`class C(var n: Int, var m: Int)`）。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, Field, FieldAccess, FieldPlace, Input, Local, Mode, Op,
    Parameter, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::{
    check_flow, common_prior_move, linear_diagnostics, unique_prior_move,
};
use lang_frontend_kernel::{cleanup, graph};

/// 类型 0 是移动专属的持有者，类型 1 是 Copyable 字段类型；字段 `n`、`m` 以声明区间区分。
fn field(start: usize) -> FieldPlace {
    FieldPlace {
        field: Field {
            owner: 0,
            ty: 1,
            span: Span {
                start,
                end: start + 4,
            },
        },
        access: FieldAccess::Payload,
    }
}

const N: usize = 1;
const M: usize = 6;

/// 调用实参：`Some(f)` 为字段，`None` 为整根，区间从 `start` 起。
fn arg(place: Option<usize>, start: usize, mode: Mode) -> (Argument, Parameter) {
    (
        Argument {
            local: 0,
            span: Span {
                start,
                end: start + 3,
            },
            field: place.map(field),
            element: None,
            receiver: false,
            name: None,
        },
        Parameter {
            ty: usize::from(place.is_some()),
            mode,
        },
    )
}

/// 根槽 0（能力 `root`）入口初始化后执行 `calls`（每个是一次调用的实参），第 i 次调用的语句区间为
/// `[10(i+1), 10(i+1)+9)`；`moved` 时先整根移出。
fn input(root: Root, moved: bool, calls: Vec<Vec<(Argument, Parameter)>>) -> Input {
    let mut callees = Vec::new();
    let mut statements = vec![Statement {
        op: Op::Init(0),
        span: Span { start: 0, end: 1 },
    }];
    if moved {
        statements.push(Statement {
            op: Op::Move(0),
            span: Span { start: 5, end: 6 },
        });
    }
    for (index, call) in calls.into_iter().enumerate() {
        let (arguments, parameters): (Vec<_>, Vec<_>) = call.into_iter().unzip();
        callees.push(parameters);
        statements.push(Statement {
            op: Op::CallUnit {
                reserved_receiver: false,
                callee: index,
                arguments,
            },
            span: Span {
                start: 10 * (index + 1),
                end: 10 * (index + 1) + 9,
            },
        });
    }
    Input {
        source_len: 200,
        types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
        locals: vec![Local {
            ty: 0,
            mutable: root != Root::Shared,
            scoped: false,
            root,
        }],
        callees,
        entry: 0,
        blocks: vec![Block {
            statements,
            edge: Edge::Return,
            span: Span { start: 0, end: 200 },
        }],
    }
}

fn verdict(input: Input) -> Option<(&'static str, usize, Option<usize>)> {
    match check_flow(input) {
        Ok(()) => None,
        Err(Failure::Reject {
            code,
            span,
            conflict,
            ..
        }) => Some((code, span.start, conflict.map(|c| c.start))),
        Err(other) => panic!("{other:?}"),
    }
}

fn owned(calls: Vec<Vec<(Argument, Parameter)>>) -> Input {
    input(Root::Owned, false, calls)
}

#[test]
fn a_field_copy_conflicts_only_with_an_earlier_overlapping_inout() {
    use Mode::{Inout, Own};
    // `inown(&c.n, c.m)`：前端接受。
    assert_eq!(
        verdict(owned(vec![vec![
            arg(Some(N), 11, Inout),
            arg(Some(M), 15, Own)
        ]])),
        None
    );
    // `inown(&c.n, c.n)`：前端 L0135 `n`，冲突标注 `&c.n`。
    assert_eq!(
        verdict(owned(vec![vec![
            arg(Some(N), 11, Inout),
            arg(Some(N), 15, Own)
        ]])),
        Some(("LOAN_CONFLICT", 15, Some(11)))
    );
    // `mutc(&c, c.n)`：整根与字段重叠，前端 L0135 `n`。
    assert_eq!(
        verdict(owned(vec![vec![
            arg(None, 11, Inout),
            arg(Some(N), 15, Own)
        ]])),
        Some(("LOAN_CONFLICT", 15, Some(11)))
    );
    // `ownin(c.n, &c.n)`、`ownc(c.n, &c)`：复制先完成，前端接受。
    assert_eq!(
        verdict(owned(vec![vec![
            arg(Some(N), 11, Own),
            arg(Some(N), 15, Inout)
        ]])),
        None
    );
    assert_eq!(
        verdict(owned(vec![vec![
            arg(Some(N), 11, Own),
            arg(None, 15, Inout)
        ]])),
        None
    );
    // `two(c.n, c.n)`：两次复制互不冲突。
    assert_eq!(
        verdict(owned(vec![vec![
            arg(Some(N), 11, Own),
            arg(Some(N), 15, Own)
        ]])),
        None
    );
}

#[test]
fn a_field_copy_reads_without_moving_the_root() {
    use Mode::Own;
    // `ownt(c.n, c)`、`take(c.n); take(c)`：复制不清空根槽，前端接受。
    assert_eq!(
        verdict(owned(vec![vec![arg(Some(N), 11, Own), arg(None, 15, Own)]])),
        None
    );
    assert_eq!(
        verdict(owned(vec![
            vec![arg(Some(N), 11, Own)],
            vec![arg(None, 21, Own)]
        ])),
        None
    );
    // `takec(c, c.n)`：根已在同一调用中交付，前端 L0131 `n`。
    assert_eq!(
        verdict(owned(vec![vec![arg(None, 11, Own), arg(Some(N), 15, Own)]])),
        Some(("MOVE_UNAVAILABLE", 15, None))
    );
    // `val d = c; take(c.n)`：前端 L0131。
    assert_eq!(
        verdict(input(Root::Owned, true, vec![vec![arg(Some(N), 11, Own)]])),
        Some(("MOVE_UNAVAILABLE", 11, None))
    );
    // `fun f(c: C) { take(c.n) }`、`fun f(inout c: C) { take(c.n) }`：复制不是从借用根移出。
    for root in [Root::Shared, Root::Exclusive] {
        assert_eq!(
            verdict(input(root, false, vec![vec![arg(Some(N), 11, Own)]])),
            None,
            "{root:?}"
        );
    }
}

#[test]
fn a_field_copy_does_not_conflict_with_a_held_borrow_local() {
    // `borrow val x = c.n; take(c.n); look(x)`、`borrow val x = c; take(c.n); look(x)`：前端接受。
    for source in [Some(field(N)), None] {
        let mut flow = owned(vec![vec![arg(Some(N), 11, Mode::Own)]]);
        let statements = &mut flow.blocks[0].statements;
        statements.insert(
            1,
            Statement {
                op: Op::BorrowOpen {
                    tail: Box::default(),
                    borrow: 0,
                    kind: BorrowKind::Shared,
                    source: Argument {
                        local: 0,
                        span: Span { start: 3, end: 4 },
                        field: source,
                        element: None,
                        receiver: false,
                        name: None,
                    },
                },
                span: Span { start: 2, end: 5 },
            },
        );
        for op in [Op::BorrowUse(0), Op::BorrowClose(0)] {
            statements.push(Statement {
                op,
                span: Span { start: 30, end: 31 },
            });
        }
        assert_eq!(verdict(flow), None, "{source:?}");
    }
}

#[test]
fn field_copies_are_well_formed() {
    let invalid = |input: Input| matches!(check_flow(input), Err(Failure::Invalid(_)));
    // 移动专属字段不能复制，移出尝试必须明确交付字段名。
    let (mut argument, mut parameter) = arg(Some(N), 11, Mode::Own);
    argument.field.as_mut().unwrap().field.ty = 0;
    parameter.ty = 0;
    assert!(invalid(owned(vec![vec![(argument, parameter)]])));
    // 字段须属于根的类型。
    let (mut argument, parameter) = arg(Some(N), 11, Mode::Own);
    argument.field.as_mut().unwrap().field.owner = 1;
    assert!(invalid(owned(vec![vec![(argument, parameter)]])));
    // 其余入口不表达复制；借用字段的实参不受此限。
    let borrow = owned(vec![vec![arg(Some(N), 11, Mode::Inout)]]);
    assert!(linear_diagnostics(&borrow).is_ok());
    let flow = owned(vec![vec![arg(Some(N), 11, Mode::Own)]]);
    assert!(matches!(
        linear_diagnostics(&flow),
        Err(Failure::Unsupported(_))
    ));
    let mut lexical = flow;
    lexical.types[0] = TypeClass::LexicalResource;
    assert!(matches!(
        graph::validate(lexical),
        Err(Failure::Unsupported(_))
    ));
}

/// SPEC-1073：沿用同一字段身份，将两个字段的类型换成 MoveOnly，移出在字段名上检查。
fn field_move(root: Root, first: Option<usize>, mode: Mode) -> Input {
    let (mut value, parameter) = arg(Some(N), 15, Mode::Own);
    value.name = Some(value.span);
    let mut flow = input(
        root,
        false,
        vec![vec![arg(first, 11, mode), (value, parameter)]],
    );
    flow.types[1] = TypeClass::PureMoveOnly;
    flow
}

#[test]
fn a_field_move_checks_overlap_and_availability_before_partial_move() {
    use Mode::{Inout, Own, Shared};
    for (first, mode, code, prior) in [
        (Some(N), Shared, "LOAN_CONFLICT", Some(11)),
        (Some(N), Inout, "LOAN_CONFLICT", Some(11)),
        (None, Shared, "LOAN_CONFLICT", Some(11)),
        (Some(M), Shared, "MOVE_COMPONENT", None),
        (None, Own, "MOVE_UNAVAILABLE", None),
    ] {
        let flow = field_move(Root::Owned, first, mode);
        assert_eq!(verdict(flow.clone()), Some((code, 15, prior)));
        let errors = linear_diagnostics(&flow).unwrap();
        assert_eq!(errors.len(), 1);
        let error = errors[0];
        assert_eq!((error.code, error.span.start), (code, 15));
        assert_eq!(error.conflict.map(|s| s.start), prior);
        assert_eq!(
            error.prior_move.map(|s| s.start),
            (mode == Own).then_some(11)
        );
    }
    for root in [Root::Exclusive, Root::Shared, Root::Captured] {
        assert_eq!(
            verdict(field_move(root, Some(N), Shared)),
            Some(("MOVE_BORROWED", 15, None))
        );
    }
}

#[test]
fn a_failed_field_move_preserves_the_root_for_the_next_call_and_back_edge() {
    for first in [N, M] {
        let mut flow = field_move(Root::Owned, Some(first), Mode::Shared);
        let (whole, parameter) = arg(None, 21, Mode::Own);
        flow.callees.push(vec![parameter]);
        flow.blocks[0].statements.push(Statement {
            op: Op::CallUnit {
                callee: 1,
                arguments: vec![whole],
                reserved_receiver: false,
            },
            span: whole.span,
        });
        let errors = linear_diagnostics(&flow).unwrap();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].span.start, 15);
        // 回边若看到空槽，首个借用会先报 L0131。
        flow.blocks[0].statements.pop();
        let statements = flow.blocks[0].statements.split_off(1);
        flow.blocks[0].edge = Edge::Goto(1);
        flow.blocks.push(Block {
            statements,
            span: Span { start: 10, end: 19 },
            edge: Edge::Goto(1),
        });
        let expected = if first == N {
            ("LOAN_CONFLICT", 15, Some(11))
        } else {
            ("MOVE_COMPONENT", 15, None)
        };
        assert_eq!(verdict(flow), Some(expected));
    }
}

#[test]
fn whole_value_consumers_do_not_treat_a_field_move_as_a_root_handoff() {
    let mut flow = field_move(Root::Owned, Some(N), Mode::Shared);
    flow.types.fill(TypeClass::LexicalResource);
    assert!(matches!(
        unique_prior_move(&flow),
        Err(Failure::Unsupported(_))
    ));
    assert!(matches!(
        common_prior_move(&flow),
        Err(Failure::Unsupported(_))
    ));
    assert!(matches!(
        cleanup::flow_flags(&flow),
        Err(Failure::Unsupported(_))
    ));
    assert!(matches!(
        cleanup::dag_flags(&flow),
        Err(Failure::Unsupported(_))
    ));
    assert!(matches!(
        cleanup::trace::replay(&flow, &[0]),
        Err(Failure::Unsupported(_))
    ));
    assert!(matches!(
        graph::validate(flow),
        Err(Failure::Unsupported(_))
    ));
}

#[test]
fn field_moves_require_resolved_types_and_cannot_enter_the_specialized_call() {
    let valid = field_move(Root::Owned, Some(N), Mode::Shared);
    let invalid = |input| assert!(matches!(check_flow(input), Err(Failure::Invalid(_))));
    for class in [TypeClass::Error, TypeClass::Unknown] {
        let mut flow = valid.clone();
        flow.types[1] = class;
        invalid(flow);
    }
    let mut copy = valid.clone();
    copy.types[0] = TypeClass::Copyable;
    invalid(copy);
    let mut wrong_name = valid;
    let Op::CallUnit { arguments, .. } = &mut wrong_name.blocks[0].statements[1].op else {
        unreachable!()
    };
    arguments[1].name = Some(arguments[0].span);
    invalid(wrong_name);

    // 字段专用调用允许独立的 Shared 字段，但 Own 端只允许整根。
    let (mut value, parameter) = arg(Some(N), 15, Mode::Own);
    value.name = Some(value.span);
    let (borrow, mut shared) = arg(None, 11, Mode::Shared);
    shared.ty = 2;
    let mut special = owned(vec![vec![(borrow, shared), (value, parameter)]]);
    special.types[1] = TypeClass::PureMoveOnly;
    special.types.push(TypeClass::Copyable);
    special.blocks[0].statements[1].op = Op::CallSharedFieldOwn {
        callee: 0,
        arguments: [borrow, value],
        field: Field {
            ty: 2,
            ..field(M).field
        },
    };
    invalid(special);
}
