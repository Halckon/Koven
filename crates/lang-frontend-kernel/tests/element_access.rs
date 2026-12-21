//! SPEC-1054：只在一次调用内用确定的逻辑下标分离元素。整根的能力、可用性和跨语句持有保持独立。
use lang_frontend_kernel::input::ElementIndex::{Known, Unknown};
use lang_frontend_kernel::input::Mode::{Inout, Own, Shared};
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, ElementIndex, Field, FieldAccess, FieldPlace, Input, Local,
    Mode, Op, Parameter, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::{
    check_flow, common_prior_move, linear_diagnostics, unique_prior_move,
};
use lang_frontend_kernel::{Failure, cleanup, graph};

const FIRST: Option<ElementIndex> = Some(Known(0));
const SECOND: Option<ElementIndex> = Some(Known(1));

fn at(index: usize) -> Span {
    let start = 30 + index * 10;
    Span {
        start,
        end: start + 7,
    }
}

fn argument(span: Span, element: Option<ElementIndex>) -> Argument {
    Argument {
        local: 0,
        span,
        field: None,
        element,
        receiver: false,
        name: None,
    }
}

fn input(root: Root, mutable: bool, operands: &[(Mode, Option<ElementIndex>)]) -> Input {
    let arguments = operands
        .iter()
        .enumerate()
        .map(|(index, (_, element))| argument(at(index), *element))
        .collect();
    let call = Op::CallUnit {
        callee: 0,
        arguments,
        reserved_receiver: false,
    };
    Input {
        source_len: 100,
        types: vec![TypeClass::PureMoveOnly],
        locals: vec![Local {
            ty: 0,
            root,
            mutable,
            scoped: false,
        }],
        callees: vec![
            operands
                .iter()
                .map(|&(mode, _)| Parameter { mode, ty: 0 })
                .collect(),
        ],
        entry: 0,
        blocks: vec![Block {
            statements: vec![
                Statement {
                    op: Op::Init(0),
                    span: Span { start: 0, end: 5 },
                },
                Statement {
                    op: call,
                    span: Span { start: 25, end: 80 },
                },
            ],
            span: Span { start: 0, end: 100 },
            edge: Edge::Return,
        }],
    }
}

fn arguments(flow: &mut Input) -> &mut [Argument] {
    let Op::CallUnit { arguments, .. } = &mut flow.blocks[0].statements[1].op else {
        unreachable!()
    };
    arguments
}

fn reject(code: &'static str, span: Span, conflict: Option<Span>) -> Result<(), Failure> {
    Err(Failure::Reject {
        code,
        span,
        local: 0,
        conflict,
    })
}

const ROOT_NAME: Span = Span { start: 31, end: 33 };

fn element_write() -> Op {
    Op::Write(Argument {
        name: Some(ROOT_NAME),
        ..argument(at(0), FIRST)
    })
}

#[test]
fn only_different_known_indices_separate_borrows_on_one_root() {
    for uses in [
        [(Inout, FIRST), (Inout, SECOND)],
        [(Shared, FIRST), (Inout, SECOND)],
        [(Inout, SECOND), (Shared, FIRST)],
        [(Shared, Some(Unknown)), (Shared, FIRST)],
    ] {
        assert_eq!(
            check_flow(input(Root::Owned, true, &uses)),
            Ok(()),
            "{uses:?}"
        );
    }
    for uses in [
        [(Inout, FIRST), (Inout, FIRST)],
        [(Shared, FIRST), (Inout, FIRST)],
        [(Inout, FIRST), (Shared, Some(Unknown))],
        [(Shared, Some(Unknown)), (Inout, SECOND)],
        [(Inout, Some(Unknown)), (Inout, Some(Unknown))],
        [(Shared, None), (Inout, FIRST)],
        [(Inout, FIRST), (Own, None)],
        [(Inout, None), (Shared, FIRST)],
        [(Shared, FIRST), (Inout, None)],
    ] {
        assert_eq!(
            check_flow(input(Root::Owned, true, &uses)),
            reject("LOAN_CONFLICT", at(1), Some(at(0))),
            "{uses:?}"
        );
    }
}

