//! 分支与循环出口的析构选择：按出口后的活跃集挑出不再使用的值，循环外声明且循环内未出现的值留到循环结束。
use super::{
    Checker, DropPlanner, ExpressionId, OwnedValue, OwnershipCheckingError, PlannerDropPoint,
    StatementId, UnitSymbolId, ValueState,
};

impl DropPlanner<'_, '_> {
    pub(super) fn drop_branch_exit(
        &mut self,
        control: ExpressionId,
        branch: usize,
        state: &mut ValueState,
    ) {
        self.drop_branch_exit_preserving(control, branch, state, None);
    }

    pub(super) fn drop_branch_exit_preserving(
        &mut self,
        control: ExpressionId,
        branch: usize,
        state: &mut ValueState,
        protected: Option<UnitSymbolId>,
    ) {
        let live_after = &self.liveness.expression_after[control.index()];
        let symbols = state
            .values
            .iter()
            .filter(|value| {
                Some(value.symbol) != protected
                    && !live_after.contains(&value.symbol)
                    && !Self::waits_for_loop_exit(self.checker, self.loop_spans.last(), value)
            })
            .map(|value| value.symbol)
            .collect::<Vec<_>>();
        for symbol in symbols.into_iter().rev() {
            self.drop_named_asap(
                PlannerDropPoint::BranchExit { control, branch },
                symbol,
                state,
            );
        }
    }

    /// 在最内层循环之前声明、循环内又从未出现的值。它在循环体里始终不存活，
    /// 若在某个分支出口析构，下一轮会再析构一次；统一留给 `LoopExit` 或离开循环的转移。
    pub(super) fn waits_for_loop_exit(
        checker: &Checker<'_>,
        within: Option<&crate::source::Span>,
        value: &OwnedValue,
    ) -> bool {
        within.is_some_and(|within| {
            let declared_inside = within.start() <= value.declaration.start()
                && value.declaration.end() <= within.end();
            !declared_inside
                && !checker
                    .references_by_span
                    .range((within.start(), 0)..(within.end(), 0))
                    .any(|(_, &symbol)| symbol == value.symbol)
        })
    }

    pub(super) fn enter_loop_span(
        &mut self,
        id: StatementId,
    ) -> Result<(), OwnershipCheckingError> {
        let span = self.checker.parsed.ast().statements().get(id)?.span();
        self.loop_spans.push(span);
        Ok(())
    }

    pub(super) fn drop_loop_exit(&mut self, statement: StatementId, state: &mut ValueState) {
        let live_after = &self.liveness.statement_after[statement.index()];
        // 内层循环的出口仍在外层循环体内，按外一层循环判断。
        let own = self
            .checker
            .parsed
            .ast()
            .statements()
            .get(statement)
            .ok()
            .map(|node| node.span());
        let enclosing = self
            .loop_spans
            .iter()
            .rev()
            .find(|span| Some(**span) != own);
        let symbols = state
            .values
            .iter()
            .filter(|value| {
                !live_after.contains(&value.symbol)
                    && !Self::waits_for_loop_exit(self.checker, enclosing, value)
            })
            .map(|value| value.symbol)
            .collect::<Vec<_>>();
        for symbol in symbols.into_iter().rev() {
            self.drop_named_asap(PlannerDropPoint::LoopExit(statement), symbol, state);
        }
    }
}
