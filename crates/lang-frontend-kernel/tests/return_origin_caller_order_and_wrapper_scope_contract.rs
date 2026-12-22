//! SPEC-1188：`return_origin::caller::check_with_order` 与 `check_in_wrapper_at_scope_exit` 的求值顺序及 wrapper 作用域退出契约。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{Argument, Mode, Span, TypeClass, ValueParameter};
use lang_frontend_kernel::return_origin::caller::{
    self, ArgumentOrder, Event, Input as CallerInput, Outcome,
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
                ty: 2,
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
fn check_with_order_validates_operand_order_preserves_formal_types_and_reports_origin() {
    let mut callee = callee_with_len(500);
    callee.leaf.parameters[0].ty = 2;
    callee.wrapper.parameters[0].ty = 2;
    let proof = return_origin::check(&callee).unwrap();

    let mut cfg = caller_input(vec![
        consume(1, 0, 120),
        use_view(145),
        Event::End { at: 155 },
    ]);
    cfg.owners[0] = 2;
    cfg.arguments[0].span = span(110, 111);
    cfg.arguments[1].span = span(104, 105);

    // 逆序具名实参下按形参身份核对类型，L0135 的 origin 指向所选来源实参实际源码区间。
    assert_eq!(
        caller::check_with_order(&proof, &cfg, ArgumentOrder::Reversed),
        Ok(Outcome::Rejected {
            code: "L0135",
            local: 1,
            primary: span(125, 126),
            origin: span(104, 105),
            parameter: span(60, 70),
        })
    );
    // 顺序模式拒绝逆序实参位置。
    assert_eq!(
        caller::check_with_order(&proof, &cfg, ArgumentOrder::Declaration),
        Err(Failure::Invalid(
            "invalid borrow initializer or call operand order"
        ))
    );

    // 合法的逆序调用：非来源实参 0 可在借用期间移交，来源实参 1 在 End 后移交。
    let mut accepted = caller_input(vec![
        consume(0, 1, 120),
        use_view(145),
        Event::End { at: 155 },
        consume(1, 0, 160),
    ]);
    accepted.owners[0] = 2;
    accepted.arguments[0].span = span(110, 111);
    accepted.arguments[1].span = span(104, 105);
    assert_eq!(
        caller::check_with_order(&proof, &accepted, ArgumentOrder::Reversed),
        Ok(Outcome::Accepted {
            source: 1,
            field: 0,
            end: 155,
        })
    );

    // 交换 owners 破坏形参类型绑定时必须拒绝为 Invalid。
    accepted.owners.swap(0, 1);
    assert_eq!(
        caller::check_with_order(&proof, &accepted, ArgumentOrder::Reversed),
        Err(Failure::Invalid(
            "incorrect owner type or argument location"
        ))
    );

    // 两种顺序均要求两个实参非空、互不重叠且位于 call 区间内。
    let mut base = caller_input(vec![Event::End { at: 116 }]);
    base.owners[0] = 2;
    for order in [ArgumentOrder::Declaration, ArgumentOrder::Reversed] {
        for (first, second) in [
            (span(101, 108), span(107, 111)),
            (span(103, 103), span(106, 108)),
            (span(99, 101), span(106, 109)),
            (span(101, 104), span(114, 116)),
        ] {
            let spans = match order {
                ArgumentOrder::Declaration => [first, second],
                ArgumentOrder::Reversed => [second, first],
            };
            base.arguments[0].span = spans[0];
            base.arguments[1].span = spans[1];
            assert!(
                matches!(
                    caller::check_with_order(&proof, &base, order),
                    Err(Failure::Invalid(_))
                ),
                "{order:?} {spans:?}"
            );
        }
    }
}

#[test]
fn check_in_wrapper_at_scope_exit_bounds_by_wrapper_and_allows_post_scope_consume() {
    let mut callee = callee_with_len(UnitLengths {
        leaf: 600,
        wrapper: 165,
    });
    callee.fields[0].span = span(500, 504);
    let proof = return_origin::prove_units(&callee).unwrap();
    let scope = span(90, 155);

    // 作用域内使用与消费非来源实参 0，在 scope.end 结束借用后消费来源实参 1：接受。
    let mut ok_cfg = caller_input(vec![
        use_view(120),
        consume(0, 0, 140),
        Event::End { at: 155 },
        consume(1, 0, 155),
    ]);
    assert_eq!(
        caller::check_in_wrapper_at_scope_exit(&proof, &ok_cfg, ArgumentOrder::Declaration, scope),
        Ok(Outcome::Accepted {
            source: 1,
            field: 0,
            end: 155,
        })
    );

    // 逆序实参下在作用域内移交来源实参 1 报 L0135，origin 指向逆序后的 104..105。
    ok_cfg.arguments[0].span = span(110, 111);
    ok_cfg.arguments[1].span = span(104, 105);
    ok_cfg.events[1] = consume(1, 0, 140);
    assert_eq!(
        caller::check_in_wrapper_at_scope_exit(&proof, &ok_cfg, ArgumentOrder::Reversed, scope),
        Ok(Outcome::Rejected {
            code: "L0135",
            local: 1,
            primary: span(145, 146),
            origin: span(104, 105),
            parameter: span(60, 70),
        })
    );

    // leaf 短于 wrapper 时，wrapper 坐标仍然独立生效。
    let short_leaf = callee_with_len(UnitLengths {
        leaf: 25,
        wrapper: 165,
    });
    let short_proof = return_origin::prove_units(&short_leaf).unwrap();
    let simple = caller_input(vec![Event::End { at: 155 }, consume(1, 0, 155)]);
    assert_eq!(
        caller::check_in_wrapper_at_scope_exit(
            &short_proof,
            &simple,
            ArgumentOrder::Declaration,
            scope
        ),
        Ok(Outcome::Accepted {
            source: 1,
            field: 0,
            end: 155,
        })
    );
}

#[test]
fn check_in_wrapper_at_scope_exit_prioritizes_structural_invalid_over_earlier_conflict() {
    let callee = callee_with_len(UnitLengths {
        leaf: 600,
        wrapper: 155,
    });
    let proof = return_origin::prove_units(&callee).unwrap();
    let order = ArgumentOrder::Declaration;
    let scope = span(90, 155);

    // 即使已有 L0135 冲突，scope 超出 wrapper 长度（156 > 155，尽管 < leaf 600）也须先报 Invalid。
    let beyond_wrapper = caller_input(vec![consume(1, 0, 120), Event::End { at: 156 }]);
    assert_eq!(
        caller::check_in_wrapper_at_scope_exit(&proof, &beyond_wrapper, order, span(90, 156)),
        Err(Failure::Invalid("invalid borrow binding scope"))
    );

    // 提前按最后使用结束而非 scope.end，报 Invalid。
    let premature_end = caller_input(vec![
        consume(1, 0, 120),
        use_view(130),
        Event::End { at: 140 },
    ]);
    assert_eq!(
        caller::check_in_wrapper_at_scope_exit(&proof, &premature_end, order, scope),
        Err(Failure::Invalid(
            "expected borrow end at the binding scope exit"
        ))
    );

    // 作用域外出现 Use（即使前面有 L0135 且 wrapper 长度足够容纳该语句）报 Invalid。
    let larger_wrapper = callee_with_len(UnitLengths {
        leaf: 600,
        wrapper: 200,
    });
    let larger_proof = return_origin::prove_units(&larger_wrapper).unwrap();
    let use_after_scope = caller_input(vec![
        consume(1, 0, 120),
        Event::End { at: 155 },
        use_view(160),
    ]);
    assert_eq!(
        caller::check_in_wrapper_at_scope_exit(&larger_proof, &use_after_scope, order, scope),
        Err(Failure::Invalid(
            "invalid statement across borrow scope exit"
        ))
    );

    // 缺失、重复或错位 End 均报 Invalid。
    for bad_events in [
        vec![consume(1, 0, 120)],
        vec![Event::End { at: 155 }, Event::End { at: 155 }],
        vec![Event::End { at: 155 }, consume(1, 0, 140)],
    ] {
        assert!(
            matches!(
                caller::check_in_wrapper_at_scope_exit(
                    &larger_proof,
                    &caller_input(bad_events.clone()),
                    order,
                    scope
                ),
                Err(Failure::Invalid(_))
            ),
            "{bad_events:?}"
        );
    }
}
