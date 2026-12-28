//! Source-qualified immutable receipt for one actual inner lexical Break.
//! The receipt is not independent ownership or control-flow authority.
use super::*;

/// Exact inner while and its actual inert explicit exit.
#[derive(Clone, Copy, Debug)]
pub struct MixedLoopNestedBreak {
    statement: UnitStatementId,
    condition: UnitExpressionId,
    body: UnitStatementId,
    jump: UnitExpressionId,
    output: UnitExpressionId,
    counter: UnitSymbolId,
}

impl MixedLoopNestedBreak {
    pub(in crate::ownership_checking) fn new(
        statement: UnitStatementId,
        condition: UnitExpressionId,
        body: UnitStatementId,
        jump: UnitExpressionId,
        output: UnitExpressionId,
        counter: UnitSymbolId,
    ) -> Self {
        Self {
            statement,
            condition,
            body,
            jump,
            output,
            counter,
        }
    }
    /// Exact inner statement, condition and body.
    pub fn loop_scope(self) -> (UnitStatementId, UnitExpressionId, UnitStatementId) {
        (self.statement, self.condition, self.body)
    }
    /// Exact bare Break and static output from the authored inner body.
    pub fn body_sites(self) -> (UnitExpressionId, UnitExpressionId) {
        (self.output, self.jump)
    }
    /// Same ordinary Int source root as the enclosing loop/guard.
    pub fn counter(self) -> UnitSymbolId {
        self.counter
    }
}

impl MixedLoopPlan {
    /// Available only on the independently validated two-invariant Continue plan.
    pub fn nested_break(&self) -> Option<MixedLoopNestedBreak> {
        self.nested_break
    }
    pub(super) fn validate_nested_break(&self) -> Option<()> {
        let Some(site) = self.nested_break else {
            return Some(());
        };
        let [older, younger] = self.invariant_outer.as_slice() else {
            return None;
        };
        let source = self.caller.source_unit();
        (self.outer_pending.is_empty()
            && self.transfer == MixedLoopTransfer::Continue
            && self.ordered_peer.is_none()
            && self.same_round_peers.is_none()
            && self.retained_callback.is_none()
            && self.actions.iter().all(Vec::is_empty)
            && older.common_borrow.is_none()
            && younger.common_borrow.is_none()
            && site.statement.source_unit() == source
            && site.body.source_unit() == source
            && site.condition.source_unit() == source
            && site.jump.source_unit() == source
            && site.output.source_unit() == source
            && site.counter.source_unit() == source
            && site.statement != self.loop_scope.0
            && site.body != self.loop_scope.2
            && site.condition != self.loop_scope.1
            && site.jump != self.guard.3
            && site.counter != self.generation.0
            && site.counter != older.symbol
            && site.counter != younger.symbol)
            .then_some(())
    }
}
