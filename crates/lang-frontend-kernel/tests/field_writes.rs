//! 写入（字段级 place 提案 K5）。`Op::Write` 是对 Copyable place（一级字段或 Copyable 根整值）的一次瞬时
//! 独占访问：先判定可写性（与 Inout 实参相同的规则，前端 L0134），再判定与持有中借用局部的冲突
//! （L0135），最后要求根可用（L0131）；不改变可用性。只有 `check_flow` 接纳它。前端对照见注释
//! （`class C(var n: Int, val k: Int)`、`value class V(var a: Int)`）。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::graph;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, Field, FieldAccess, FieldPlace, Input, Local, Op, Root,
    Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::{check_flow, linear_diagnostics};

/// 根的三种能力及其可变性：可变与不可变的拥有局部、Inout 形参槽、Borrow 形参槽。
const ROOTS: [(Root, bool); 4] = [
    (Root::Owned, true),
    (Root::Owned, false),
    (Root::Exclusive, true),
    (Root::Shared, false),
];

/// 类型 0 是移动专属的持有者，类型 1 是 Copyable（字段类型，也是 Copyable 根的类型）。
fn place(access: FieldAccess) -> FieldPlace {
    FieldPlace {
        field: Field {
            owner: 0,
            ty: 1,
            span: Span { start: 1, end: 5 },
        },
        access,
    }
}

fn write(field: Option<FieldPlace>, start: usize) -> Op {
    Op::Write(Argument {
        local: 0,
        span: Span {
            start,
            end: start + 3,
        },
        field,
        element: None,
        receiver: false,
        name: None,
    })
}

/// 根槽 0（类型 `ty`）入口初始化后依次执行 `ops`；第 i 条语句的区间为 `[10(i+1), 10(i+1)+9)`。
fn input((root, mutable): (Root, bool), ty: usize, ops: Vec<Op>) -> Input {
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
            ty,
            mutable,
            scoped: false,
            root,
        }],
        callees: Vec::new(),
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

#[test]
fn a_write_needs_a_writable_place() {
    use FieldAccess::{Inline, Payload, ReadOnly};
    // 各列依次对应 ROOTS：可变拥有、不可变拥有、Inout 槽、Borrow 槽。
    for (field, ty, writable) in [
        // `val c` 的 `c.n = 5` 可写，`fun f(c: C) { c.n = 5 }` 不可写。
        (Some(place(Payload)), 0, [true, true, true, false]),
        // `val v` 的 `v.a = 3` 不可写，`var v`、`inout v` 可写。
        (Some(place(Inline)), 0, [true, false, true, false]),
        // `c.k = 5`：`val` 字段。
        (Some(place(ReadOnly)), 0, [false, false, false, false]),
        // Copyable 根整值：`fun f(inout x: Int) { x = 1 }` 可写，`x: Int`、`own x: Int` 不可写。
        (None, 1, [true, false, true, false]),
    ] {
        for (root, writable) in ROOTS.into_iter().zip(writable) {
            assert_eq!(
                verdict(input(root, ty, vec![write(field, 11)])),
                (!writable).then_some(("LOAN_IMMUTABLE", 11, None)),
                "{field:?} {root:?}"
            );
        }
    }
}

#[test]
fn a_write_needs_an_available_root_but_leaves_it_available() {
    let root = (Root::Owned, false);
    let field = Some(place(FieldAccess::Payload));
    // `c.n = 5; c.n = 6; take(c)`：前端接受。
    assert_eq!(
        verdict(input(
            root,
            0,
            vec![write(field, 11), write(field, 21), Op::Move(0)]
        )),
        None
    );
    // `take(c); c.n = 5`：前端 L0131 `c.n`。
    assert_eq!(
        verdict(input(root, 0, vec![Op::Move(0), write(field, 21)])),
        Some(("LOAN_UNAVAILABLE", 21, None))
    );
    // `take(c); c.k = 5`：前端先报 L0134 `c.k`（可写性是静态判定）。
    assert_eq!(
        verdict(input(
            root,
            0,
            vec![Op::Move(0), write(Some(place(FieldAccess::ReadOnly)), 21)]
        )),
        Some(("LOAN_IMMUTABLE", 21, None))
    );
}