#[test]
fn a_conflict_labels_the_earliest_overlapping_operand_in_source_order() {
    for (element, prior) in [(FIRST, 1), (Some(Unknown), 0), (None, 0)] {
        let uses = [(Shared, SECOND), (Shared, FIRST), (Inout, element)];
        assert_eq!(
            check_flow(input(Root::Owned, true, &uses)),
            reject("LOAN_CONFLICT", at(2), Some(at(prior)))
        );
    }
}

#[test]
fn writing_an_element_does_not_replace_or_upgrade_its_root() {
    let read = Span { start: 85, end: 87 };
    for (root, mutable) in [(Root::Owned, false), (Root::Exclusive, true)] {
        let mut flow = input(root, mutable, &[(Inout, FIRST)]);
        flow.blocks[0].statements[1].op = element_write();
        // 一次合法写入后仍可读取根，且没有遗留调用内借用。
        flow.callees.push(vec![Parameter {
            mode: Shared,
            ty: 0,
        }]);
        flow.blocks[0].statements.push(Statement {
            op: Op::CallUnit {
                callee: 1,
                arguments: vec![argument(read, None)],
                reserved_receiver: false,
            },
            span: read,
        });
        assert_eq!(check_flow(flow.clone()), Ok(()));
        flow.callees[1][0].mode = Inout;
        let expected = if mutable {
            Ok(())
        } else {
            reject("LOAN_IMMUTABLE", read, None)
        };
        assert_eq!(check_flow(flow), expected);
    }
}

#[test]
fn restricted_roots_deny_element_writes_independently_of_outer_binding_mutability() {
    for (root, mutable, code) in [
        (Root::Shared, false, "LOAN_IMMUTABLE"),
        (Root::Captured, true, "IMMUTABLE_CAPTURE"),
        (Root::Captured, false, "IMMUTABLE_CAPTURE"),
    ] {
        let uses = [(Shared, FIRST), (Inout, SECOND)];
        assert_eq!(
            check_flow(input(root, mutable, &uses)),
            reject(code, at(1), None)
        );
        let mut flow = input(root, mutable, &[]);
        flow.blocks[0].statements[1].op = element_write();
        assert_eq!(check_flow(flow), reject(code, at(0), None));
    }
    // 根名恰为整个操作数的前缀也不能给整根补上元素权限或改变捕获的错误码。
    for root in [Root::Owned, Root::Captured] {
        let mut flow = input(root, false, &[(Inout, None)]);
        arguments(&mut flow)[0].name = Some(Span { start: 30, end: 32 });
        assert_eq!(check_flow(flow), reject("LOAN_IMMUTABLE", at(0), None));
    }
}

#[test]
fn a_moved_root_is_unavailable_at_the_name_even_after_an_explicit_marker() {
    let name = Span { start: 41, end: 43 };
    for mode in [Shared, Inout] {
        let mut flow = input(Root::Owned, false, &[(Own, None), (mode, SECOND)]);
        let arg = &mut arguments(&mut flow)[1];
        arg.name = Some(name);
        if mode == Inout {
            arg.span = Span { start: 40, end: 41 };
        }
        assert_eq!(check_flow(flow), reject("LOAN_UNAVAILABLE", name, None));
    }
    // 前一条语句已经移出整个容器，写入元素不能恢复槽的可用性。
    let mut moved = input(Root::Owned, false, &[(Inout, FIRST), (Shared, SECOND)]);
    moved.blocks[0].statements.insert(
        1,
        Statement {
            op: Op::Move(0),
            span: Span { start: 10, end: 12 },
        },
    );
    let errors = lang_frontend_kernel::ownership::linear_diagnostics(&moved).unwrap();
    assert_eq!(errors.len(), 2);
    for (i, error) in errors.iter().enumerate() {
        assert_eq!((error.code, error.span), ("LOAN_UNAVAILABLE", at(i)));
        assert_eq!(error.prior_move, Some(Span { start: 10, end: 12 }));
    }
}

