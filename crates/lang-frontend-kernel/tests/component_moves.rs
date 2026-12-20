//! 分量移出（剩余分组 6）。Guide 08、12 禁止部分移动：v1 不能用字段读取或元素读取从不可复制聚合中
//! 移出分量。`Op::MoveComponent` 是这样一次移出的尝试：先判定与持有中借用局部的冲突（前端 L0135），
//! 再要求根可用（L0131），最后按分量与根的种类拒绝：元素报 MOVE_ELEMENT（L0136，不论根），Inout 与
//! Borrow 根的字段报 MOVE_BORROWED（L0133），拥有根的字段报 MOVE_COMPONENT（L0132）。只有 `check_flow` 接纳它。前端对照见注释（`class H(val r: R, var s: R)`）。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::graph;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, Field, FieldAccess, FieldPlace, Input, Local, Op, Root,
    Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::{check_flow, linear_diagnostics};

/// 类型 0 是移动专属的持有者（或容器），类型 1 是移动专属的分量。
fn place() -> FieldPlace {
    FieldPlace {
        field: Field {
            owner: 0,
            ty: 1,
            span: Span { start: 1, end: 5 },
        },
        access: FieldAccess::ReadOnly,
    }
}

fn component(field: Option<FieldPlace>, element: bool, start: usize) -> Op {
    Op::MoveComponent {
        place: Argument {
            local: 0,
            span: Span {
                start,
                end: start + 3,
            },
            field,
            element: None,
            receiver: false,
            name: None,
        },
        element,
    }
}

/// 根槽 0 入口初始化后依次执行 `ops`；第 i 条语句的区间为 `[10(i+1), 10(i+1)+9)`。
fn input(root: Root, ops: Vec<Op>) -> Input {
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
        types: vec![TypeClass::PureMoveOnly, TypeClass::PureMoveOnly],
        locals: vec![Local {
            ty: 0,
            // Borrow 形参槽不可变。
            mutable: root != Root::Shared,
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
fn a_component_move_is_rejected_by_component_and_root() {
    for (root, field, element, code) in [
        // `fun f(own h: H) { eat(h.r) }`：L0132 `r`。
        (Root::Owned, Some(place()), false, "MOVE_COMPONENT"),
        // 多级字段等未逐项投影的成员链：按整根给出同一判定。
        (Root::Owned, None, false, "MOVE_COMPONENT"),
        // `fun f(inout h: H) { eat(h.r) }`、`fun f(h: H) { ... }`：L0133 `r`。
        (Root::Exclusive, Some(place()), false, "MOVE_BORROWED"),
        (Root::Shared, Some(place()), false, "MOVE_BORROWED"),
        // `fun f(own xs: MutableList<R>) { eat(xs[0]) }`、`fun f(xs: List<R>) { ... }`：L0136。
        (Root::Owned, None, true, "MOVE_ELEMENT"),
        (Root::Shared, None, true, "MOVE_ELEMENT"),
    ] {
        assert_eq!(
            verdict(input(root, vec![component(field, element, 11)])),
            Some((code, 11, None)),
            "{root:?} {field:?} {element}"
        );
    }
}

#[test]
fn an_unavailable_root_is_reported_first() {
    // `fun f(own h: H) { eath(h); eat(h.r) }`：L0131 `r`。
    for element in [false, true] {
        assert_eq!(
            verdict(input(
                Root::Owned,
                vec![Op::Move(0), component(None, element, 21)]
            )),
            Some(("MOVE_UNAVAILABLE", 21, None)),
            "{element}"
        );
    }
}

#[test]
fn a_held_borrow_conflicts_first() {
    let open = |field| Op::BorrowOpen {
        borrow: 0,
        kind: BorrowKind::Shared,
        source: Argument {
            local: 0,
            span: Span { start: 11, end: 12 },
            field,
            element: None,
            receiver: false,
            name: None,
        },
    };
    // `borrow val b = keep(h); eat(h.r); lookh(b)`：L0135 `r`，冲突标注借用局部的开启。
    assert_eq!(
        verdict(input(
            Root::Owned,
            vec![
                open(None),
                component(Some(place()), false, 21),
                Op::BorrowUse(0),
                Op::BorrowClose(0)
            ]
        )),
        Some(("LOAN_CONFLICT", 21, Some(10)))
    );
    // 借用结束之后：只剩分量移出本身。
    assert_eq!(
        verdict(input(
            Root::Owned,
            vec![
                open(None),
                Op::BorrowUse(0),
                Op::BorrowClose(0),
                component(Some(place()), false, 41)
            ]
        )),
        Some(("MOVE_COMPONENT", 41, None))
    );
}

#[test]
fn other_entries_do_not_accept_component_moves() {
    let input = input(Root::Owned, vec![component(Some(place()), false, 11)]);
    assert!(matches!(
        linear_diagnostics(&input),
        Err(Failure::Unsupported(_))
    ));
    let mut lexical = input;
    lexical.types[0] = TypeClass::LexicalResource;
    assert!(matches!(
        graph::validate(lexical),
        Err(Failure::Unsupported(_))
    ));
}

#[test]
fn a_component_of_another_owner_type_is_invalid() {
    let mut foreign = place();
    foreign.field.owner = 1;
    assert!(matches!(
        check_flow(input(
            Root::Owned,
            vec![component(Some(foreign), false, 11)]
        )),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn a_moved_element_has_no_field() {
    assert!(matches!(
        check_flow(input(Root::Owned, vec![component(Some(place()), true, 11)])),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn an_element_root_name_must_be_a_nonempty_prefix_of_the_index() {
    let make = |name| {
        let mut element = component(None, true, 21);
        if let Op::MoveComponent { place, .. } = &mut element {
            place.name = Some(name);
        }
        input(Root::Owned, vec![Op::Move(0), element])
    };
    let root = Span { start: 21, end: 22 };
    assert!(matches!(check_flow(make(root)), Err(Failure::Reject {
        code: "MOVE_UNAVAILABLE", span, ..
    }) if span == root));
    for (start, end) in [(21, 21), (22, 23), (21, 24), (21, 25)] {
        assert!(matches!(
            check_flow(make(Span { start, end })),
            Err(Failure::Invalid(_))
        ));
    }
}