#[test]
fn a_write_conflicts_with_a_held_borrow_local_on_its_root() {
    let open = Op::BorrowOpen {
        tail: Box::default(),
        borrow: 0,
        kind: BorrowKind::Shared,
        source: Argument {
            local: 0,
            span: Span { start: 11, end: 12 },
            field: None,
            element: None,
            receiver: false,
            name: None,
        },
    };
    let field = Some(place(FieldAccess::Payload));
    // `borrow val x = c; c.n = 5; look(x)`：前端 L0135 `c.n`，冲突标注借用局部的开启。
    assert_eq!(
        verdict(input(
            (Root::Owned, false),
            0,
            vec![
                open.clone(),
                write(field, 21),
                Op::BorrowUse(0),
                Op::BorrowClose(0)
            ]
        )),
        Some(("LOAN_CONFLICT", 21, Some(10)))
    );
    // `borrow val x = c; look(x); c.n = 5`：前端接受。
    assert_eq!(
        verdict(input(
            (Root::Owned, false),
            0,
            vec![
                open.clone(),
                Op::BorrowUse(0),
                Op::BorrowClose(0),
                write(field, 41)
            ]
        )),
        None
    );
    // `fun f(c: C) { borrow val x = c; c.n = 5; look(x) }`：前端先报 L0134 `c.n`。
    assert_eq!(
        verdict(input(
            (Root::Shared, false),
            0,
            vec![open, write(field, 21), Op::BorrowUse(0), Op::BorrowClose(0)]
        )),
        Some(("LOAN_IMMUTABLE", 21, None))
    );
}

#[test]
fn writes_are_well_formed() {
    let root = (Root::Owned, true);
    let invalid = |input: Input| matches!(check_flow(input), Err(Failure::Invalid(_)));
    // 移动专属字段的写入与 Copyable 字段相同（SPEC-1007，分量不单独移出）：可写的根上接受。整值
    // 写入移动专属根仍无效，走 ReplaceFresh/ReplaceFrom。
    let mut moved_field = place(FieldAccess::Payload);
    moved_field.field.ty = 0;
    assert_eq!(
        check_flow(input(root, 0, vec![write(Some(moved_field), 11)])),
        Ok(())
    );
    assert!(invalid(input(root, 0, vec![write(None, 11)])));
    // 字段须属于根的类型。
    assert!(invalid(input(
        root,
        1,
        vec![write(Some(place(FieldAccess::Payload)), 11)]
    )));
    // 不带 receiver 标志；区间在语句之内；局部已声明。
    let Op::Write(mut flagged) = write(None, 11) else {
        unreachable!()
    };
    flagged.receiver = true;
    assert!(invalid(input(root, 1, vec![Op::Write(flagged)])));
    assert!(invalid(input(root, 1, vec![write(None, 8)])));
    let Op::Write(mut missing) = write(None, 11) else {
        unreachable!()
    };
    missing.local = 1;
    assert!(invalid(input(root, 1, vec![Op::Write(missing)])));
    // 同一字段声明的可写规则须与调用实参一致。
    let mut split = input(
        root,
        0,
        vec![
            write(Some(place(FieldAccess::Payload)), 11),
            write(Some(place(FieldAccess::Inline)), 21),
        ],
    );
    assert!(invalid(split.clone()));
    split.blocks[0].statements.pop();
    assert_eq!(verdict(split), None);
}

#[test]
fn other_entries_do_not_accept_writes() {
    let input = input(
        (Root::Owned, true),
        0,
        vec![write(Some(place(FieldAccess::Payload)), 11)],
    );
    assert!(matches!(
        linear_diagnostics(&input),
        Err(Failure::Unsupported(_))
    ));
    // 返回清理计划的拓扑校验（只接受词法资源局部）。
    let mut lexical = input;
    lexical.types[0] = TypeClass::LexicalResource;
    assert!(matches!(
        graph::validate(lexical),
        Err(Failure::Unsupported(_))
    ));
}
