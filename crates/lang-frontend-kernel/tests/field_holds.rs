//! 借用局部的字段级持有。`BorrowOpen` 的来源可以是根的一级字段：持有期间与之冲突的只有整根的排他
//! 访问（移出、替换、整根 Own/Inout 实参、关闭存储）与同一字段的独占访问（Inout 字段实参、字段写入）；
//! 其他字段的独占访问不冲突。重叠规则与调用内的字段实参相同（K1）。前端对照见注释
//! （`class H(var left: R, var right: R)`，`borrow val x = h.left`）。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, Field, FieldAccess, FieldPlace, Input, Local, Mode, Op,
    Parameter, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::check_flow;

/// 类型 0 是移动专属的持有者，类型 1 是 Copyable 字段类型；字段 `left`、`right` 以声明区间区分。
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

const LEFT: usize = 1;
const RIGHT: usize = 6;

fn place(field: Option<FieldPlace>, start: usize) -> Argument {
    Argument {
        local: 0,
        span: Span {
            start,
            end: start + 3,
        },
        field,
        element: None,
        receiver: false,
        name: None,
    }
}

fn open(borrow: usize, at: Option<usize>, start: usize) -> Op {
    Op::BorrowOpen {
        tail: Box::default(),
        borrow,
        kind: BorrowKind::Shared,
        source: place(at.map(field), start),
    }
}

