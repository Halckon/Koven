//! AST owner 决定的 value / statement expression context。

use crate::{
    ast::{ExpressionId, StatementId},
    parser::{Expression, ParameterModeMarker, ParsedFile, Statement},
};

use super::expression_use_kernel::{
    ControlTailAction, ControlTailKind, ExpressionNodeShape, InoutStorageStep,
    StatementContainerKind, StatementPropagationKind, control_tail_action, inout_storage_step,
    is_statement_position_element, statement_propagation_kind,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExpressionUse {
    Value,
    Statement,
    InoutStorage,
}

fn expression_node_shape(expression: &Expression) -> ExpressionNodeShape {
    match expression {
        Expression::Group { .. } => ExpressionNodeShape::Group,
        Expression::Name => ExpressionNodeShape::Name,
        Expression::If { .. } => ExpressionNodeShape::If,
        Expression::When { .. } => ExpressionNodeShape::When,
        _ => ExpressionNodeShape::Other,
    }
}

pub(crate) fn collect_expression_uses(parsed: &ParsedFile) -> Vec<ExpressionUse> {
    let mut uses = vec![ExpressionUse::Value; parsed.ast().expressions().len()];
    for (_, node) in parsed.ast().statements().iter() {
        let container = match node.payload() {
            Statement::Block { elements } => {
                Some((StatementContainerKind::Block, elements.as_slice()))
            }
            Statement::LambdaBody { elements } => {
                Some((StatementContainerKind::LambdaBody, elements.as_slice()))
            }
            Statement::ControlBody { elements } => {
                Some((StatementContainerKind::ControlBody, elements.as_slice()))
            }
            _ => None,
        };
        let Some((container_kind, elements)) = container else {
            continue;
        };
        for (index, &statement) in elements.iter().enumerate() {
            if !is_statement_position_element(container_kind, index, elements.len()) {
                continue;
            }
            if let Ok(statement) = parsed.ast().statements().get(statement)
                && let Statement::Expression { expression } = statement.payload()
            {
                mark_statement_expression(parsed, *expression, &mut uses);
            }
        }
    }
    for (_, node) in parsed.ast().expressions().iter() {
        if let Expression::Call { arguments, .. } = node.payload() {
            for argument in arguments {
                if matches!(argument.mode_marker, Some(ParameterModeMarker::Inout(_))) {
                    mark_inout_storage_name(parsed, argument.value, &mut uses);
                }
            }
        }
    }
    uses
}

fn mark_inout_storage_name(parsed: &ParsedFile, mut id: ExpressionId, uses: &mut [ExpressionUse]) {
    // Only the direct place changes use. Field receivers and index operands still read values.
    while let Ok(node) = parsed.ast().expressions().get(id) {
        match inout_storage_step(expression_node_shape(node.payload())) {
            InoutStorageStep::UnwrapGroup => {
                if let Expression::Group { expression } = node.payload() {
                    id = *expression;
                }
            }
            InoutStorageStep::MarkInoutStorage => {
                uses[id.index()] = ExpressionUse::InoutStorage;
                break;
            }
            InoutStorageStep::Stop => break,
        }
    }
}

fn mark_statement_expression(parsed: &ParsedFile, id: ExpressionId, uses: &mut [ExpressionUse]) {
    uses[id.index()] = ExpressionUse::Statement;
    let Ok(node) = parsed.ast().expressions().get(id) else {
        return;
    };
    match statement_propagation_kind(expression_node_shape(node.payload())) {
        StatementPropagationKind::UnwrapGroup => {
            if let Expression::Group { expression } = node.payload() {
                mark_statement_expression(parsed, *expression, uses);
            }
        }
        StatementPropagationKind::ControlIf => {
            if let Expression::If {
                then_branch,
                else_branch,
                ..
            } = node.payload()
            {
                mark_control_tail(parsed, *then_branch, uses);
                if let Some(else_branch) = else_branch {
                    mark_control_tail(parsed, *else_branch, uses);
                }
            }
        }
        StatementPropagationKind::ControlWhen => {
            if let Expression::When { entries, .. } = node.payload() {
                for entry in entries {
                    mark_control_tail(parsed, entry.body, uses);
                }
            }
        }
        StatementPropagationKind::Leaf => {}
    }
}

fn mark_control_tail(parsed: &ParsedFile, statement: StatementId, uses: &mut [ExpressionUse]) {
    let Ok(node) = parsed.ast().statements().get(statement) else {
        return;
    };
    let (kind, has_last) = match node.payload() {
        Statement::Expression { .. } => (ControlTailKind::Expression, false),
        Statement::ControlBody { elements } => (ControlTailKind::ControlBody, !elements.is_empty()),
        _ => (ControlTailKind::Other, false),
    };
    match control_tail_action(kind, has_last) {
        ControlTailAction::MarkExpression => {
            if let Statement::Expression { expression } = node.payload() {
                mark_statement_expression(parsed, *expression, uses);
            }
        }
        ControlTailAction::InspectLastElement => {
            if let Statement::ControlBody { elements } = node.payload()
                && let Some(last) = elements.last()
                && let Ok(statement) = parsed.ast().statements().get(*last)
                && let Statement::Expression { expression } = statement.payload()
            {
                mark_statement_expression(parsed, *expression, uses);
            }
        }
        ControlTailAction::Stop => {}
    }
}
