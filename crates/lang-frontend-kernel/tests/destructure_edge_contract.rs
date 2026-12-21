//! `destructure::check` 边界、Copyable 与错误优先级契约验证（SPEC-1137）。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::destructure::{Input, Outcome, ValueUse, check};
use lang_frontend_kernel::input::{Span, TypeClass};

fn sp(start: usize, end: usize) -> Span {
    Span { start, end }
}

#[test]
fn destructure_rejects_mismatched_copy_flag_and_out_of_order_uses() {
    let bad_copy_flag = Input {
        source_len: 60,
        prior_handoff: None,
        initializer: sp(0, 8),
        copy: true, // 字段含 LexicalResource，不应标为 copy=true
        fields: vec![(sp(0, 3), TypeClass::LexicalResource)],
        bindings: vec![0],
        uses: vec![],
    };
    assert!(matches!(check(&bad_copy_flag), Err(Failure::Invalid(_))));

    let out_of_order_use = Input {
        source_len: 60,
        prior_handoff: None,
        initializer: sp(10, 18),
        copy: false,
        fields: vec![(sp(0, 3), TypeClass::LexicalResource)],
        bindings: vec![0],
        uses: vec![ValueUse {
            field: Some(0),
            span: sp(2, 5), // 早于 initializer
            parameter: sp(20, 24),
        }],
    };
    assert!(matches!(check(&out_of_order_use), Err(Failure::Invalid(_))));
}

#[test]
fn destructure_prior_handoff_rejects_non_copy_and_allows_copy_root() {
    let non_copy = Input {
        source_len: 60,
        prior_handoff: Some(sp(0, 4)),
        initializer: sp(6, 14),
        copy: false,
        fields: vec![(sp(0, 2), TypeClass::LexicalResource)],
        bindings: vec![0],
        uses: vec![ValueUse {
            field: Some(0),
            span: sp(20, 24),
            parameter: sp(25, 29),
        }],
    };
    assert!(matches!(
        check(&non_copy),
        Ok(Outcome::Rejected {
            primary,
            origin,
            ..
        }) if primary == sp(6, 14) && origin == sp(0, 4)
    ));

    let copy_root = Input {
        source_len: 60,
        prior_handoff: Some(sp(0, 4)),
        initializer: sp(6, 14),
        copy: true,
        fields: vec![(sp(0, 2), TypeClass::Copyable)],
        bindings: vec![0],
        uses: vec![ValueUse {
            field: Some(0),
            span: sp(20, 24),
            parameter: sp(25, 29),
        }],
    };
    assert_eq!(
        check(&copy_root),
        Ok(Outcome::Accepted {
            handoffs: vec![],
            drops: vec![],
        })
    );
}

#[test]
fn destructure_tracks_handoffs_and_reverse_drops_for_mixed_bindings() {
    let input = Input {
        source_len: 80,
        prior_handoff: None,
        initializer: sp(0, 10),
        copy: false,
        fields: vec![
            (sp(0, 2), TypeClass::LexicalResource),
            (sp(3, 5), TypeClass::Copyable),
            (sp(6, 8), TypeClass::LexicalResource),
            (sp(9, 11), TypeClass::LexicalResource),
        ],
        // 绑定顺序不同于声明顺序；未移交资源按绑定顺序为 [2, 0]，逆序析构必须为 [0, 2]。
        bindings: vec![2, 1, 0, 3],
        uses: vec![
            ValueUse {
                field: Some(3),
                span: sp(20, 24),
                parameter: sp(25, 29),
            },
            ValueUse {
                field: Some(1),
                span: sp(30, 34),
                parameter: sp(35, 39),
            },
        ],
    };
    assert_eq!(
        check(&input),
        Ok(Outcome::Accepted {
            handoffs: vec![(3, sp(20, 24))],
            drops: vec![0, 2],
        })
    );
}