/// 根槽 0 入口初始化后依次执行 `ops`；第 i 条语句的区间为 `[10(i+1), 10(i+1)+9)`。调用的形参
/// 依次取 `callees`。
fn input(ops: Vec<Op>, callees: Vec<Vec<Parameter>>) -> Input {
    let statements = std::iter::once(Statement {
        op: Op::Init(0),
        span: Span { start: 0, end: 9 },
    })
    .chain(ops.into_iter().enumerate().map(|(index, op)| Statement {
        op,
        span: Span {
            start: 10 * (index + 1),
            end: 10 * (index + 1) + 9,
        },
    }))
    .collect();
    Input {
        source_len: 200,
        types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
        locals: vec![Local {
            ty: 0,
            mutable: true,
            scoped: false,
            root: Root::Owned,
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

/// 第 0 号被调方取一个 Inout 字段（类型 1），第 1 号取一个整根（类型 0）的 `mode` 形参。
fn callees(mode: Mode) -> Vec<Vec<Parameter>> {
    vec![
        vec![Parameter {
            ty: 1,
            mode: Mode::Inout,
        }],
        vec![Parameter { ty: 0, mode }],
    ]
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

/// 在 `borrow` 持有期间做一次 `access`，之后读取并关闭借用局部。
fn held(source: Option<usize>, access: Op, mode: Mode) -> Input {
    input(
        vec![
            open(0, source, 11),
            access,
            Op::BorrowUse(0),
            Op::BorrowClose(0),
        ],
        callees(mode),
    )
}

fn inout_field(at: usize) -> Op {
    Op::CallUnit {
        reserved_receiver: false,
        callee: 0,
        arguments: vec![place(Some(field(at)), 21)],
    }
}

fn whole_call() -> Op {
    Op::CallUnit {
        reserved_receiver: false,
        callee: 1,
        arguments: vec![place(None, 21)],
    }
}

#[test]
fn a_field_hold_blocks_only_overlapping_exclusive_accesses() {
    let conflict = Some(("LOAN_CONFLICT", 21, Some(10)));
    for (access, mode, expected) in [
        // `visit(&h.right)`、`h.n = 3`：前端接受。
        (inout_field(RIGHT), Mode::Shared, None),
        (Op::Write(place(Some(field(RIGHT)), 21)), Mode::Shared, None),
        // `lookh(h)`：共享读取整根，前端接受。
        (whole_call(), Mode::Shared, None),
        // `visit(&h.left)`：前端 L0135 `&`。
        (inout_field(LEFT), Mode::Shared, conflict),
        (
            Op::Write(place(Some(field(LEFT)), 21)),
            Mode::Shared,
            conflict,
        ),
        // `take(h)`、`mut(&h)`：整根与字段重叠，前端 L0135。
        (whole_call(), Mode::Own, conflict),
        (whole_call(), Mode::Inout, conflict),
    ] {
        assert_eq!(
            verdict(held(Some(LEFT), access.clone(), mode)),
            expected,
            "{access:?} {mode:?}"
        );
    }
    // `h = H(..)`：整值替换与字段持有重叠，前端 L0135 `h`（冲突区间是整条语句）。
    assert_eq!(
        verdict(held(Some(LEFT), Op::ReplaceFresh(0), Mode::Shared)),
        Some(("LOAN_CONFLICT", 20, Some(10)))
    );
}

#[test]
fn a_whole_root_hold_still_blocks_every_field() {
    // `borrow val x = h; visit(&h.right)`：前端 L0135 `&`。
    for access in [inout_field(RIGHT), Op::Write(place(Some(field(RIGHT)), 21))] {
        assert_eq!(
            verdict(held(None, access.clone(), Mode::Shared)),
            Some(("LOAN_CONFLICT", 21, Some(10))),
            "{access:?}"
        );
    }
}

#[test]
fn a_whole_root_access_reports_the_earliest_overlapping_hold() {
    // `borrow val x = h.left; borrow val y = h.right; take(h)`：冲突标注最早的开启。
    let flow = input(
        vec![
            open(0, Some(LEFT), 11),
            open(1, Some(RIGHT), 21),
            Op::CallUnit {
                reserved_receiver: false,
                callee: 1,
                arguments: vec![place(None, 31)],
            },
            Op::BorrowUse(0),
            Op::BorrowUse(1),
            Op::BorrowClose(0),
            Op::BorrowClose(1),
        ],
        callees(Mode::Own),
    );
    assert_eq!(verdict(flow), Some(("LOAN_CONFLICT", 31, Some(10))));
    // 关闭 `left` 的持有后，`&h.left` 不再冲突，`&h.right` 仍冲突。
    let flow = |at: usize| {
        input(
            vec![
                open(0, Some(LEFT), 11),
                open(1, Some(RIGHT), 21),
                Op::BorrowClose(0),
                Op::CallUnit {
                    reserved_receiver: false,
                    callee: 0,
                    arguments: vec![place(Some(field(at)), 41)],
                },
                Op::BorrowClose(1),
            ],
            callees(Mode::Shared),
        )
    };
    assert_eq!(verdict(flow(LEFT)), None);
    assert_eq!(verdict(flow(RIGHT)), Some(("LOAN_CONFLICT", 41, Some(20))));
}

#[test]
fn field_hold_sources_are_well_formed() {
    let invalid = |input: Input| matches!(check_flow(input), Err(Failure::Invalid(_)));
    // 字段须属于根的类型。
    let mut foreign = field(LEFT);
    foreign.field.owner = 1;
    let source = Op::BorrowOpen {
        tail: Box::default(),
        borrow: 0,
        kind: BorrowKind::Shared,
        source: place(Some(foreign), 11),
    };
    assert!(invalid(input(
        vec![source, Op::BorrowClose(0)],
        callees(Mode::Shared)
    )));
    // 同一字段声明的可写规则须与调用实参一致。
    let mut inline = field(LEFT);
    inline.access = FieldAccess::Inline;
    let source = Op::BorrowOpen {
        tail: Box::default(),
        borrow: 0,
        kind: BorrowKind::Shared,
        source: place(Some(inline), 11),
    };
    assert!(invalid(input(
        vec![source, inout_field(LEFT), Op::BorrowClose(0)],
        callees(Mode::Shared)
    )));
    // 规则一致时有效（同一字段冲突）。
    assert_eq!(
        verdict(input(
            vec![
                open(0, Some(LEFT), 11),
                inout_field(LEFT),
                Op::BorrowClose(0)
            ],
            callees(Mode::Shared)
        )),
        Some(("LOAN_CONFLICT", 21, Some(10)))
    );
    // 借用局部的来源不带 receiver 标志。
    let mut flagged = place(Some(field(LEFT)), 11);
    flagged.receiver = true;
    assert!(invalid(input(
        vec![
            Op::BorrowOpen {
                tail: Box::default(),
                borrow: 0,
                kind: BorrowKind::Shared,
                source: flagged
            },
            Op::BorrowClose(0)
        ],
        callees(Mode::Shared)
    )));
}

#[test]
fn a_field_can_be_an_iteration_source_but_not_a_reserved_receiver() {
    let make = |kind| {
        let source = place(Some(field(LEFT)), 11);
        let mut flow = input(
            vec![
                Op::BorrowOpen {
                    tail: Box::default(),
                    borrow: 0,
                    source: Argument {
                        name: Some(source.span),
                        ..source
                    },
                    kind,
                },
                whole_call(),
                Op::BorrowClose(0),
            ],
            callees(Mode::Own),
        );
        flow.types[1] = TypeClass::PureMoveOnly;
        flow.locals[0].root = Root::Exclusive;
        flow
    };
    assert!(matches!(
        check_flow(make(BorrowKind::Reserved)),
        Err(Failure::Invalid(_))
    ));
    assert_eq!(
        check_flow(make(BorrowKind::IterationSource)),
        Err(Failure::Reject {
            code: "LOAN_CONFLICT",
            local: 0,
            span: place(None, 21).span,
            conflict: Some(place(None, 11).span),
        })
    );
}
