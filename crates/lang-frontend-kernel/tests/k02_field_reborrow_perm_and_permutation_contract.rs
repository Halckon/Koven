//! P1 / K02 `field_reborrow::check`、`check_with_bindings` 与 `diagnostics` 权限与冲突契约测试。
//!
//! 严格位于 ADR-0048 只读内核契约边界内：核对不重叠字段 `Inout` 重借与命名实参置换放行、
//! `ParentLoan(Shared)` 或只读字段报 `L0134` 且不建立借用、同字段借用冲突报 `L0135`，以及 fail-closed。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::field_reborrow::{self, Argument, FieldDecl, Input, Outcome, Root};
use lang_frontend_kernel::input::{Field, Mode, Span, TypeClass, ValueParameter};

fn sp(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn base_input(root: Root, field0_mut: bool, modes: [Mode; 2]) -> Input<2> {
    let arg_amp = |mode: Mode, pos: usize| (mode == Mode::Inout).then_some(sp(pos, pos + 1));
    Input {
        source_len: 120,
        types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
        root,
        fields: vec![
            FieldDecl {
                field: Field {
                    owner: 0,
                    ty: 1,
                    span: sp(2, 4),
                },
                mutable: field0_mut,
            },
            FieldDecl {
                field: Field {
                    owner: 0,
                    ty: 1,
                    span: sp(5, 7),
                },
                mutable: true,
            },
        ],
        parameters: [
            ValueParameter {
                ty: 1,
                mode: modes[0],
                span: sp(10, 14),
            },
            ValueParameter {
                ty: 1,
                mode: modes[1],
                span: sp(16, 20),
            },
        ],
        arguments: [
            Argument {
                field: 0,
                place: sp(40, 48),
                ampersand: arg_amp(modes[0], 39),
            },
            Argument {
                field: 1,
                place: sp(55, 63),
                ampersand: arg_amp(modes[1], 54),
            },
        ],
    }
}

#[test]
fn k02_field_reborrow_disjoint_inout_and_named_permutation_accepted() {
    let root = Root::LocalOwner {
        ty: 0,
        span: sp(22, 26),
    };
    let input = base_input(root, true, [Mode::Inout, Mode::Inout]);
    assert_eq!(field_reborrow::check(&input), Ok(Outcome::Accepted));
    assert_eq!(
        field_reborrow::check_with_bindings(&input, [1, 0]),
        Ok(Outcome::Accepted)
    );

    // 同一字段双 Shared 借用共存。
    let mut shared = base_input(root, false, [Mode::Shared, Mode::Shared]);
    shared.arguments[1].field = 0;
    assert_eq!(field_reborrow::check(&shared), Ok(Outcome::Accepted));
}

#[test]
fn k02_field_reborrow_l0134_unwritable_and_l0135_conflict_diagnostics() {
    // 1. 只读字段 Inout 借用 -> L0134（origin 指向根绑定名称）。
    let local_root = Root::LocalOwner {
        ty: 0,
        span: sp(22, 26),
    };
    let readonly = base_input(local_root, false, [Mode::Inout, Mode::Shared]);
    assert_eq!(
        field_reborrow::check(&readonly),
        Ok(Outcome::Rejected {
            code: "L0134",
            primary: sp(39, 40),
            origin: sp(22, 26),
            parameter: sp(10, 14),
        })
    );

    // 2. ParentLoan(Shared) 对可变字段发起 Inout -> 同样报 L0134。
    let shared_parent = Root::ParentLoan(ValueParameter {
        ty: 0,
        mode: Mode::Shared,
        span: sp(22, 26),
    });
    let parent_err = base_input(shared_parent, true, [Mode::Inout, Mode::Shared]);
    assert_eq!(
        field_reborrow::check(&parent_err),
        Ok(Outcome::Rejected {
            code: "L0134",
            primary: sp(39, 40),
            origin: sp(22, 26),
            parameter: sp(10, 14),
        })
    );

    // 3. 同一可变字段先 Shared 再 Inout -> L0135（origin 指向先前的 Shared 访问）。
    let mut conflict = base_input(local_root, true, [Mode::Shared, Mode::Inout]);
    conflict.arguments[1].field = 0;
    assert_eq!(
        field_reborrow::check(&conflict),
        Ok(Outcome::Rejected {
            code: "L0135",
            primary: sp(54, 55),
            origin: sp(40, 48),
            parameter: sp(16, 20),
        })
    );
}

#[test]
fn k02_field_reborrow_marker_mismatch_and_invalid_permutation_fail_closed() {
    let root = Root::LocalOwner {
        ty: 0,
        span: sp(22, 26),
    };
    let mut input = base_input(root, true, [Mode::Inout, Mode::Shared]);

    // 重复形参置换下标 -> Failure::Invalid。
    assert!(matches!(
        field_reborrow::check_with_bindings(&input, [0, 0]),
        Err(Failure::Invalid(_))
    ));

    // Inout 实参缺少显式 & -> Failure::Invalid。
    input.arguments[0].ampersand = None;
    assert!(matches!(
        field_reborrow::check(&input),
        Err(Failure::Invalid(_))
    ));

    // ParentLoan(Own) -> Failure::Unsupported。
    let mut own_parent = base_input(
        Root::ParentLoan(ValueParameter {
            ty: 0,
            mode: Mode::Own,
            span: sp(22, 26),
        }),
        true,
        [Mode::Shared, Mode::Shared],
    );
    own_parent.arguments[0].ampersand = None;
    assert!(matches!(
        field_reborrow::check(&own_parent),
        Err(Failure::Unsupported(_))
    ));
}
