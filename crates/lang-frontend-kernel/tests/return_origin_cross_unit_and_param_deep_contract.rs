//! SPEC-1190：`return_origin` 与 `return_origin::caller` 跨单元坐标、别名实参、同句多读与参数来源深化契约。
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

fn callee_with_len<S>(source_len: S, wrapper_from: usize) -> return_origin::Input<S> {
    let formal = |start| Formal {
        ty: 0,
        mode: Mode::Shared,
        span: span(start, start + 1),
    };
    return_origin::Input {
        source_len,
        types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
        fields: vec![Field {
            owner: 0,
            ty: 1,
            span: span(1, 2),
            stable: true,
        }],
        leaf: Signature {
            parameters: [formal(10), formal(12)],
            from: 1,
            result: 1,
        },
        returned: FieldReturn {
            root: 1,
            field: 0,
            span: span(20, 25),
        },
        wrapper: Signature {
            parameters: [formal(30), formal(32)],
            from: wrapper_from,
            result: 1,
        },
        exits: vec![
            Forward {
                arguments: [1, wrapper_from],
                span: span(40, 46),
            },
            Forward {
                arguments: [0, wrapper_from],
                span: span(48, 54),
            },
        ],
    }
}

fn use_at(operand: (usize, usize), statement: (usize, usize)) -> Event {
    Event::Use {
        operand: span(operand.0, operand.1),
        statement: span(statement.0, statement.1),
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
fn proof_accessors_and_check_parameter_match_across_multi_exit_swapped_wrapper() {
    let mut unit = callee_with_len(
        UnitLengths {
            leaf: 400,
            wrapper: 180,
        },
        0,
    );
    unit.fields[0].span = span(320, 326);
    let proof = return_origin::prove_units(&unit).unwrap();

    assert_eq!(proof.source_parameter(), 0);
    assert_eq!(proof.signature().from, 0);
    assert_eq!(proof.signature().result, 1);
    assert_eq!(proof.field(), 0);
    assert!(std::ptr::eq(proof.field_declaration(), &unit.fields[0]));

    // 直接核对 check_parameter：同槽通过，异槽报 L0162 并带声明形参区间。
    let declared = proof.signature().parameters[proof.source_parameter()].span;
    assert_eq!(
        return_origin::check_parameter((0, declared), (0, span(40, 46))),
        Ok(())
    );
    assert_eq!(
        return_origin::check_parameter((0, declared), (1, span(48, 54))),
        Err(Failure::Reject {
            code: "L0162",
            local: 1,
            span: span(48, 54),
            conflict: Some(declared),
        })
    );
}

#[test]
fn same_statement_multi_use_and_post_end_double_consume_across_caller_entries() {
    let single = callee_with_len(300, 1);
    let single_proof = return_origin::check(&single).unwrap();

    let unit = callee_with_len(
        UnitLengths {
            leaf: 500,
            wrapper: 210,
        },
        1,
    );
    let unit_proof = return_origin::prove_units(&unit).unwrap();

    // 同一语句 (130..150) 出现两次只读 Use，End 落在该语句末尾 150；之后连续两次消费来源 local 1，
    // 第一次成功，第二次报 L0131 且 origin 指向首次成功消费 165..166（而非借用来源 104..105）。
    let mut cfg = caller_input(vec![
        use_at((134, 138), (130, 150)),
        use_at((140, 144), (130, 150)),
        Event::End { at: 150 },
        consume(1, 0, 160),
        consume(1, 1, 175),
    ]);
    cfg.arguments[0].span = span(110, 111);
    cfg.arguments[1].span = span(104, 105);

    let expected_l0131 = Ok(Outcome::Rejected {
        code: "L0131",
        local: 1,
        primary: span(180, 181),
        origin: span(165, 166),
        parameter: span(70, 82),
    });

    assert_eq!(
        caller::check_with_order(&single_proof, &cfg, ArgumentOrder::Reversed),
        expected_l0131
    );
    assert_eq!(
        caller::check_in_wrapper(&unit_proof, &cfg, ArgumentOrder::Reversed),
        expected_l0131
    );
    assert_eq!(
        caller::check_in_caller_file(&unit_proof, &cfg, ArgumentOrder::Reversed, 190),
        expected_l0131
    );

    // 作用域退出模式（scope = 90..155）：同句两次 Use 在 scope 内，End 落在 155，作用域外双消费同样报 L0131。
    let scope = span(90, 155);
    cfg.events[2] = Event::End { at: 155 };
    assert_eq!(
        caller::check_at_scope_exit(&single_proof, &cfg, ArgumentOrder::Reversed, scope),
        expected_l0131
    );
    assert_eq!(
        caller::check_in_wrapper_at_scope_exit(&unit_proof, &cfg, ArgumentOrder::Reversed, scope),
        expected_l0131
    );
}

#[test]
fn aliased_reversed_arguments_conflict_on_selected_source_span_across_scope_and_wrapper() {
    let unit = callee_with_len(
        UnitLengths {
            leaf: 400,
            wrapper: 180,
        },
        1,
    );
    let proof = return_origin::prove_units(&unit).unwrap();

    // 两个实参均绑定到同一 owner local 0，且源码顺序为 Reversed（arg[1]@104..105 在 arg[0]@110..111 之前）。
    // 来源形参为 1，因此消费 local 0 报 L0135 且 origin 指向 arg[1] 的 104..105。
    let mut cfg = caller_input(vec![
        consume(0, 0, 120),
        use_at((134, 138), (130, 145)),
        Event::End { at: 145 },
    ]);
    cfg.arguments[1].local = 0;
    cfg.arguments[0].span = span(110, 111);
    cfg.arguments[1].span = span(104, 105);

    let expected_l0135 = Ok(Outcome::Rejected {
        code: "L0135",
        local: 0,
        primary: span(125, 126),
        origin: span(104, 105),
        parameter: span(60, 70),
    });

    assert_eq!(
        caller::check_in_wrapper(&proof, &cfg, ArgumentOrder::Reversed),
        expected_l0135
    );
    assert_eq!(
        caller::check_in_caller_file(&proof, &cfg, ArgumentOrder::Reversed, 145),
        expected_l0135
    );

    let scope = span(90, 155);
    cfg.events[2] = Event::End { at: 155 };
    assert_eq!(
        caller::check_in_wrapper_at_scope_exit(&proof, &cfg, ArgumentOrder::Reversed, scope),
        expected_l0135
    );
}