#[test]
fn root_names_must_be_inside_the_element_or_follow_its_marker_in_order() {
    for name in [
        Span { start: 29, end: 31 },
        Span { start: 30, end: 30 },
        Span { start: 35, end: 38 },
        Span { start: 38, end: 39 },
    ] {
        let mut flow = input(Root::Owned, false, &[(Shared, FIRST)]);
        arguments(&mut flow)[0].name = Some(name);
        assert!(matches!(check_flow(flow), Err(Failure::Invalid(_))));
    }
    let mut flow = input(Root::Owned, false, &[(Inout, FIRST), (Shared, SECOND)]);
    let arg = &mut arguments(&mut flow)[0];
    arg.span = Span { start: 30, end: 31 };
    arg.name = Some(Span { start: 42, end: 44 });
    assert!(matches!(check_flow(flow), Err(Failure::Invalid(_))));
}

#[test]
fn live_root_loans_conflict_with_element_access_until_closed() {
    let open = Span { start: 10, end: 20 };
    let origin = Span { start: 13, end: 15 };
    for (kind, mutable, mode) in [
        (BorrowKind::Shared, false, Inout),
        (BorrowKind::Exclusive, true, Shared),
    ] {
        let mut flow = input(Root::Owned, mutable, &[(mode, SECOND)]);
        let mut source = argument(open, None);
        source.name = Some(origin);
        let statements = &mut flow.blocks[0].statements;
        statements.insert(
            1,
            Statement {
                op: Op::BorrowOpen {
                    tail: Box::default(),
                    borrow: 0,
                    source,
                    kind,
                },
                span: open,
            },
        );
        statements.push(Statement {
            op: Op::BorrowClose(0),
            span: Span { start: 81, end: 82 },
        });
        assert_eq!(
            check_flow(flow.clone()),
            reject("LOAN_CONFLICT", at(0), Some(origin))
        );
        if mode == Inout {
            flow.blocks[0].statements[2].op = element_write();
            assert_eq!(
                check_flow(flow.clone()),
                reject("LOAN_CONFLICT", at(0), Some(origin))
            );
        }
        flow.blocks[0].statements.swap(2, 3);
        assert_eq!(check_flow(flow), Ok(()));
    }
}

#[test]
fn a_hidden_element_hold_reports_the_argument_on_conflict_and_the_name_when_moved() {
    let capture = Span { start: 10, end: 20 };
    let mut flow = input(Root::Owned, true, &[]);
    let statements = &mut flow.blocks[0].statements;
    statements[1] = Statement {
        op: Op::BorrowOpen {
            tail: Box::default(),
            borrow: 0,
            source: argument(capture, None),
            kind: BorrowKind::Exclusive,
        },
        span: capture,
    };
    statements.push(Statement {
        op: Op::BorrowOpen {
            tail: Box::default(),
            borrow: 1,
            source: argument(ROOT_NAME, None),
            kind: BorrowKind::Shared,
        },
        span: at(0),
    });
    for borrow in [1, 0] {
        statements.push(Statement {
            op: Op::BorrowClose(borrow),
            span: at(1),
        });
    }
    assert_eq!(
        check_flow(flow.clone()),
        reject("LOAN_CONFLICT", at(0), Some(capture))
    );
    // 带显式来源的普通借用仍在其来源名称处报告冲突。
    let mut named = flow.clone();
    if let Op::BorrowOpen { source, .. } = &mut named.blocks[0].statements[2].op {
        source.name = Some(ROOT_NAME);
    }
    assert_eq!(
        check_flow(named),
        reject("LOAN_CONFLICT", ROOT_NAME, Some(capture))
    );
    let statements = &mut flow.blocks[0].statements;
    statements[1].op = Op::Move(0);
    if let Op::BorrowOpen { borrow, .. } = &mut statements[2].op {
        *borrow = 0;
    }
    statements.remove(3);
    assert_eq!(
        check_flow(flow),
        reject("LOAN_UNAVAILABLE", ROOT_NAME, None)
    );
}

