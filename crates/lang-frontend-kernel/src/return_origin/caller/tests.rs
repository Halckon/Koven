use super::*;
use crate::return_origin::{self, Field, FieldReturn, Formal, Forward, Signature};

const fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn callee() -> return_origin::Input {
    callee_with_len(500)
}

fn callee_with_len<S>(source_len: S) -> return_origin::Input<S> {
    let formal = |start| Formal {
        ty: 0,
        mode: Mode::Shared,
        span: span(start, start + 1),
    };
    let sig = |start| Signature {
        parameters: [formal(start), formal(start + 2)],
        from: 1,
        result: 1,
    };
    return_origin::Input {
        source_len,
        types: vec![
            TypeClass::PureMoveOnly,
            TypeClass::Copyable,
            TypeClass::PureMoveOnly,
        ],
        fields: vec![Field {
            owner: 0,
            ty: 1,
            span: span(1, 2),
            stable: true,
        }],
        leaf: sig(10),
        returned: FieldReturn {
            root: 1,
            field: 0,
            span: span(20, 25),
        },
        wrapper: sig(30),
        exits: vec![Forward {
            arguments: [0, 1],
            span: span(40, 50),
        }],
    }
}

#[test]
fn wrapper_caller_keeps_leaf_field_identity_and_bounds_all_events_by_the_wrapper() {
    let mut callee = callee_with_len(return_origin::UnitLengths {
        leaf: 500,
        wrapper: 155,
    });
    callee.fields[0].span = span(420, 424);
    let proof = return_origin::prove_units(&callee).unwrap();
    assert!(std::ptr::eq(proof.field_declaration(), &callee.fields[0]));
    let mut caller = input(vec![consume(1, 120), use_view(145), Event::End { at: 155 }]);
    caller.arguments[0].span = span(110, 111);
    caller.arguments[1].span = span(104, 105);
    assert_eq!(
        check_in_wrapper(&proof, &caller, ArgumentOrder::Reversed),
        Ok(Outcome::Rejected {
            code: "L0135",
            local: 1,
            primary: span(125, 126),
            origin: span(104, 105),
            parameter: span(60, 70),
        })
    );
    // 即使已有冲突，后续越过 wrapper 而仍在 leaf 长度内的事件也须先判为无效。
    caller.events.push(consume(0, 156));
    assert!(matches!(
        check_in_wrapper(&proof, &caller, ArgumentOrder::Reversed),
        Err(Failure::Invalid(_))
    ));

    callee.source_len.leaf = 25;
    callee.fields[0].span = span(1, 2);
    let proof = return_origin::prove_units(&callee).unwrap();
    let caller = input(vec![use_view(145), Event::End { at: 155 }]);
    assert_eq!(
        check_in_wrapper(&proof, &caller, ArgumentOrder::Declaration),
        Ok(Outcome::Accepted {
            source: 1,
            field: 0,
            end: 155
        })
    );
}

