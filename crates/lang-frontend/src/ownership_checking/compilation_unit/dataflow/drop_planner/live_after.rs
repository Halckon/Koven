//! Planner liveness lookup, separated from the planner state declaration.
use super::*;
impl DropPlanner<'_, '_> {
    pub(super) fn live_after(
        &self,
        point: PlannerDropPoint,
    ) -> &std::collections::BTreeSet<UnitSymbolId> {
        match point {
            PlannerDropPoint::BranchEntry { control, branch } => self
                .liveness
                .if_branch_live_in
                .get(&control.index())
                .and_then(|arms| arms.get(branch))
                .or_else(|| {
                    self.liveness
                        .when_entry_live_in
                        .get(&(control.index(), branch))
                })
                .unwrap_or(&self.liveness.expression_after[control.index()]),
            PlannerDropPoint::AfterExpression(expression)
            | PlannerDropPoint::AfterBinaryOperands(expression)
            | PlannerDropPoint::CallReturn(expression)
            | PlannerDropPoint::ControlTransfer(expression)
            | PlannerDropPoint::BeforeReplacement(expression)
            | PlannerDropPoint::AfterReplacement(expression)
            | PlannerDropPoint::BranchExit {
                control: expression,
                ..
            }
            | PlannerDropPoint::WhenComparisonCompleted {
                control: expression,
                ..
            }
            | PlannerDropPoint::WhenAlternativeNoMatch {
                control: expression,
                ..
            }
            | PlannerDropPoint::WhenAlternativeMatch {
                control: expression,
                ..
            } => &self.liveness.expression_after[expression.index()],
            PlannerDropPoint::AfterStatement(statement) | PlannerDropPoint::LoopExit(statement) => {
                &self.liveness.statement_after[statement.index()]
            }
            PlannerDropPoint::FunctionEntry(item) => &self.liveness.function_live_in[&item.index()],
            PlannerDropPoint::LambdaEntry(expression) => {
                &self.liveness.lambda_live_in[&expression.index()]
            }
        }
    }
}