/// 右值 r 已被移出。它的求值语句可与赋值共用外层区间，真正的错误仍定位于 r。
fn moved_rhs(root: Root) -> Input {
    let mut flow = input(root, false, &[(Inout, FIRST)]);
    flow.locals.push(Local {
        root: Root::Owned,
        mutable: false,
        scoped: false,
        ty: 0,
    });
    flow.callees.push(vec![Parameter { ty: 0, mode: Own }]);
    let statements = &mut flow.blocks[0].statements;
    let span = statements[1].span;
    statements[1].op = element_write();
    statements.splice(
        1..1,
        [
            Statement {
                op: Op::Init(1),
                span: Span { start: 6, end: 7 },
            },
            Statement {
                op: Op::Move(1),
                span: Span { start: 8, end: 9 },
            },
            Statement {
                op: Op::CallUnit {
                    callee: 1,
                    reserved_receiver: false,
                    arguments: vec![Argument {
                        local: 1,
                        ..argument(at(3), None)
                    }],
                },
                span,
            },
        ],
    );
    flow
}

#[test]
fn a_rejected_rhs_prevents_both_permission_and_live_loan_errors_at_the_target() {
    let expected = Err(Failure::Reject {
        code: "MOVE_UNAVAILABLE",
        local: 1,
        span: at(3),
        conflict: None,
    });
    assert_eq!(check_flow(moved_rhs(Root::Shared)), expected);
    let mut held = moved_rhs(Root::Owned);
    let open = Span { start: 10, end: 20 };
    let statements = &mut held.blocks[0].statements;
    statements.insert(
        3,
        Statement {
            op: Op::BorrowOpen {
                tail: Box::default(),
                borrow: 0,
                kind: BorrowKind::Shared,
                source: argument(open, None),
            },
            span: open,
        },
    );
    statements.push(Statement {
        op: Op::BorrowClose(0),
        span: Span { start: 81, end: 82 },
    });
    assert_eq!(check_flow(held), expected);
}

#[test]
fn an_unrelated_error_does_not_suppress_a_write_or_an_explicit_inout_argument() {
    let mut unrelated = moved_rhs(Root::Shared);
    // 前一操作在赋值区间之外，不能据此跳过写入。
    unrelated.blocks[0].statements[3].span = at(3);
    unrelated.blocks[0].statements[4].span.end = 55;
    assert_eq!(check_flow(unrelated), reject("LOAN_IMMUTABLE", at(0), None));
    let mut call = moved_rhs(Root::Shared);
    let marker = Span { start: 30, end: 31 };
    call.blocks[0].statements[4].op = Op::CallUnit {
        callee: 0,
        reserved_receiver: false,
        arguments: vec![Argument {
            name: Some(ROOT_NAME),
            ..argument(marker, FIRST)
        }],
    };
    assert_eq!(check_flow(call), reject("LOAN_IMMUTABLE", marker, None));
}

#[test]
fn the_element_root_is_checked_at_its_name_before_rhs_and_write_permissions() {
    let mut moved = moved_rhs(Root::Owned);
    moved.blocks[0].statements.insert(
        3,
        Statement {
            op: Op::Move(0),
            span: Span { start: 10, end: 12 },
        },
    );
    assert_eq!(
        check_flow(moved),
        reject("LOAN_UNAVAILABLE", ROOT_NAME, None)
    );
    let mut absent = input(Root::Captured, false, &[]);
    absent.blocks[0].statements[1].op = element_write();
    absent.blocks[0].statements.remove(0);
    assert_eq!(
        check_flow(absent),
        reject("LOAN_UNAVAILABLE", ROOT_NAME, None)
    );
}

