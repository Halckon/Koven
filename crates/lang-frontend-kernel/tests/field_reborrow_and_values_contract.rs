//! `field_reborrow::diagnostics` / `check_with_bindings` 与 `field_values::diagnostics`
//! 公开契约验证（SPEC-1134）。

use lang_frontend_kernel::field_reborrow::{self, Argument, FieldDecl, Root as ReborrowRoot};
use lang_frontend_kernel::field_values::{self, ValueUse};
use lang_frontend_kernel::input::{Field, Mode, Span, TypeClass, ValueParameter};

fn sp(start: usize, end: usize) -> Span {
    Span { start, end }
}

#[test]
fn field_reborrow_diagnostics_reports_all_rejections_and_matches_check() {
    let f0 = FieldDecl {
        field: Field {
            owner: 0,
            ty: 1,
            span: sp(0, 2),
        },
        mutable: true,
    };
    let f1 = FieldDecl {
        field: Field {
            owner: 0,
            ty: 1,
            span: sp(3, 5),
        },
        mutable: false,
    };

    // 3 实参调用：前两个都是同一可变字段 f0 的 Inout（第二个冲突），第三个是对只读字段 f1 的 Inout（不可写）。
    let input = field_reborrow::Input::<3> {
        source_len: 80,
        types: vec![TypeClass::LexicalResource, TypeClass::Copyable],
        root: ReborrowRoot::LocalOwner {
            ty: 0,
            span: sp(6, 9),
        },
        fields: vec![f0, f1],
        parameters: [
            ValueParameter {
                ty: 1,
                mode: Mode::Inout,
                span: sp(10, 14),
            },
            ValueParameter {
                ty: 1,
                mode: Mode::Inout,
                span: sp(15, 19),
            },
            ValueParameter {
                ty: 1,
                mode: Mode::Inout,
                span: sp(20, 24),
            },
        ],
        arguments: [
            Argument {
                field: 0,
                place: sp(30, 36),
                ampersand: Some(sp(29, 30)),
            },
            Argument {
                field: 0,
                place: sp(40, 46),
                ampersand: Some(sp(39, 40)),
            },
            Argument {
                field: 1,
                place: sp(50, 56),
                ampersand: Some(sp(49, 50)),
            },
        ],
    };

    let diags: Vec<_> = field_reborrow::diagnostics(&input, [0, 1, 2])
        .expect("diagnostics should succeed")
        .collect();
    assert_eq!(diags.len(), 2);
    assert_eq!(diags[0].primary, sp(39, 40));
    assert_eq!(diags[0].origin, sp(29, 30));
    assert_eq!(diags[1].primary, sp(49, 50));

    let first = field_reborrow::check(&input).expect("check should succeed");
    assert!(matches!(
        first,
        field_reborrow::Outcome::Rejected {
            primary,
            origin,
            ..
        } if primary == sp(39, 40) && origin == sp(29, 30)
    ));
}

#[test]
fn field_reborrow_check_with_bindings_validates_permutation() {
    let f = FieldDecl {
        field: Field {
            owner: 0,
            ty: 1,
            span: sp(0, 2),
        },
        mutable: true,
    };
    let input = field_reborrow::Input::<2> {
        source_len: 80,
        types: vec![TypeClass::LexicalResource, TypeClass::Copyable],
        root: ReborrowRoot::LocalOwner {
            ty: 0,
            span: sp(6, 9),
        },
        fields: vec![f],
        parameters: [
            ValueParameter {
                ty: 1,
                mode: Mode::Inout,
                span: sp(10, 14),
            },
            ValueParameter {
                ty: 1,
                mode: Mode::Inout,
                span: sp(15, 19),
            },
        ],
        arguments: [
            Argument {
                field: 0,
                place: sp(30, 36),
                ampersand: Some(sp(29, 30)),
            },
            Argument {
                field: 0,
                place: sp(40, 46),
                ampersand: Some(sp(39, 40)),
            },
        ],
    };

    // 非法形参排列（重复下标）-> Invalid。
    assert!(matches!(
        field_reborrow::check_with_bindings(&input, [0, 0]),
        Err(lang_frontend_kernel::Failure::Invalid(_))
    ));
    // 合法排列 [0, 1] 与 [1, 0] 均检测到同字段 Inout 重叠并拒绝。
    assert!(matches!(
        field_reborrow::check_with_bindings(&input, [0, 1]),
        Ok(field_reborrow::Outcome::Rejected { .. })
    ));
    assert!(matches!(
        field_reborrow::check_with_bindings(&input, [1, 0]),
        Ok(field_reborrow::Outcome::Rejected { .. })
    ));
}

#[test]
fn field_values_diagnostics_preserves_order_and_rejects_after_whole_move() {
    let f_move = Field {
        owner: 0,
        ty: 1,
        span: sp(0, 2),
    };
    let input = field_values::Input {
        source_len: 80,
        types: vec![TypeClass::LexicalResource, TypeClass::PureMoveOnly],
        owner: 0,
        fields: vec![f_move],
        parameters: vec![
            ValueParameter {
                ty: 0,
                mode: Mode::Own,
                span: sp(10, 14),
            },
            ValueParameter {
                ty: 1,
                mode: Mode::Own,
                span: sp(15, 19),
            },
        ],
        uses: vec![
            ValueUse {
                field: None,
                parameter: 0,
                span: sp(20, 24),
            },
            ValueUse {
                field: Some(0),
                parameter: 1,
                span: sp(30, 34),
            },
            ValueUse {
                field: None,
                parameter: 0,
                span: sp(40, 44),
            },
        ],
    };

    let diags: Vec<_> = field_values::diagnostics(&input)
        .expect("diagnostics should succeed")
        .collect();
    assert_eq!(diags.len(), 2);
    assert_eq!(diags[0].primary, sp(30, 34));
    assert_eq!(diags[1].primary, sp(40, 44));
    assert!(matches!(
        field_values::check(&input),
        Ok(field_values::Outcome::Rejected { primary, .. }) if primary == sp(30, 34)
    ));
}
