//! P1 / F02 `destructure`、`receiver` 与 `field_reborrow` 失败关闭负向契约测试。
//!
//! 严格位于 ADR-0048 只读内核契约边界内：核对解构模式/复制标记失配、接收者越界与元素误传、
//! 以及字段重借非置换下标、`&` 标记失配和 `ParentLoan(Own)` 的失败关闭路径。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::destructure::{
    self, Input as DestructureInput, ValueUse as DestructureUse,
};
use lang_frontend_kernel::field_reborrow::{
    self, Argument as ReborrowArg, FieldDecl, Input as ReborrowInput, Root as ReborrowRoot,
};
use lang_frontend_kernel::input::{
    Argument, ElementIndex, Field, Mode, Span, TypeClass, ValueParameter,
};
use lang_frontend_kernel::receiver::{self, Effect, Input as ReceiverInput, SharedEnd};

fn sp(start: usize, end: usize) -> Span {
    Span { start, end }
}

#[test]
fn f02_destructure_malformed_copy_flag_bindings_and_spans_fail_closed() {
    // 1. copy=true 但包含 MoveOnly 字段 -> Invalid。
    let copy_mismatch = DestructureInput {
        source_len: 80,
        prior_handoff: None,
        initializer: sp(20, 26),
        copy: true,
        fields: vec![
            (sp(2, 6), TypeClass::Copyable),
            (sp(8, 12), TypeClass::PureMoveOnly),
        ],
        bindings: vec![0, 1],
        uses: vec![],
    };
    assert!(matches!(
        destructure::check(&copy_mismatch),
        Err(Failure::Invalid(_))
    ));

    // 2. bindings 重复或越界 -> Invalid。
    let dup_bindings = DestructureInput {
        copy: false,
        bindings: vec![0, 0],
        ..copy_mismatch
    };
    assert!(matches!(
        destructure::check(&dup_bindings),
        Err(Failure::Invalid(_))
    ));

    // 3. prior_handoff 跨越 initializer 起点 -> Invalid。
    let overlapping_prior = DestructureInput {
        source_len: 80,
        prior_handoff: Some(sp(18, 22)),
        initializer: sp(20, 26),
        copy: false,
        fields: vec![(sp(2, 6), TypeClass::LexicalResource)],
        bindings: vec![0],
        uses: vec![],
    };
    assert!(matches!(
        destructure::check(&overlapping_prior),
        Err(Failure::Invalid(_))
    ));

    // 4. uses 顺序倒置 -> Invalid。
    let out_of_order_uses = DestructureInput {
        source_len: 80,
        prior_handoff: None,
        initializer: sp(20, 26),
        copy: false,
        fields: vec![(sp(2, 6), TypeClass::LexicalResource)],
        bindings: vec![0],
        uses: vec![
            DestructureUse {
                field: Some(0),
                span: sp(40, 44),
                parameter: sp(10, 14),
            },
            DestructureUse {
                field: Some(0),
                span: sp(32, 36),
                parameter: sp(10, 14),
            },
        ],
    };
    assert!(matches!(
        destructure::check(&out_of_order_uses),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn f02_receiver_invalid_precedes_unsupported_and_rejects_element_or_bad_return_order() {
    let base_arg = |local, start, end| Argument {
        local,
        span: sp(start, end),
        field: None,
        element: None,
        receiver: false,
        name: None,
    };

    // 不可变接收者 -> Unsupported。
    let immutable_recv = ReceiverInput {
        source_len: 40,
        root_mutability: &[false, true],
        receiver: base_arg(0, 2, 5),
        operand: base_arg(1, 8, 11),
        effect: Effect::Shared(SharedEnd::InnerReturn(sp(12, 14))),
        activation: sp(16, 18),
    };
    assert!(matches!(
        receiver::check(&immutable_recv),
        Err(Failure::Unsupported(_))
    ));

    // 即使接收者不可变，operand 越界或携带 element 也必须先报 Invalid。
    let bad_operand_local = ReceiverInput {
        operand: base_arg(9, 8, 11),
        ..immutable_recv
    };
    assert!(matches!(
        receiver::check(&bad_operand_local),
        Err(Failure::Invalid(_))
    ));

    let element_operand = ReceiverInput {
        operand: Argument {
            element: Some(ElementIndex::Known(0)),
            ..base_arg(1, 8, 11)
        },
        ..immutable_recv
    };
    assert!(matches!(
        receiver::check(&element_operand),
        Err(Failure::Invalid(_))
    ));

    // check_then_return：返回区间早于 activation 结束 -> Invalid（优先于不可变 Unsupported）。
    let bad_return = base_arg(1, 17, 20);
    assert!(matches!(
        receiver::check_then_return(&immutable_recv, bad_return),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn f02_field_reborrow_permutation_ampersand_and_own_parent_fail_closed() {
    let root_span = sp(10, 13);
    let make_input = |root: ReborrowRoot, root_ty_class: TypeClass, amp: Option<Span>| {
        ReborrowInput {
            source_len: 100,
            types: vec![root_ty_class, TypeClass::Copyable],
            root,
            fields: vec![FieldDecl {
                field: Field {
                    owner: 0,
                    ty: 1,
                    span: sp(1, 3),
                },
                mutable: true,
            }],
            parameters: [
                ValueParameter {
                    ty: 1,
                    mode: Mode::Inout,
                    span: sp(20, 26),
                },
                ValueParameter {
                    ty: 1,
                    mode: Mode::Shared,
                    span: sp(28, 34),
                },
            ],
            arguments: [
                ReborrowArg {
                    field: 0,
                    place: sp(41, 48),
                    ampersand: amp,
                },
                ReborrowArg {
                    field: 0,
                    place: sp(52, 59),
                    ampersand: None,
                },
            ],
        }
    };

    let local_root = ReborrowRoot::LocalOwner {
        ty: 0,
        span: root_span,
    };

    // 1. 非置换 parameter_indices ([0, 0] / [0, 2]) -> Invalid。
    let valid_shape = make_input(local_root, TypeClass::PureMoveOnly, Some(sp(40, 41)));
    assert!(matches!(
        field_reborrow::check_with_bindings(&valid_shape, [0, 0]),
        Err(Failure::Invalid(_))
    ));
    assert!(matches!(
        field_reborrow::check_with_bindings(&valid_shape, [0, 2]),
        Err(Failure::Invalid(_))
    ));

    // 2. Mode::Inout 缺少 & 标记 -> Invalid。
    let missing_amp = make_input(local_root, TypeClass::PureMoveOnly, None);
    assert!(matches!(
        field_reborrow::check(&missing_amp),
        Err(Failure::Invalid(_))
    ));

    // 3. ParentLoan(Mode::Own) 或 Copyable 根 -> Unsupported。
    let own_parent = make_input(
        ReborrowRoot::ParentLoan(ValueParameter {
            ty: 0,
            mode: Mode::Own,
            span: root_span,
        }),
        TypeClass::PureMoveOnly,
        Some(sp(40, 41)),
    );
    assert!(matches!(
        field_reborrow::check(&own_parent),
        Err(Failure::Unsupported(_))
    ));

    let copyable_root = make_input(local_root, TypeClass::Copyable, Some(sp(40, 41)));
    assert!(matches!(
        field_reborrow::check(&copyable_root),
        Err(Failure::Unsupported(_))
    ));
}