#[test]
fn only_writes_and_non_receiver_call_arguments_can_carry_elements() {
    let invalid = |flow| assert!(matches!(check_flow(flow), Err(Failure::Invalid(_))));
    // Own 元素表示尝试从容器移出不可复制元素，必须能定位真实根名，不接收单独的 & 标记。
    invalid(input(Root::Owned, true, &[(Own, FIRST)]));
    let mut marked = input(Root::Owned, true, &[(Own, FIRST)]);
    arguments(&mut marked)[0].name = Some(Span { start: 38, end: 40 });
    invalid(marked);
    let flow = input(Root::Owned, true, &[(Inout, FIRST)]);
    let mut copyable = flow.clone();
    copyable.types[0] = TypeClass::Copyable;
    invalid(copyable);
    let mut receiver = flow.clone();
    arguments(&mut receiver)[0].receiver = true;
    invalid(receiver);
    let mut reserved = flow.clone();
    if let Op::CallUnit {
        reserved_receiver, ..
    } = &mut reserved.blocks[0].statements[1].op
    {
        *reserved_receiver = true;
    }
    invalid(reserved);
    let mut mixed = flow.clone();
    arguments(&mut mixed)[0].field = Some(FieldPlace {
        field: Field {
            owner: 0,
            ty: 0,
            span: Span { start: 2, end: 4 },
        },
        access: FieldAccess::Inline,
    });
    invalid(mixed);
    let mut special = input(Root::Owned, true, &[(Shared, FIRST), (Own, None)]);
    special.types.push(TypeClass::Copyable);
    special.callees[0][0].ty = 1;
    special.blocks[0].statements[1].op = Op::CallSharedFieldOwn {
        callee: 0,
        arguments: [argument(at(0), FIRST), argument(at(1), None)],
        field: Field {
            owner: 0,
            ty: 1,
            span: Span { start: 2, end: 4 },
        },
    };
    invalid(special);
    let place = argument(at(0), FIRST);
    for op in [
        Op::ReplaceFrom {
            source: place,
            to: 0,
        },
        Op::MoveComponent {
            tail: Box::default(),
            place,
            element: true,
        },
        Op::Escape(place),
        Op::BorrowOpen {
            tail: Box::default(),
            borrow: 0,
            source: place,
            kind: BorrowKind::Shared,
        },
    ] {
        let mut malformed = flow.clone();
        if matches!(op, Op::BorrowOpen { .. }) {
            malformed.blocks[0].statements.push(Statement {
                op: Op::BorrowClose(0),
                span: Span { start: 81, end: 82 },
            });
        }
        malformed.blocks[0].statements[1].op = op;
        invalid(malformed);
    }
}

/// `own` 形参消费不可复制的第二个实参 `(xs)[i]`。
fn consuming_call(first: (Mode, Option<ElementIndex>), index: ElementIndex) -> Input {
    let mut flow = input(Root::Owned, true, &[first, (Own, Some(index))]);
    let args = arguments(&mut flow);
    if first.0 == Inout {
        args[0].span = Span { start: 30, end: 31 };
        args[0].name = Some(ROOT_NAME);
    }
    args[1].name = Some(Span { start: 41, end: 43 });
    flow
}

