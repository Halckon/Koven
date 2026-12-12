//! Preparation of the inner reinitialization edge of a resource join.

use super::{
    Checker, Expression, OwnedValue, StatementId, UnitExpressionId, ValueState, arm_expression,
    settled, static_output,
};

/// A proved inner split after the same lexical root has already been moved.
/// The flat planner may erase this generation at its merge, but it must not
/// authorize the outer join until the backend consumes both exact controls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PartialResourceReinitEdge {
    pub(super) control: UnitExpressionId,
    pub(super) replacement_arm: usize,
    pub(super) assignment: UnitExpressionId,
    pub(super) formation: UnitExpressionId,
    pub(super) replacement: OwnedValue,
}

pub(super) fn observe_partial_reinit_edge(
    checker: &Checker<'_>,
    control: UnitExpressionId,
    arms: [StatementId; 2],
    before: &ValueState,
    after: &[ValueState],
    original: &OwnedValue,
) -> Option<PartialResourceReinitEdge> {
    let [then, otherwise] = after else {
        return None;
    };
    let root = original.symbol;
    if !checker.diagnostics.is_empty()
        || checker.constant_control
        || control.source_unit() != checker.source_unit
        || root.source_unit() != checker.source_unit
        || before.position(root).is_some()
        || ![before, then, otherwise].into_iter().all(settled)
    {
        return None;
    }
    let (replacement_arm, replacement) = match (then.position(root), otherwise.position(root)) {
        (Some(index), None) => (0, &then.values[index]),
        (None, Some(index)) => (1, &otherwise.values[index]),
        _ => return None,
    };
    let absent_arm = 1 - replacement_arm;
    let assignment = arm_expression(checker, arms[replacement_arm])?;
    let output = arm_expression(checker, arms[absent_arm])?;
    static_output(checker, output.expression())?;
    let ast = checker.parsed.ast().expressions();
    let assignment_node = ast.get(assignment.expression()).ok()?;
    let Expression::Assignment {
        target,
        operator: crate::parser::AssignmentOperator::Assign,
        value,
        ..
    } = assignment_node.payload()
    else {
        return None;
    };
    let target_id = checker.unit_expression(*target);
    let formation = checker.unit_expression(*value);
    let descriptor = checker.typed.assignment(assignment)?;
    let construction = checker.typed.construction(formation)?;
    let ty = checker.typed.symbol_type(root)?;
    let target_place = checker.place(*target).ok()??;
    if !target_place.is_root()
        || target_place.root() != root
        || !matches!(ast.get(*target).ok()?.payload(), Expression::Name)
        || descriptor.expression() != assignment
        || descriptor.target() != target_id
        || descriptor.value() != formation
        || descriptor.operator() != crate::parser::AssignmentOperator::Assign
        || descriptor.target_type() != ty
        || !descriptor.falls_through()
        || checker.typed.expression_falls_through(formation) != Some(true)
        || construction.expression() != formation
        || construction.result_type() != ty
        || checker.typed.is_resource_type(ty) != Some(true)
        || replacement.owner.is_some()
        || replacement.origin != assignment_node.span()
        || replacement.origin == original.origin
        || replacement.declaration != original.declaration
        || replacement.scope_depth != original.scope_depth
        || after[absent_arm].values != before.values
        || !after[replacement_arm]
            .values
            .iter()
            .filter(|value| value.symbol != root)
            .eq(before.values.iter())
    {
        return None;
    }
    Some(PartialResourceReinitEdge {
        control,
        replacement_arm,
        assignment,
        formation,
        replacement: replacement.clone(),
    })
}
