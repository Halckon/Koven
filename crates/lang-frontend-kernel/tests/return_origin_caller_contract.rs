//! SPEC-1143：`return_origin::caller` 的多单元边界、参数置换恢复与作用域结束契约。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{Argument, Mode, Span, TypeClass, ValueParameter};
use lang_frontend_kernel::return_origin::caller::{
    self, ArgumentOrder, Event, Input as CallerInput, Outcome, Rejection,
};
use lang_frontend_kernel::return_origin::{
    self, Field, FieldReturn, Formal, Forward, Signature, UnitLengths,
};

const fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn callee_with_len<S>(source_len: S) -> return_origin::Input<S> {
    let formal = |start, ty| Formal {
        ty,
        mode: Mode::Shared,
        span: span(start, start + 1),
    };
    let sig = |start| Signature {
        parameters: [formal(start, 0), formal(start + 2, 0)],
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

fn use_view(start: usize) -> Event {
    Event::Use {
        operand: span(start + 5, start + 6),
        statement: span(start, start + 10),
    }
}

fn consume(local: usize, parameter: usize, start: usize) -> Event {
    Event::Consume {
        argument: Argument {
            local,
            span: span(start + 5, start + 6),
            field: None,
            element: None,
            receiver: false,
            name: None,
        },
        parameter,
        statement: span(start, start + 10),
    }
}

fn caller_input(events: Vec<Event>) -> CallerInput {
    CallerInput {
        owners: vec![0, 0],
        parameters: vec![
            ValueParameter {
                ty: 0,
                mode: Mode::Own,
                span: span(60, 70),
            },
            ValueParameter {
                ty: 0,
                mode: Mode::Own,
                span: span(70, 82),
            },
        ],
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
fn wrapper_and_caller_file_bounds_override_leaf_length_before_semantic_rejection() {
    let mut callee = callee_with_len(UnitLengths {
        leaf: 600,
        wrapper: 160,
    });
    callee.fields[0].span = span(500, 504);
    let proof = return_origin::prove_units(&callee).unwrap();
    assert!(std::ptr::eq(proof.field_declaration(), &callee.fields[0]));

    let mut caller = caller_input(vec![
        consume(1, 0, 120),
        use_view(145),
        Event::End { at: 155 },
    ]);
    caller.arguments[0].span = span(110, 111);
    caller.arguments[1].span = span(104, 105);
    assert_eq!(
        caller::check_in_wrapper(&proof, &caller, ArgumentOrder::Reversed),
        Ok(Outcome::Rejected {
            code: "L0135",
            local: 1,
            primary: span(125, 126),
            origin: span(104, 105),
            parameter: span(60, 70),
        })
    );

    // 越过 wrapper 长度但仍在 leaf 长度内的尾随事件必须报 Invalid。
    caller.events.push(consume(0, 0, 155));
    assert!(matches!(
        caller::check_in_wrapper(&proof, &caller, ArgumentOrder::Reversed),
        Err(Failure::Invalid(_))
    ));

    // 独立调用方文件边界：155 刚好覆盖到 End，154 则提前拒绝为 Invalid。
    let clean_caller = caller_input(vec![
        consume(1, 0, 120),
        use_view(145),
        Event::End { at: 155 },
    ]);
    assert_eq!(
        caller::check_in_caller_file(&proof, &clean_caller, ArgumentOrder::Declaration, 155),
        Ok(Outcome::Rejected {
            code: "L0135",
            local: 1,
            primary: span(125, 126),
            origin: span(110, 111),
            parameter: span(60, 70),
        })
    );
    assert!(matches!(
        caller::check_in_caller_file(&proof, &clean_caller, ArgumentOrder::Declaration, 154),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn diagnostics_recovery_under_reversed_order_keeps_first_move_origins() {
    let mut callee = callee_with_len(500);
    callee.leaf.parameters[0].ty = 2;
    callee.wrapper.parameters[0].ty = 2;
    let proof = return_origin::check(&callee).unwrap();

    let mut cfg = caller_input(vec![
        consume(0, 2, 120),
        consume(1, 0, 130),
        consume(0, 2, 140),
        use_view(150),
        Event::End { at: 160 },
        consume(1, 0, 160),
        consume(1, 1, 170),
    ]);
    cfg.owners[0] = 2;
    cfg.parameters.push(ValueParameter {
        ty: 2,
        mode: Mode::Own,
        span: span(82, 92),
    });
    cfg.arguments[0].span = span(110, 111);
    cfg.arguments[1].span = span(104, 105);

    let diags: Vec<Rejection> = caller::diagnostics(&proof, &cfg, ArgumentOrder::Reversed)
        .unwrap()
        .collect();
    assert_eq!(
        diags,
        [
            Rejection {
                code: "L0135",
                local: 1,
                primary: span(135, 136),
                origin: span(104, 105),
                parameter: span(60, 70),
            },
            Rejection {
                code: "L0131",
                local: 0,
                primary: span(145, 146),
                origin: span(125, 126),
                parameter: span(82, 92),
            },
            Rejection {
                code: "L0131",
                local: 1,
                primary: span(175, 176),
                origin: span(165, 166),
                parameter: span(70, 82),
            },
        ]
    );
}

#[test]
fn scope_exit_keeps_source_borrowed_until_boundary_and_rejects_misplaced_end() {
    let callee = callee_with_len(500);
    let proof = return_origin::check(&callee).unwrap();
    let scope = span(90, 160);

    let ok_cfg = caller_input(vec![
        use_view(125),
        consume(0, 0, 150),
        Event::End { at: 160 },
        consume(1, 0, 160),
    ]);
    assert_eq!(
        caller::check_at_scope_exit(&proof, &ok_cfg, ArgumentOrder::Declaration, scope),
        Ok(Outcome::Accepted {
            source: 1,
            field: 0,
            end: 160,
        })
    );
    // 同样的 End 在非作用域模式（最后使用结束）下属于非法。
    assert!(matches!(
        caller::check(&proof, &ok_cfg),
        Err(Failure::Invalid(_))
    ));

    // 作用域结束前移交源实参报 L0135。
    let conflict_cfg = caller_input(vec![consume(1, 0, 150), Event::End { at: 160 }]);
    assert_eq!(
        caller::check_at_scope_exit(&proof, &conflict_cfg, ArgumentOrder::Declaration, scope),
        Ok(Outcome::Rejected {
            code: "L0135",
            local: 1,
            primary: span(155, 156),
            origin: span(110, 111),
            parameter: span(60, 70),
        })
    );

    // 缺失、提前、重复的 End 事件均报 Invalid。
    for bad in [
        vec![],
        vec![Event::End { at: 135 }],
        vec![Event::End { at: 160 }, Event::End { at: 160 }],
    ] {
        assert!(matches!(
            caller::check_at_scope_exit(
                &proof,
                &caller_input(bad),
                ArgumentOrder::Declaration,
                scope
            ),
            Err(Failure::Invalid(_))
        ));
    }
}