#[test]
fn an_element_move_checks_the_earlier_call_loans_before_rejecting_partial_moves() {
    for (first, moved, expected) in [
        ((Inout, FIRST), Known(0), "LOAN_CONFLICT"),
        ((Inout, FIRST), Unknown, "LOAN_CONFLICT"),
        ((Inout, Some(Unknown)), Known(1), "LOAN_CONFLICT"),
        ((Shared, FIRST), Known(0), "LOAN_CONFLICT"),
        ((Shared, None), Known(1), "LOAN_CONFLICT"),
        ((Inout, None), Known(1), "LOAN_CONFLICT"),
        ((Inout, FIRST), Known(1), "MOVE_ELEMENT"),
        ((Shared, SECOND), Known(0), "MOVE_ELEMENT"),
    ] {
        let mut flow = consuming_call(first, moved);
        let prior = (expected == "LOAN_CONFLICT").then_some(arguments(&mut flow)[0].span);
        assert_eq!(check_flow(flow.clone()), reject(expected, at(1), prior));
        // 回边重读第一个实参。若失败的分量移出清空整根，会在更早的第一个实参上报 L0131。
        let body = flow.blocks[0].statements.split_off(1);
        flow.blocks[0].edge = Edge::Goto(1);
        flow.blocks.push(Block {
            statements: body,
            span: Span { start: 25, end: 80 },
            edge: Edge::Goto(1),
        });
        assert_eq!(check_flow(flow), reject(expected, at(1), prior));
    }
}

#[test]
fn a_failed_element_move_neither_consumes_the_root_nor_supplies_a_move_origin() {
    let mut flow = input(
        Root::Owned,
        false,
        &[(Own, FIRST), (Own, None), (Shared, None)],
    );
    arguments(&mut flow)[0].name = Some(ROOT_NAME);
    let errors = linear_diagnostics(&flow).unwrap();
    assert_eq!(errors.len(), 2);
    assert_eq!((errors[0].code, errors[0].span), ("MOVE_ELEMENT", at(0)));
    assert_eq!(
        (errors[1].code, errors[1].span),
        ("LOAN_UNAVAILABLE", at(2))
    );
    assert_eq!(errors[1].prior_move, Some(at(1)));

    let moved = consuming_call((Own, None), Known(0));
    let name = Span { start: 41, end: 43 };
    assert_eq!(
        check_flow(moved.clone()),
        reject("MOVE_UNAVAILABLE", name, None)
    );
    let errors = linear_diagnostics(&moved).unwrap();
    assert_eq!((errors[0].span, errors[0].prior_move), (name, Some(at(0))));
}

#[test]
fn element_moves_do_not_attempt_to_transfer_borrowed_roots_or_bypass_live_holds() {
    for root in [Root::Exclusive, Root::Shared, Root::Captured] {
        let mut flow = input(root, root == Root::Exclusive, &[(Own, FIRST)]);
        arguments(&mut flow)[0].name = Some(ROOT_NAME);
        assert_eq!(check_flow(flow), reject("MOVE_ELEMENT", at(0), None));
    }
    let mut held = consuming_call((Shared, SECOND), Known(0));
    let open = Span { start: 10, end: 20 };
    let statements = &mut held.blocks[0].statements;
    statements.insert(
        1,
        Statement {
            op: Op::BorrowOpen {
                tail: Box::default(),
                borrow: 0,
                source: argument(open, None),
                kind: BorrowKind::Shared,
            },
            span: open,
        },
    );
    statements.push(Statement {
        op: Op::BorrowClose(0),
        span: Span { start: 81, end: 82 },
    });
    assert_eq!(check_flow(held), reject("LOAN_CONFLICT", at(1), Some(open)));
}

