//! SPEC-1200：`destructure::check` 的字段重排析构顺序、`prior_handoff` 行为与诊断溯源契约测试。
//! 覆盖三字段 `LexicalResource` 按模式逆序析构、`prior_handoff` 后再次读取根/字段报 `Rejected`、
//! `Copy` 根忽略 `prior_handoff` 对后续读取的影响，以及按绑定顺序交付后剩余字段的析构集合。
use lang_frontend_kernel::destructure::{Input, Outcome, ValueUse, check};
use lang_frontend_kernel::input::{Span, TypeClass};

fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn value_use(field: Option<usize>, start: usize, end: usize, param: usize) -> ValueUse {
    ValueUse {
        field,
        span: span(start, end),
        parameter: span(param, param + 2),
    }
}

#[test]
fn three_lexical_fields_drop_in_reverse_binding_order_and_skip_handed_off_field() {
    let input = Input {
        source_len: 100,
        prior_handoff: None,
        initializer: span(10, 15),
        copy: false,
        fields: vec![
            (span(1, 3), TypeClass::LexicalResource),
            (span(4, 6), TypeClass::LexicalResource),
            (span(7, 9), TypeClass::LexicalResource),
        ],
        // 按 2, 0, 1 顺序绑定；逆序析构应为 [1, 0, 2]。
        bindings: vec![2, 0, 1],
        uses: vec![value_use(Some(0), 20, 22, 30)],
    };
    assert_eq!(
        check(&input),
        Ok(Outcome::Accepted {
            handoffs: vec![(0, span(20, 22))],
            drops: vec![1, 2],
        })
    );
}

#[test]
fn prior_handoff_rejects_subsequent_source_read_on_move_only_but_not_copy() {
    let move_only = Input {
        source_len: 100,
        prior_handoff: Some(span(5, 8)),
        initializer: span(10, 15),
        copy: false,
        fields: vec![
            (span(1, 2), TypeClass::LexicalResource),
            (span(3, 4), TypeClass::Copyable),
        ],
        bindings: vec![0, 1],
        uses: vec![value_use(None, 20, 23, 30)],
    };
    assert_eq!(
        check(&move_only),
        Ok(Outcome::Rejected {
            primary: span(10, 15),
            origin: span(5, 8),
            parameter: None,
        })
    );

    let copyable = Input {
        source_len: 100,
        prior_handoff: Some(span(5, 8)),
        initializer: span(10, 15),
        copy: true,
        fields: vec![
            (span(1, 2), TypeClass::Copyable),
            (span(3, 4), TypeClass::Copyable),
        ],
        bindings: vec![0, 1],
        uses: vec![value_use(None, 20, 23, 30)],
    };
    assert_eq!(
        check(&copyable),
        Ok(Outcome::Accepted {
            handoffs: Vec::new(),
            drops: Vec::new(),
        })
    );
}

#[test]
fn second_use_of_moved_lexical_binding_reports_origin_and_parameter() {
    let input = Input {
        source_len: 100,
        prior_handoff: None,
        initializer: span(10, 15),
        copy: false,
        fields: vec![
            (span(1, 2), TypeClass::LexicalResource),
            (span(3, 4), TypeClass::PureMoveOnly),
        ],
        bindings: vec![0, 1],
        uses: vec![
            value_use(Some(1), 20, 22, 30),
            value_use(Some(1), 25, 27, 40),
        ],
    };
    assert_eq!(
        check(&input),
        Ok(Outcome::Rejected {
            primary: span(25, 27),
            origin: span(20, 22),
            parameter: Some(span(40, 42)),
        })
    );
}
