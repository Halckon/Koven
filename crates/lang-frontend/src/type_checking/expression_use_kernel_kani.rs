//! Kani 有界模型检验 harness：验证 `expression_use_kernel` 与独立参考规则完全一致。

use super::expression_use_kernel::{
    ControlTailAction, ControlTailKind, ExpressionNodeShape, InoutStorageStep,
    StatementContainerKind, StatementPropagationKind, control_tail_action, inout_storage_step,
    is_statement_position_element, statement_propagation_kind, tail_is_value_context,
};

fn any_container_kind() -> StatementContainerKind {
    match kani::any::<u8>() {
        0 => StatementContainerKind::Block,
        1 => StatementContainerKind::LambdaBody,
        _ => StatementContainerKind::ControlBody,
    }
}

fn any_expression_shape() -> ExpressionNodeShape {
    match kani::any::<u8>() {
        0 => ExpressionNodeShape::Group,
        1 => ExpressionNodeShape::Name,
        2 => ExpressionNodeShape::If,
        3 => ExpressionNodeShape::When,
        _ => ExpressionNodeShape::Other,
    }
}

fn any_control_tail_kind() -> ControlTailKind {
    match kani::any::<u8>() {
        0 => ControlTailKind::Expression,
        1 => ControlTailKind::ControlBody,
        _ => ControlTailKind::Other,
    }
}

fn reference_statement_position(kind: StatementContainerKind, index: usize, len: usize) -> bool {
    if index >= len {
        return false;
    }
    match kind {
        StatementContainerKind::Block => true,
        StatementContainerKind::LambdaBody | StatementContainerKind::ControlBody => {
            index < len.saturating_sub(1)
        }
    }
}

#[kani::proof]
fn verify_statement_position_element_full_usize_domain() {
    let kind = any_container_kind();
    let index: usize = kani::any();
    let len: usize = kani::any();

    let expected_tail = !matches!(kind, StatementContainerKind::Block);
    assert_eq!(tail_is_value_context(kind), expected_tail);

    let actual = is_statement_position_element(kind, index, len);
    let expected = reference_statement_position(kind, index, len);
    assert_eq!(actual, expected);

    // 越界或空序列永不为语句位
    if len == 0 || index >= len {
        assert!(!actual);
    }
    // 非空序列中，Block 尾元素为语句位，LambdaBody/ControlBody 尾元素为值语境（非语句位）
    if len > 0 && index == len - 1 {
        assert_eq!(actual, !expected_tail);
    }
}

#[kani::proof]
fn verify_expression_shape_and_control_tail_partition_exhaustive() {
    let shape = any_expression_shape();
    let step = inout_storage_step(shape);
    let prop = statement_propagation_kind(shape);

    assert_eq!(
        step == InoutStorageStep::UnwrapGroup,
        shape == ExpressionNodeShape::Group
    );
    assert_eq!(
        step == InoutStorageStep::MarkInoutStorage,
        shape == ExpressionNodeShape::Name
    );
    assert_eq!(
        prop == StatementPropagationKind::Leaf,
        matches!(
            shape,
            ExpressionNodeShape::Name | ExpressionNodeShape::Other
        )
    );
    assert_eq!(
        prop == StatementPropagationKind::UnwrapGroup,
        shape == ExpressionNodeShape::Group
    );
    assert_eq!(
        prop == StatementPropagationKind::ControlIf,
        shape == ExpressionNodeShape::If
    );
    assert_eq!(
        prop == StatementPropagationKind::ControlWhen,
        shape == ExpressionNodeShape::When
    );

    let tail_kind = any_control_tail_kind();
    let has_last: bool = kani::any();
    let action = control_tail_action(tail_kind, has_last);
    let expected_action = match (tail_kind, has_last) {
        (ControlTailKind::Expression, _) => ControlTailAction::MarkExpression,
        (ControlTailKind::ControlBody, true) => ControlTailAction::InspectLastElement,
        (ControlTailKind::ControlBody, false) | (ControlTailKind::Other, _) => {
            ControlTailAction::Stop
        }
    };
    assert_eq!(action, expected_action);
}

#[kani::proof]
#[kani::unwind(10)]
fn verify_inout_storage_chain_group_peeling_len_6() {
    let len: usize = kani::any();
    kani::assume(len <= 6);
    let mut chain = [ExpressionNodeShape::Other; 6];
    let mut idx = 0;
    while idx < len {
        chain[idx] = any_expression_shape();
        idx += 1;
    }

    // 使用生产 `inout_storage_step` 执行解包循环
    let mut cursor = 0;
    let mut marked: Option<usize> = None;
    while cursor < len {
        match inout_storage_step(chain[cursor]) {
            InoutStorageStep::UnwrapGroup => cursor += 1,
            InoutStorageStep::MarkInoutStorage => {
                marked = Some(cursor);
                break;
            }
            InoutStorageStep::Stop => break,
        }
    }

    // 独立参考：寻找第一个非 Group 位置，当且仅当该位置为 Name 时返回 Some(pos)
    let mut ref_pos = 0;
    while ref_pos < len && chain[ref_pos] == ExpressionNodeShape::Group {
        ref_pos += 1;
    }
    let expected = if ref_pos < len && chain[ref_pos] == ExpressionNodeShape::Name {
        Some(ref_pos)
    } else {
        None
    };
    assert_eq!(marked, expected);
}