#[test]
fn whole_value_queries_decline_element_moves_instead_of_claiming_a_root_transfer() {
    let mut flow = consuming_call((Shared, FIRST), Known(1));
    flow.types[0] = TypeClass::LexicalResource;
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
fn an_element_write_requires_a_container_and_an_unambiguous_target_with_its_root_name() {
    for bad in [
        (Some(Span { start: 38, end: 39 }), false, false),
        (Some(ROOT_NAME), true, false),
        (Some(ROOT_NAME), false, true),
    ] {
        let (name, receiver, copyable) = bad;
        let mut flow = input(Root::Owned, true, &[]);
        if copyable {
            flow.types[0] = TypeClass::Copyable;
        }
        flow.blocks[0].statements[1].op = Op::Write(Argument {
            name,
            receiver,
            ..argument(at(0), FIRST)
        });
        assert!(
            matches!(check_flow(flow), Err(Failure::Invalid(_))),
            "{bad:?}"
        );
    }
}

#[test]
fn a_revisiting_element_write_without_root_name_checks_availability_at_the_target_span() {
    let mut flow = input(Root::Owned, true, &[]);
    flow.blocks[0].statements.insert(
        1,
        Statement {
            op: Op::Move(0),
            span: Span { start: 34, end: 36 },
        },
    );
    flow.blocks[0].statements[2] = Statement {
        op: Op::Write(Argument {
            name: None,
            ..argument(at(0), FIRST)
        }),
        span: Span { start: 30, end: 45 },
    };
    assert_eq!(
        check_flow(flow),
        Err(Failure::Reject {
            code: "LOAN_UNAVAILABLE",
            span: at(0),
            local: 0,
            conflict: None,
        })
    );
}

#[test]
fn a_field_chain_element_write_checks_root_exclusivity_and_field_borrows() {
    let field_xs = FieldPlace {
        field: Field {
            owner: 0,
            ty: 0,
            span: Span { start: 1, end: 3 },
        },
        access: FieldAccess::ReadOnly,
    };
    let field_n = FieldPlace {
        field: Field {
            owner: 0,
            ty: 0,
            span: Span { start: 4, end: 5 },
        },
        access: FieldAccess::Inline,
    };
    let write_arg = Argument {
        field: Some(field_xs),
        ..argument(at(0), FIRST)
    };

    // 不可变根或只读字段上的可变容器元素写入均应接受。
    let mut owned = input(Root::Owned, false, &[]);
    owned.blocks[0].statements[1].op = Op::Write(write_arg);
    assert_eq!(check_flow(owned), Ok(()));

    // Shared 根上的字段链元素写入报 LOAN_IMMUTABLE。
    let mut shared = input(Root::Shared, false, &[]);
    shared.blocks[0].statements[1].op = Op::Write(write_arg);
    assert_eq!(
        check_flow(shared),
        Err(Failure::Reject {
            code: "LOAN_IMMUTABLE",
            span: at(0),
            local: 0,
            conflict: None,
        })
    );

    // 兄弟字段借用（h.n）不与 h.xs[0] 写入冲突；同字段借用（h.xs）报 LOAN_CONFLICT。
    let borrow_open = Span { start: 10, end: 18 };
    for (borrowed_field, expected) in [
        (field_n, Ok(())),
        (
            field_xs,
            Err(Failure::Reject {
                code: "LOAN_CONFLICT",
                span: at(0),
                local: 0,
                conflict: Some(borrow_open),
            }),
        ),
    ] {
        let mut flow = input(Root::Owned, false, &[]);
        flow.blocks[0].statements.insert(
            1,
            Statement {
                op: Op::BorrowOpen {
                    borrow: 0,
                    source: Argument {
                        local: 0,
                        span: borrow_open,
                        field: Some(borrowed_field),
                        element: None,
                        receiver: false,
                        name: None,
                    },
                    tail: Box::new([]),
                    kind: BorrowKind::Shared,
                },
                span: borrow_open,
            },
        );
        flow.blocks[0].statements[2].op = Op::Write(write_arg);
        flow.blocks[0].statements.insert(
            3,
            Statement {
                op: Op::BorrowClose(0),
                span: Span { start: 46, end: 47 },
            },
        );
        assert_eq!(check_flow(flow), expected);
    }

    // 跨类型字段的写入被图校验拒绝。
    let mut wrong_owner = input(Root::Owned, false, &[]);
    wrong_owner.blocks[0].statements[1].op = Op::Write(Argument {
        field: Some(FieldPlace {
            field: Field {
                owner: 1,
                ty: 0,
                span: Span { start: 1, end: 3 },
            },
            access: FieldAccess::Inline,
        }),
        ..argument(at(0), FIRST)
    });
    assert!(matches!(check_flow(wrong_owner), Err(Failure::Invalid(_))));
}
