use crate::{
    ast::{AstError, ExpressionId},
    parser::{WhenCondition, WhenEntry},
};

use super::when_prefix_jumps_kernel::{when_condition_outcome, when_condition_step};

/// Walk the selector prefixes that can be evaluated. The return value says
/// whether all entries can be missed without a control transfer.
pub(super) fn visit_when_prefix<'a>(
    entries: &'a [WhenEntry],
    subjectful: bool,
    mut operand_stops: impl FnMut(ExpressionId) -> Result<bool, AstError>,
    possible_results: impl Fn(ExpressionId) -> (bool, bool),
    mut visit: impl FnMut(&'a WhenEntry, &'a [WhenCondition], bool),
) -> Result<bool, AstError> {
    for entry in entries {
        if entry.else_span.is_some() {
            visit(entry, &[], true);
            return Ok(false);
        }

        let mut may_match = false;
        for (index, condition) in entry.conditions.iter().enumerate() {
            let stops = if let Some(operand) = when_operand(condition) {
                operand_stops(operand)?
            } else {
                false
            };
            let outcome = if stops {
                (false, true)
            } else {
                match condition {
                    WhenCondition::Expression(operand) => {
                        when_condition_outcome(subjectful, true, possible_results(*operand))
                    }
                    _ => when_condition_outcome(subjectful, false, (true, true)),
                }
            };
            let step = when_condition_step(may_match, stops, outcome);
            may_match = step.may_match;
            if step.terminates_when {
                visit(entry, &entry.conditions[..=index], may_match);
                return Ok(false);
            }
        }
        visit(entry, &entry.conditions, may_match);
    }
    Ok(true)
}

pub(super) fn when_operand(condition: &WhenCondition) -> Option<ExpressionId> {
    match condition {
        WhenCondition::Expression(expression) | WhenCondition::Contains { expression, .. } => {
            Some(*expression)
        }
        WhenCondition::TypeTest { .. } => None,
    }
}
