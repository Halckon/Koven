//! P1 / K02 `destructure::check` 词法资源交付、逆绑定序析构与 fail-closed 契约测试。
//!
//! 严格位于 ADR-0048 只读内核契约边界内：核对非可复制解构的词法资源部分交付与剩余字段逆绑定序析构、
//! `prior_handoff`/源根复用/同字段二次移出的精确拒绝，以及可复制解构放行与畸形输入 fail-closed。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::destructure::{self, Input, Outcome, ValueUse};
use lang_frontend_kernel::input::{Span, TypeClass};

fn sp(start: usize, end: usize) -> Span {
    Span { start, end }
}

#[test]
fn k02_destructure_partial_handoff_drops_remaining_lexical_fields_in_reverse_binding_order() {
    let input = Input {
        source_len: 100,
        prior_handoff: None,
        initializer: sp(20, 24),
        copy: false,
        fields: vec![
            (sp(0, 4), TypeClass::LexicalResource),
            (sp(5, 9), TypeClass::Copyable),
            (sp(10, 14), TypeClass::LexicalResource),
        ],
        bindings: vec![2, 0, 1],
        uses: vec![
            ValueUse {
                field: Some(1),
                span: sp(30, 34),
                parameter: sp(15, 19),
            },
            ValueUse {
                field: Some(2),
                span: sp(40, 44),
                parameter: sp(15, 19),
            },
        ],
    };

    assert_eq!(
        destructure::check(&input),
        Ok(Outcome::Accepted {
            handoffs: vec![(2, sp(40, 44))],
            drops: vec![0],
        })
    );

    // 若均未交付，所有词法资源字段按 bindings 逆序（先 0 后 2）析构。
    let mut no_handoff = input;
    no_handoff.uses.pop();
    assert_eq!(
        destructure::check(&no_handoff),
        Ok(Outcome::Accepted {
            handoffs: vec![],
            drops: vec![0, 2],
        })
    );
}

#[test]
fn k02_destructure_rejects_prior_handoff_root_reuse_and_double_field_move() {
    let base = || Input {
        source_len: 100,
        prior_handoff: None,
        initializer: sp(20, 24),
        copy: false,
        fields: vec![
            (sp(0, 4), TypeClass::LexicalResource),
            (sp(5, 9), TypeClass::PureMoveOnly),
        ],
        bindings: vec![0, 1],
        uses: vec![],
    };

    // 1. 解构前整根已交付 -> 在 initializer 处拒绝，parameter 为 None。
    let mut prior = base();
    prior.prior_handoff = Some(sp(15, 19));
    assert_eq!(
        destructure::check(&prior),
        Ok(Outcome::Rejected {
            primary: sp(20, 24),
            origin: sp(15, 19),
            parameter: None,
        })
    );

    // 2. 解构后复用源根（field: None）-> origin 指向 initializer。
    let mut reuse_root = base();
    reuse_root.uses.push(ValueUse {
        field: None,
        span: sp(30, 34),
        parameter: sp(10, 14),
    });
    assert_eq!(
        destructure::check(&reuse_root),
        Ok(Outcome::Rejected {
            primary: sp(30, 34),
            origin: sp(20, 24),
            parameter: Some(sp(10, 14)),
        })
    );

    // 3. 同一 MoveOnly 绑定移出两次 -> origin 指向第一次使用区间。
    let mut double_move = base();
    double_move.uses = vec![
        ValueUse {
            field: Some(1),
            span: sp(30, 34),
            parameter: sp(10, 14),
        },
        ValueUse {
            field: Some(1),
            span: sp(40, 44),
            parameter: sp(10, 14),
        },
    ];
    assert_eq!(
        destructure::check(&double_move),
        Ok(Outcome::Rejected {
            primary: sp(40, 44),
            origin: sp(30, 34),
            parameter: Some(sp(10, 14)),
        })
    );
}

#[test]
fn k02_destructure_copyable_allows_reuse_while_malformed_inputs_fail_closed() {
    let copy_input = Input {
        source_len: 100,
        prior_handoff: Some(sp(15, 19)),
        initializer: sp(20, 24),
        copy: true,
        fields: vec![
            (sp(0, 4), TypeClass::Copyable),
            (sp(5, 9), TypeClass::Copyable),
        ],
        bindings: vec![0, 1],
        uses: vec![
            ValueUse {
                field: None,
                span: sp(30, 34),
                parameter: sp(10, 14),
            },
            ValueUse {
                field: Some(0),
                span: sp(40, 44),
                parameter: sp(10, 14),
            },
            ValueUse {
                field: Some(0),
                span: sp(50, 54),
                parameter: sp(10, 14),
            },
        ],
    };
    assert_eq!(
        destructure::check(&copy_input),
        Ok(Outcome::Accepted {
            handoffs: vec![],
            drops: vec![],
        })
    );

    // copy 标志与字段能力不符 -> Failure::Invalid。
    let mut wrong_copy = copy_input;
    wrong_copy.copy = false;
    assert!(matches!(
        destructure::check(&wrong_copy),
        Err(Failure::Invalid(_))
    ));

    // 重复绑定下标 -> Failure::Invalid。
    wrong_copy.copy = true;
    wrong_copy.bindings = vec![0, 0];
    assert!(matches!(
        destructure::check(&wrong_copy),
        Err(Failure::Invalid(_))
    ));

    // 未解析字段类型 -> Failure::Unsupported。
    wrong_copy.bindings = vec![0, 1];
    wrong_copy.fields[1].1 = TypeClass::Unknown;
    assert!(matches!(
        destructure::check(&wrong_copy),
        Err(Failure::Unsupported(_))
    ));
}
