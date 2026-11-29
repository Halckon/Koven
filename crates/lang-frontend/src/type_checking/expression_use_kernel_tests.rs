use super::expression_use_kernel::{
    ControlTailAction, ControlTailKind, ExpressionNodeShape, InoutStorageStep,
    StatementContainerKind, StatementPropagationKind, control_tail_action, inout_storage_step,
    is_statement_position_element, statement_propagation_kind, tail_is_value_context,
};

#[test]
fn statement_position_element_handles_boundaries_and_max_usize() {
    assert!(!tail_is_value_context(StatementContainerKind::Block));
    assert!(tail_is_value_context(StatementContainerKind::LambdaBody));
    assert!(tail_is_value_context(StatementContainerKind::ControlBody));

    for kind in [
        StatementContainerKind::Block,
        StatementContainerKind::LambdaBody,
        StatementContainerKind::ControlBody,
    ] {
        assert!(!is_statement_position_element(kind, 0, 0));
        assert!(!is_statement_position_element(kind, usize::MAX, usize::MAX));
        assert!(is_statement_position_element(kind, 0, 2));
        assert_eq!(
            is_statement_position_element(kind, 1, 2),
            !tail_is_value_context(kind)
        );
        assert_eq!(
            is_statement_position_element(kind, usize::MAX - 1, usize::MAX),
            !tail_is_value_context(kind)
        );
    }
}

#[test]
fn expression_shape_and_control_tail_tables_match_expected_contracts() {
    assert_eq!(
        inout_storage_step(ExpressionNodeShape::Group),
        InoutStorageStep::UnwrapGroup
    );
    assert_eq!(
        inout_storage_step(ExpressionNodeShape::Name),
        InoutStorageStep::MarkInoutStorage
    );
    assert_eq!(
        inout_storage_step(ExpressionNodeShape::If),
        InoutStorageStep::Stop
    );
    assert_eq!(
        statement_propagation_kind(ExpressionNodeShape::Group),
        StatementPropagationKind::UnwrapGroup
    );
    assert_eq!(
        statement_propagation_kind(ExpressionNodeShape::If),
        StatementPropagationKind::ControlIf
    );
    assert_eq!(
        statement_propagation_kind(ExpressionNodeShape::When),
        StatementPropagationKind::ControlWhen
    );
    assert_eq!(
        statement_propagation_kind(ExpressionNodeShape::Name),
        StatementPropagationKind::Leaf
    );
    assert_eq!(
        control_tail_action(ControlTailKind::Expression, false),
        ControlTailAction::MarkExpression
    );
    assert_eq!(
        control_tail_action(ControlTailKind::ControlBody, true),
        ControlTailAction::InspectLastElement
    );
    assert_eq!(
        control_tail_action(ControlTailKind::ControlBody, false),
        ControlTailAction::Stop
    );
    assert_eq!(
        control_tail_action(ControlTailKind::Other, true),
        ControlTailAction::Stop
    );
}
