//! P1 / C03 `field_values::diagnostics` 与 `field_reborrow::diagnostics` 多错误流契约测试。
//!
//! 严格位于 ADR-0048 只读内核契约边界内：核对非法部分移出不消费整根、重复整值交付保留首次
//! `origin`、以及失败的不可写 `Inout` 字段借用不建立借用记录等诊断流不变量。

use lang_frontend_kernel::field_reborrow::{
    self, Argument as ReborrowArg, FieldDecl, Input as ReborrowInput, Outcome as ReborrowOutcome,
    Rejection as ReborrowRejection, Root as ReborrowRoot,
};
use lang_frontend_kernel::field_values::{
    self, Field, Input as FieldValuesInput, Outcome as FieldValuesOutcome,
    Rejection as FieldValuesRejection, ValueParameter, ValueUse,
};
use lang_frontend_kernel::input::{Mode, Span, TypeClass};

fn sp(start: usize, end: usize) -> Span {
    Span { start, end }
}

#[test]
fn c03_field_values_diagnostics_preserves_root_after_partial_move_and_pins_first_transfer_origin() {
    let field_move_only = Field {
        owner: 0,
        ty: 1,
        span: sp(2, 6),
    };
    let field_copy = Field {
        owner: 0,
        ty: 2,
        span: sp(8, 12),
    };
    let input = FieldValuesInput {
        source_len: 120,
        types: vec![
            TypeClass::LexicalResource,
            TypeClass::PureMoveOnly,
            TypeClass::Copyable,
        ],
        owner: 0,
        fields: vec![field_move_only, field_copy],
        parameters: vec![
            ValueParameter {
                ty: 1,
                mode: Mode::Own,
                span: sp(14, 20),
            },
            ValueParameter {
                ty: 2,
                mode: Mode::Own,
                span: sp(22, 28),
            },
            ValueParameter {
                ty: 0,
                mode: Mode::Own,
                span: sp(30, 36),
            },
        ],
        uses: vec![
            // 1. 非法部分移出 MoveOnly 字段 -> L0132，但不消费整根。
            ValueUse {
                field: Some(0),
                parameter: 0,
                span: sp(40, 46),
            },
            // 2. 读取 Copyable 字段 -> 合法。
            ValueUse {
                field: Some(1),
                parameter: 1,
                span: sp(48, 54),
            },
            // 3. 首次整值交付 -> 成功消费整根。
            ValueUse {
                field: None,
                parameter: 2,
                span: sp(56, 62),
            },
            // 4. 再次读取 Copyable 字段 -> 整根已移出，报 L0131，origin 指向第 3 步。
            ValueUse {
                field: Some(1),
                parameter: 1,
                span: sp(64, 70),
            },
            // 5. 再次整值交付 -> 仍报 L0131，origin 保持指向第 3 步。
            ValueUse {
                field: None,
                parameter: 2,
                span: sp(72, 78),
            },
        ],
    };

    let diags: Vec<FieldValuesRejection> = field_values::diagnostics(&input).unwrap().collect();
    assert_eq!(
        diags,
        vec![
            FieldValuesRejection {
                code: "L0132",
                primary: sp(40, 46),
                origin: sp(2, 6),
                parameter: sp(14, 20),
            },
            FieldValuesRejection {
                code: "L0131",
                primary: sp(64, 70),
                origin: sp(56, 62),
                parameter: sp(22, 28),
            },
            FieldValuesRejection {
                code: "L0131",
                primary: sp(72, 78),
                origin: sp(56, 62),
                parameter: sp(30, 36),
            },
        ]
    );

    // check() 应只返回流中的第一个拒绝。
    assert_eq!(
        field_values::check(&input),
        Ok(FieldValuesOutcome::Rejected {
            code: "L0132",
            primary: sp(40, 46),
            origin: sp(2, 6),
            parameter: sp(14, 20),
        })
    );
}