#[test]
fn separate_caller_bounds_do_not_follow_either_callee_file() {
    let callee = callee_with_len(UnitLengths {
        leaf: 500,
        wrapper: 50,
    });
    let proof = return_origin::prove_units(&callee).unwrap();
    let caller = input(vec![consume(1, 120), use_view(145), Event::End { at: 155 }]);
    let check = |len| check_in_caller_file(&proof, &caller, ArgumentOrder::Declaration, len);
    assert_eq!(
        check(155),
        Ok(Outcome::Rejected {
            code: "L0135",
            local: 1,
            primary: span(125, 126),
            origin: span(110, 111),
            parameter: span(60, 70),
        })
    );
    // 最后读取越过调用方边界时，先拒绝错图，即使前面已有借用冲突。
    assert!(matches!(check(154), Err(Failure::Invalid(_))));
    let mut foreign = caller;
    foreign.parameters[0].span = span(420, 424);
    assert!(matches!(
        check_in_caller_file(&proof, &foreign, ArgumentOrder::Declaration, 155),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn a_wrapper_scope_must_end_in_its_own_file_even_when_a_move_already_conflicts() {
    let callee = callee_with_len(UnitLengths {
        leaf: 500,
        wrapper: 155,
    });
    let proof = return_origin::prove_units(&callee).unwrap();
    let order = ArgumentOrder::Declaration;
    let scope = span(90, 155);
    let valid = input(vec![consume(1, 120), Event::End { at: 155 }]);
    assert!(matches!(
        check_in_wrapper_at_scope_exit(&proof, &valid, order, scope),
        Ok(Outcome::Rejected { code: "L0135", .. })
    ));
    let beyond = input(vec![consume(1, 120), Event::End { at: 156 }]);
    assert_eq!(
        check_in_wrapper_at_scope_exit(&proof, &beyond, order, span(90, 156)),
        Err(Failure::Invalid("invalid borrow binding scope"))
    );
    let last_use = input(vec![use_view(125), Event::End { at: 135 }]);
    assert!(matches!(
        check_in_wrapper_at_scope_exit(&proof, &last_use, order, scope),
        Err(Failure::Invalid(_))
    ));
}

fn use_view(start: usize) -> Event {
    Event::Use {
        operand: span(start + 5, start + 6),
        statement: span(start, start + 10),
    }
}

fn consume(local: usize, start: usize) -> Event {
    Event::Consume {
        argument: Argument {
            local,
            span: span(start + 5, start + 6),
            field: None,
            element: None,
            receiver: false,
            name: None,
        },
        parameter: 0,
        statement: span(start, start + 10),
    }
}

fn input(events: Vec<Event>) -> Input {
    Input {
        owners: vec![0, 0],
        parameters: vec![ValueParameter {
            ty: 0,
            mode: Mode::Own,
            span: span(60, 70),
        }],
        initializer: span(98, 116),
        call: span(100, 115),
        arguments: [
            Argument {
                local: 0,
                span: span(104, 105),
                field: None,
                element: None,
                receiver: false,
                name: None,
            },
            Argument {
                local: 1,
                span: span(110, 111),
                field: None,
                element: None,
                receiver: false,
                name: None,
            },
        ],
        events,
    }
}

#[test]
fn reversed_operands_keep_formal_types_and_the_selected_source_occurrence() {
    let mut callee = callee();
    callee.leaf.parameters[0].ty = 2;
    callee.wrapper.parameters[0].ty = 2;
    let proof = return_origin::check(&callee).unwrap();
    let mut cfg = input(vec![consume(1, 120), use_view(145), Event::End { at: 155 }]);
    cfg.owners[0] = 2;
    cfg.arguments[0].span = span(110, 111);
    cfg.arguments[1].span = span(104, 105);
    assert_eq!(
        check_with_order(&proof, &cfg, ArgumentOrder::Reversed),
        Ok(Outcome::Rejected {
            code: "L0135",
            local: 1,
            primary: span(125, 126),
            origin: span(104, 105),
            parameter: span(60, 70),
        })
    );
    assert_eq!(
        check(&proof, &cfg),
        Err(Failure::Invalid(
            "invalid borrow initializer or call operand order"
        ))
    );
    cfg.owners.swap(0, 1);
    assert_eq!(
        check_with_order(&proof, &cfg, ArgumentOrder::Reversed),
        Err(Failure::Invalid(
            "incorrect owner type or argument location"
        ))
    );
}

#[test]
fn recovery_preserves_each_first_move_and_the_actual_consuming_parameter() {
    let callee = callee();
    let proof = return_origin::check(&callee).unwrap();
    let mut cfg = input(vec![
        consume(0, 120),
        consume(1, 130),
        consume(0, 140),
        use_view(150),
        Event::End { at: 160 },
        consume(1, 160),
        Event::Consume {
            argument: Argument {
                local: 0,
                span: span(175, 176),
                field: None,
                element: None,
                receiver: false,
                name: None,
            },
            parameter: 1,
            statement: span(170, 180),
        },
        consume(1, 180),
    ]);
    cfg.parameters.push(ValueParameter {
        ty: 0,
        mode: Mode::Own,
        span: span(70, 82),
    });
    let rejected = |code, local, start, origin, parameter: usize| Rejection {
        code,
        local,
        primary: span(start, start + 1),
        origin: span(origin, origin + 1),
        parameter: cfg.parameters[parameter].span,
    };
    assert_eq!(
        diagnostics(&proof, &cfg, ArgumentOrder::Declaration)
            .unwrap()
            .collect::<Vec<_>>(),
        [
            rejected("L0135", 1, 135, 110, 0),
            rejected("L0131", 0, 145, 125, 0),
            rejected("L0131", 0, 175, 125, 1),
            rejected("L0131", 1, 185, 165, 0),
        ]
    );
}

#[test]
fn a_late_invalid_or_unsupported_event_prevents_even_the_first_diagnostic() {
    let callee = callee();
    let proof = return_origin::check(&callee).unwrap();
    let mut cfg = input(vec![consume(1, 120), use_view(130), Event::End { at: 140 }]);
    cfg.events.push(consume(99, 150));
    assert!(matches!(
        diagnostics(&proof, &cfg, ArgumentOrder::Declaration),
        Err(Failure::Invalid(_))
    ));
    cfg.parameters.push(ValueParameter {
        ty: 0,
        mode: Mode::Shared,
        span: span(72, 80),
    });
    cfg.events[3] = Event::Consume {
        argument: Argument {
            local: 0,
            span: span(155, 156),
            field: None,
            element: None,
            receiver: false,
            name: None,
        },
        parameter: 1,
        statement: span(150, 160),
    };
    assert!(matches!(
        diagnostics(&proof, &cfg, ArgumentOrder::Declaration),
        Err(Failure::Unsupported(_))
    ));
}

#[test]
fn either_order_requires_disjoint_nonempty_operands_within_the_call() {
    let callee = callee();
    let proof = return_origin::check(&callee).unwrap();
    let mut cfg = input(vec![Event::End { at: 116 }]);
    for order in [ArgumentOrder::Declaration, ArgumentOrder::Reversed] {
        for (first, second, valid) in [
            (span(100, 105), span(105, 115), true),
            (span(105, 115), span(100, 105), false),
            (span(101, 108), span(107, 111), false),
            (span(103, 107), span(103, 107), false),
            (span(103, 103), span(106, 108), false),
            (span(103, 104), span(106, 106), false),
            (span(99, 101), span(106, 109), false),
            (span(101, 104), span(114, 116), false),
        ] {
            let spans = match order {
                ArgumentOrder::Declaration => [first, second],
                ArgumentOrder::Reversed => [second, first],
            };
            for (argument, span) in cfg.arguments.iter_mut().zip(spans) {
                argument.span = span;
            }
            let result = check_with_order(&proof, &cfg, order);
            if valid {
                assert!(
                    matches!(result, Ok(Outcome::Accepted { .. })),
                    "{order:?} {spans:?}"
                );
            } else {
                assert!(
                    matches!(result, Err(Failure::Invalid(_))),
                    "{order:?} {spans:?}"
                );
            }
        }
    }
}

#[test]
fn a_source_can_move_after_the_inner_scope_and_remains_borrowed_through_its_exit() {
    let callee = callee();
    let proof = return_origin::check(&callee).unwrap();
    let scope = span(90, 160);
    let end = Event::End { at: scope.end };
    let mut cfg = input(vec![use_view(125), consume(0, 150), end, consume(1, 160)]);
    assert_eq!(
        check_at_scope_exit(&proof, &cfg, ArgumentOrder::Declaration, scope),
        Ok(Outcome::Accepted {
            source: 1,
            field: 0,
            end: 160
        })
    );
    assert_eq!(
        check(&proof, &cfg),
        Err(Failure::Invalid(
            "expected borrow end after the complete last use or unused initializer"
        ))
    );

    cfg.arguments[0].span = span(110, 111);
    cfg.arguments[1].span = span(104, 105);
    cfg.events[1] = consume(1, 150);
    assert_eq!(
        check_at_scope_exit(&proof, &cfg, ArgumentOrder::Reversed, scope),
        Ok(Outcome::Rejected {
            code: "L0135",
            local: 1,
            primary: span(155, 156),
            origin: span(104, 105),
            parameter: span(60, 70)
        })
    );

    let cfg = input(vec![end, consume(1, 160)]);
    assert!(matches!(
        check_at_scope_exit(&proof, &cfg, ArgumentOrder::Declaration, scope),
        Ok(Outcome::Accepted { end: 160, .. })
    ));
}

#[test]
fn a_scope_path_requires_one_end_in_order_even_when_an_earlier_move_conflicts() {
    let callee = callee();
    let proof = return_origin::check(&callee).unwrap();
    let scope = span(90, 160);
    let end = |at| Event::End { at };
    for events in [
        vec![],
        vec![end(116)],
        vec![end(159)],
        vec![end(161)],
        vec![end(160), end(160)],
        vec![end(160), consume(1, 140)],
        vec![consume(1, 160), end(160)],
        vec![consume(1, 155), end(160)],
        vec![end(160), consume(1, 155)],
        vec![use_view(155), end(160)],
        vec![consume(1, 120), end(160), use_view(160)],
    ] {
        assert!(
            matches!(
                check_at_scope_exit(
                    &proof,
                    &input(events.clone()),
                    ArgumentOrder::Declaration,
                    scope
                ),
                Err(Failure::Invalid(_))
            ),
            "{events:?}"
        );
    }
    for bad_scope in [span(90, 501), span(98, 98), span(99, 160), span(90, 115)] {
        let cfg = input(vec![end(bad_scope.end)]);
        assert!(
            matches!(
                check_at_scope_exit(&proof, &cfg, ArgumentOrder::Declaration, bad_scope),
                Err(Failure::Invalid(_))
            ),
            "{bad_scope:?}"
        );
    }
}

#[test]
fn only_the_selected_argument_survives_normal_return_even_when_both_alias() {
    let callee = callee();
    let proof = return_origin::check(&callee).unwrap();
    let mut cfg = input(vec![
        consume(0, 120),
        use_view(145),
        Event::End { at: 155 },
        consume(1, 160),
    ]);
    assert_eq!(
        check(&proof, &cfg),
        Ok(Outcome::Accepted {
            source: 1,
            field: 0,
            end: 155
        })
    );
    cfg.arguments[1].local = 0;
    assert_eq!(
        check(&proof, &cfg),
        Ok(Outcome::Rejected {
            code: "L0135",
            local: 0,
            primary: span(125, 126),
            origin: span(110, 111),
            parameter: span(60, 70),
        })
    );
}

#[test]
fn an_unused_result_ends_at_its_binding_and_repeated_handoffs_name_both_call_sites() {
    let callee = callee();
    let proof = return_origin::check(&callee).unwrap();
    let mut cfg = input(vec![Event::End { at: 116 }, consume(1, 120)]);
    assert_eq!(
        check(&proof, &cfg),
        Ok(Outcome::Accepted {
            source: 1,
            field: 0,
            end: 116
        })
    );
    cfg.parameters.push(ValueParameter {
        ty: 0,
        mode: Mode::Own,
        span: span(70, 82),
    });
    cfg.events.push(Event::Consume {
        argument: Argument {
            local: 1,
            span: span(155, 156),
            field: None,
            element: None,
            receiver: false,
            name: None,
        },
        parameter: 1,
        statement: span(150, 160),
    });
    assert_eq!(
        check(&proof, &cfg),
        Ok(Outcome::Rejected {
            code: "L0131",
            local: 1,
            primary: span(155, 156),
            origin: span(125, 126),
            parameter: span(70, 82),
        })
    );
}

#[test]
fn end_is_unique_and_exactly_after_the_last_complete_use_statement() {
    let callee = callee();
    let proof = return_origin::check(&callee).unwrap();
    let end = |at| Event::End { at };
    for events in [
        vec![],
        vec![use_view(145)],
        vec![end(115)],
        vec![end(116), end(116)],
        vec![use_view(145), end(151)],
        vec![use_view(145), end(155), use_view(170)],
        vec![use_view(145), consume(0, 160), end(155)],
        vec![consume(1, 120), end(116), use_view(145)],
    ] {
        assert!(
            matches!(
                check(&proof, &input(events.clone())),
                Err(Failure::Invalid(_))
            ),
            "{events:?}"
        );
    }
    let cfg = input(vec![use_view(145), use_view(170), end(180)]);
    assert!(matches!(
        check(&proof, &cfg),
        Ok(Outcome::Accepted { end: 180, .. })
    ));
}

#[test]
fn two_view_operands_of_one_statement_end_only_after_the_whole_call() {
    let callee = callee();
    let proof = return_origin::check(&callee).unwrap();
    let use_at = |start, end| Event::Use {
        operand: span(start, end),
        statement: span(145, 165),
    };
    let first = use_at(149, 153);
    let second = use_at(155, 159);
    let end = Event::End { at: 165 };
    assert!(matches!(
        check(&proof, &input(vec![first, second, end, consume(1, 170)])),
        Ok(Outcome::Accepted { end: 165, .. })
    ));
    for bad in [
        vec![second, first, end],
        vec![first, first, end],
        vec![first, use_at(152, 155), end],
        vec![first, end, second],
    ] {
        assert!(matches!(
            check(&proof, &input(bad)),
            Err(Failure::Invalid(_))
        ));
    }
}

#[test]
fn validate_the_entire_typed_caller_before_any_move_conflict() {
    let callee = callee();
    let proof = return_origin::check(&callee).unwrap();
    let bad: &[fn(&mut Input)] = &[
        |i| i.owners[1] = 2,
        |i| i.owners[0] = usize::MAX,
        |i| i.arguments.swap(0, 1),
        |i| i.arguments[0].local = 2,
        |i| i.arguments[0].span = span(98, 99),
        |i| i.arguments[0].element = Some(crate::input::ElementIndex::Unknown),
        |i| i.call.end = 119,
        |i| i.parameters[0].ty = 2,
        |i| i.parameters[0].span = span(500, 501),
        |i| {
            i.events[1] = Event::Use {
                operand: span(160, 161),
                statement: span(145, 155),
            }
        },
        |i| i.events.push(consume(2, 170)),
        |i| i.events.push(consume(0, 125)),
    ];
    for change in bad {
        let mut cfg = input(vec![consume(1, 120), use_view(145), Event::End { at: 155 }]);
        change(&mut cfg);
        assert!(matches!(check(&proof, &cfg), Err(Failure::Invalid(_))));
    }
}

#[test]
fn a_copyable_operand_or_a_non_own_parameter_is_outside_the_move_profile() {
    let callee = callee();
    let proof = return_origin::check(&callee).unwrap();
    let mut cfg = input(vec![Event::End { at: 116 }, consume(2, 120)]);
    cfg.owners.push(1);
    cfg.parameters[0].ty = 1;
    assert!(matches!(check(&proof, &cfg), Err(Failure::Unsupported(_))));
    cfg.owners[2] = 0;
    cfg.parameters[0].ty = 0;
    cfg.parameters[0].mode = Mode::Shared;
    assert!(matches!(check(&proof, &cfg), Err(Failure::Unsupported(_))));
}
