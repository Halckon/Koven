//! 字段复制。Copyable 字段交给 Own 形参是复制（与 K4 的 Copyable 局部相同）：一次瞬时读取，只与同一
//! 调用中已生效、且与该字段重叠的 Inout 借用冲突；不进入活跃借用表，不清空根槽，也不是从借用根移出。
//! 只有 `check_flow` 接纳它。前端对照见注释（`class C(var n: Int, var m: Int)`）。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::graph;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, Field, FieldAccess, FieldPlace, Input, Local, Mode, Op,
    Parameter, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::{check_flow, linear_diagnostics};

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
    // 移动专属字段不能复制（部分移出不在模型中）。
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