#[test]
fn c03_field_values_copyable_reads_retain_until_whole_transfer() {
    let field_copy = Field {
        owner: 0,
        ty: 1,
        span: sp(2, 6),
    };
    let copy_only = FieldValuesInput {
        source_len: 80,
        types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
        owner: 0,
        fields: vec![field_copy],
        parameters: vec![
            ValueParameter {
                ty: 1,
                mode: Mode::Own,
                span: sp(10, 16),
            },
            ValueParameter {
                ty: 0,
                mode: Mode::Own,
                span: sp(18, 24),
            },
        ],
        uses: vec![
            ValueUse {
                field: Some(0),
                parameter: 0,
                span: sp(30, 36),
            },
            ValueUse {
                field: Some(0),
                parameter: 0,
                span: sp(38, 44),
            },
        ],
    };
    assert_eq!(
        field_values::check(&copy_only),
        Ok(FieldValuesOutcome::Retained)
    );
    assert_eq!(field_values::diagnostics(&copy_only).unwrap().count(), 0);

    let with_transfer = FieldValuesInput {
        uses: vec![
            ValueUse {
                field: Some(0),
                parameter: 0,
                span: sp(30, 36),
            },
            ValueUse {
                field: None,
                parameter: 1,
                span: sp(38, 44),
            },
        ],
        ..copy_only
    };
    assert_eq!(
        field_values::check(&with_transfer),
        Ok(FieldValuesOutcome::Transferred)
    );
}

#[test]
fn c03_field_reborrow_diagnostics_failed_inout_does_not_block_subsequent_shared_with_permutation() {
    // 3 实参 + 非恒等形参置换 [2, 0, 1]：
    // field 0 不可写 (val)，field 1 可写 (var)。
    // arg0 -> param 2 (Inout, field 0) => 失败 L0134 (origin = root_span)，不建立借用；
    // arg1 -> param 0 (Shared, field 0) => 成功建立 Shared 借用；
    // arg2 -> param 1 (Inout, field 1) => 成功，与 field 0 不冲突。
    let root_span = sp(10, 13); // width = 3
    let input = ReborrowInput {
        source_len: 140,
        types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
        root: ReborrowRoot::LocalOwner {
            ty: 0,
            span: root_span,
        },
        fields: vec![
            FieldDecl {
                field: Field {
                    owner: 0,
                    ty: 1,
                    span: sp(1, 3), // width = 2
                },
                mutable: false,
            },
            FieldDecl {
                field: Field {
                    owner: 0,
                    ty: 1,
                    span: sp(4, 6), // width = 2
                },
                mutable: true,
            },
        ],
        parameters: [
            ValueParameter {
                ty: 1,
                mode: Mode::Shared,
                span: sp(20, 26),
            },
            ValueParameter {
                ty: 1,
                mode: Mode::Inout,
                span: sp(28, 34),
            },
            ValueParameter {
                ty: 1,
                mode: Mode::Inout,
                span: sp(36, 42),
            },
        ],
        arguments: [
            ReborrowArg {
                field: 0,
                place: sp(51, 58), // width 7, 7 - 3 = 4 > 2
                ampersand: Some(sp(50, 51)),
            },
            ReborrowArg {
                field: 0,
                place: sp(62, 69),
                ampersand: None,
            },
            ReborrowArg {
                field: 1,
                place: sp(74, 81),
                ampersand: Some(sp(73, 74)),
            },
        ],
    };

    let diags: Vec<ReborrowRejection> = field_reborrow::diagnostics(&input, [2, 0, 1])
        .unwrap()
        .collect();
    assert_eq!(
        diags,
        vec![ReborrowRejection {
            code: "L0134",
            primary: sp(50, 51),
            origin: root_span,
            parameter: sp(36, 42),
        }]
    );
    assert_eq!(
        field_reborrow::check_with_bindings(&input, [2, 0, 1]),
        Ok(ReborrowOutcome::Rejected {
            code: "L0134",
            primary: sp(50, 51),
            origin: root_span,
            parameter: sp(36, 42),
        })
    );
}
