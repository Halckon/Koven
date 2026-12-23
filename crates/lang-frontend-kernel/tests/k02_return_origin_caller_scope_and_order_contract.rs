//! P1 / K02 `return_origin::caller` 实参顺序、作用域结束借用与跨文件调用方契约测试。
//!
//! 严格位于 ADR-0048 只读内核契约边界内：核对 `ArgumentOrder::Reversed`、`check_at_scope_exit`、
//! `check_in_wrapper`/`check_in_caller_file` 与 `diagnostics` 的 `L0135`/`L0131` 判定及 fail-closed。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{Argument, Mode, Span, TypeClass};
use lang_frontend_kernel::return_origin::{
    self, Field, FieldReturn, Formal, Forward, Input as OriginInput, Signature, UnitLengths,
    caller::{self, ArgumentOrder, Event, Input as CallerInput, Outcome, ValueParameter},
};

fn sp(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn arg(local: usize, span: Span) -> Argument {
    Argument {
        local,
        span,
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

fn sig(from: usize, base: usize) -> Signature {
    Signature {
        parameters: [
            Formal {
                ty: 0,
                mode: Mode::Shared,
                span: sp(base, base + 2),
            },
            Formal {
                ty: 0,
                mode: Mode::Shared,
                span: sp(base + 3, base + 5),
            },
        ],
        from,
        result: 1,
    }
}

fn single_file_origin() -> OriginInput {
    OriginInput {
        source_len: 200,
        types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
        fields: vec![Field {
            owner: 0,
            ty: 1,
            span: sp(2, 6),
            stable: true,
        }],
        leaf: sig(1, 10),
        returned: FieldReturn {
            root: 1,
            field: 0,
            span: sp(20, 28),
        },
        wrapper: sig(0, 30),
        exits: vec![Forward {
            arguments: [1, 0],
            span: sp(40, 50),
        }],
    }
}

#[test]
fn k02_caller_reversed_order_tracks_selected_source_and_reports_l0135_l0131() {
    let origin = single_file_origin();
    let proof = return_origin::check(&origin).expect("valid origin proof");

    // wrapper.from = 0，arguments[0] 是 local 0（在源码中位于后方），arguments[1] 是 local 1（前方）。
    let valid = CallerInput {
        owners: vec![0, 0],
        parameters: vec![ValueParameter {
            ty: 0,
            mode: Mode::Own,
            span: sp(60, 64),
        }],
        initializer: sp(70, 95),
        call: sp(75, 94),
        arguments: [arg(0, sp(85, 90)), arg(1, sp(76, 80))],
        events: vec![
            // 借用期间消费无关根 local 1 -> 合法。
            Event::Consume {
                argument: arg(1, sp(100, 104)),
                parameter: 0,
                statement: sp(98, 106),
            },
            Event::Use {
                operand: sp(110, 114),
                statement: sp(108, 116),
            },
            Event::End { at: 116 },
            // 借用结束后消费来源根 local 0 -> 合法。
            Event::Consume {
                argument: arg(0, sp(120, 124)),
                parameter: 0,
                statement: sp(118, 126),
            },
        ],
    };
    assert_eq!(
        caller::check_with_order(&proof, &valid, ArgumentOrder::Reversed),
        Ok(Outcome::Accepted {
            source: 0,
            field: 0,
            end: 116,
        })
    );

    // 借用尚未结束时消费来源根 local 0（L0135），且对已消费的 local 1 二次消费（L0131）。
    let mut bad = valid;
    bad.events = vec![
        Event::Consume {
            argument: arg(1, sp(100, 104)),
            parameter: 0,
            statement: sp(98, 106),
        },
        Event::Consume {
            argument: arg(0, sp(110, 114)),
            parameter: 0,
            statement: sp(108, 116),
        },
        Event::Use {
            operand: sp(120, 124),
            statement: sp(118, 126),
        },
        Event::End { at: 126 },
        Event::Consume {
            argument: arg(1, sp(130, 134)),
            parameter: 0,
            statement: sp(128, 136),
        },
    ];
    let diags: Vec<_> = caller::diagnostics(&proof, &bad, ArgumentOrder::Reversed)
        .expect("valid caller trace")
        .collect();
    assert_eq!(diags.len(), 2);
    assert_eq!(
        (diags[0].code, diags[0].local, diags[0].origin),
        ("L0135", 0, sp(85, 90))
    );
    assert_eq!(
        (diags[1].code, diags[1].local, diags[1].origin),
        ("L0131", 1, sp(100, 104))
    );
}

#[test]
fn k02_caller_scope_exit_holds_loan_until_scope_end_and_rejects_early_consume() {
    let origin = single_file_origin();
    let proof = return_origin::check(&origin).expect("valid origin proof");
    let scope = sp(68, 130);

    // 作用域结束前消费来源根 local 0 -> L0135；作用域结束后消费 -> Accepted。
    let early = CallerInput {
        owners: vec![0, 0],
        parameters: vec![ValueParameter {
            ty: 0,
            mode: Mode::Own,
            span: sp(60, 64),
        }],
        initializer: sp(70, 95),
        call: sp(75, 94),
        arguments: [arg(0, sp(76, 80)), arg(1, sp(85, 90))],
        events: vec![
            Event::Use {
                operand: sp(100, 104),
                statement: sp(98, 106),
            },
            Event::Consume {
                argument: arg(0, sp(112, 116)),
                parameter: 0,
                statement: sp(110, 118),
            },
            Event::End { at: 130 },
        ],
    };
    assert_eq!(
        caller::check_at_scope_exit(&proof, &early, ArgumentOrder::Declaration, scope),
        Ok(Outcome::Rejected {
            code: "L0135",
            local: 0,
            primary: sp(112, 116),
            origin: sp(76, 80),
            parameter: sp(60, 64),
        })
    );

    let mut after_scope = early;
    after_scope.events = vec![
        Event::Use {
            operand: sp(100, 104),
            statement: sp(98, 106),
        },
        Event::End { at: 130 },
        Event::Consume {
            argument: arg(0, sp(136, 140)),
            parameter: 0,
            statement: sp(134, 142),
        },
    ];
    assert_eq!(
        caller::check_at_scope_exit(&proof, &after_scope, ArgumentOrder::Declaration, scope),
        Ok(Outcome::Accepted {
            source: 0,
            field: 0,
            end: 130,
        })
    );
}

#[test]
fn k02_caller_cross_file_and_malformed_end_witness_fail_closed() {
    let cross = OriginInput {
        source_len: UnitLengths {
            leaf: 40,
            wrapper: 160,
        },
        types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
        fields: vec![Field {
            owner: 0,
            ty: 1,
            span: sp(2, 6),
            stable: true,
        }],
        leaf: sig(1, 10),
        returned: FieldReturn {
            root: 1,
            field: 0,
            span: sp(20, 28),
        },
        wrapper: sig(0, 30),
        exits: vec![Forward {
            arguments: [1, 0],
            span: sp(40, 50),
        }],
    };
    let proof = return_origin::prove_units(&cross).expect("valid cross-unit proof");

    let valid = CallerInput {
        owners: vec![0, 0],
        parameters: vec![ValueParameter {
            ty: 0,
            mode: Mode::Own,
            span: sp(60, 64),
        }],
        initializer: sp(70, 95),
        call: sp(75, 94),
        arguments: [arg(0, sp(76, 80)), arg(1, sp(85, 90))],
        events: vec![Event::End { at: 95 }],
    };
    assert_eq!(
        caller::check_in_wrapper(&proof, &valid, ArgumentOrder::Declaration),
        Ok(Outcome::Accepted {
            source: 0,
            field: 0,
            end: 95,
        })
    );
    assert_eq!(
        caller::check_in_caller_file(&proof, &valid, ArgumentOrder::Declaration, 120),
        Ok(Outcome::Accepted {
            source: 0,
            field: 0,
            end: 95,
        })
    );

    // 重复 End 或缺少 End -> Failure::Invalid。
    let mut dup_end = valid;
    dup_end.events.push(Event::End { at: 95 });
    assert!(matches!(
        caller::check_in_wrapper(&proof, &dup_end, ArgumentOrder::Declaration),
        Err(Failure::Invalid(_))
    ));
    dup_end.events.clear();
    assert!(matches!(
        caller::check_in_wrapper(&proof, &dup_end, ArgumentOrder::Declaration),
        Err(Failure::Invalid(_))
    ));
}
