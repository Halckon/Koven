//! Drop consumption verification helpers for `Builder`.
use super::{Builder, RefineBody, error};
use crate::ssa::{LoweringError, LoweringErrorKind};
use lang_frontend::ownership_checking::{UnitDropPoint, UnitDropTarget};

impl Builder<'_, '_> {
    /// Every drop fact whose point lies in this function must have been consumed.
    pub(super) fn check_all_drops_consumed(&self) -> Result<(), LoweringError> {
        let selected = self.inputs.function_item.and_then(|item| {
            let key = lang_frontend::type_checking::UnitItemId::new(self.inputs.source_unit, item);
            self.inputs
                .owned
                .selected_owned_function(key)
                .map(|plan| plan.provider())
        });
        if selected != self.consumed_finite_provider {
            return Err(error(LoweringErrorKind::MissingFact, self.inputs.span));
        }
        let item = self
            .inputs
            .scope_span()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, self.inputs.span))?;
        for (index, fact) in self.caller_drop_facts().iter().enumerate() {
            if self.consumed_drops.contains(&index)
                || self.inputs.is_enclosing_capture_drop(fact.target())
                || matches!(
                    (&self.inputs.body, fact.target()),
                    (RefineBody::Lambda(thunk), UnitDropTarget::Captured { closure, .. })
                        if thunk.expression == closure
                )
            {
                continue;
            }
            let origin = fact.value_origin();
            if self.point_in_unit(fact.point())
                && origin.source_id() == item.source_id()
                && item.start() <= origin.start()
                && origin.end() <= item.end()
                && (!matches!(self.inputs.body, RefineBody::Lambda(_)) || origin != item)
                && !self.inside_lambda(origin)
                && !self.drop_is_unreachable(fact.point())
            {
                return Err(error(LoweringErrorKind::MissingFact, origin));
            }
        }
        Ok(())
    }

    fn drop_is_unreachable(&self, point: UnitDropPoint) -> bool {
        if self.unreachable_drop_points.contains(&point) {
            return true;
        }
        if self.unreachable_drop_scopes.is_empty() || !self.point_in_unit(point) {
            return false;
        }
        let ast = self.inputs.parsed.ast();
        let span = match point {
            UnitDropPoint::AfterExpression(expression)
            | UnitDropPoint::AfterBinaryOperands(expression)
            | UnitDropPoint::CallReturn(expression)
            | UnitDropPoint::ControlTransfer(expression)
            | UnitDropPoint::LambdaEntry(expression)
            | UnitDropPoint::BeforeReplacement(expression)
            | UnitDropPoint::AfterReplacement(expression)
            | UnitDropPoint::BranchEntry {
                control: expression,
                ..
            }
            | UnitDropPoint::BranchExit {
                control: expression,
                ..
            }
            | UnitDropPoint::WhenComparisonCompleted {
                control: expression,
                ..
            }
            | UnitDropPoint::WhenAlternativeNoMatch {
                control: expression,
                ..
            }
            | UnitDropPoint::WhenAlternativeMatch {
                control: expression,
                ..
            } => ast
                .expressions()
                .get(expression.expression())
                .map(|node| node.span())
                .ok(),
            UnitDropPoint::AfterStatement(statement) | UnitDropPoint::LoopExit(statement) => ast
                .statements()
                .get(statement.statement())
                .map(|node| node.span())
                .ok(),
            UnitDropPoint::FunctionEntry(_) => None,
        };
        // Compare the execution point, not the value's origin. A live owner born
        // outside the skipped subtree may still need a drop on another edge.
        span.is_some_and(|span| {
            self.unreachable_drop_scopes.iter().any(|scope| {
                scope.source_id() == span.source_id()
                    && scope.start() <= span.start()
                    && span.end() <= scope.end()
            })
        })
    }

    fn point_in_unit(&self, point: UnitDropPoint) -> bool {
        let unit = self.inputs.source_unit;
        match point {
            UnitDropPoint::AfterExpression(expression)
            | UnitDropPoint::AfterBinaryOperands(expression)
            | UnitDropPoint::CallReturn(expression)
            | UnitDropPoint::ControlTransfer(expression)
            | UnitDropPoint::LambdaEntry(expression)
            | UnitDropPoint::BeforeReplacement(expression)
            | UnitDropPoint::AfterReplacement(expression)
            | UnitDropPoint::BranchEntry {
                control: expression,
                ..
            }
            | UnitDropPoint::BranchExit {
                control: expression,
                ..
            }
            | UnitDropPoint::WhenComparisonCompleted {
                control: expression,
                ..
            }
            | UnitDropPoint::WhenAlternativeNoMatch {
                control: expression,
                ..
            }
            | UnitDropPoint::WhenAlternativeMatch {
                control: expression,
                ..
            } => expression.source_unit() == unit,
            UnitDropPoint::AfterStatement(statement) | UnitDropPoint::LoopExit(statement) => {
                statement.source_unit() == unit
            }
            UnitDropPoint::FunctionEntry(item) => item.source_unit() == unit,
        }
    }
}
