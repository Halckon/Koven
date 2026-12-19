//! Temporary owners with their own checked lifetime inside a call argument.
use super::Checker;
use lang_frontend::{
    ownership_checking::{
        UnitDropFact, UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
        UnitIterationExitKind, UnitIterationExitPlan, UnitIterationOwnershipPlan,
        UnitIterationSourceAccess, UnitLoanTarget,
    },
    type_checking::UnitExpressionId,
};

impl Checker<'_, '_> {
    pub(super) fn scoped_temporary_transfer(
        &self,
        fact: &UnitDropFact,
        expression: UnitExpressionId,
        transfer: UnitExpressionId,
    ) -> bool {
        self.scoped_transfer_drops.get(&(transfer, expression)) == Some(fact)
    }

    /// The loop borrows its own source. An enclosing call borrows the argument
    /// only after it finishes, so its span cannot identify this source's lender.
    pub(super) fn record_temporary_iteration_exits(
        &mut self,
        plan: &UnitIterationOwnershipPlan,
    ) -> bool {
        let source = plan.descriptor().source();
        if plan.source_access() != UnitIterationSourceAccess::Temporary
            || plan.source() != Some(&UnitLoanTarget::Temporary(source))
        {
            return false;
        }
        let source_drop = |exit: &UnitIterationExitPlan| {
            let id = match exit.kind() {
                UnitIterationExitKind::Return(id) | UnitIterationExitKind::Break(id) => id,
                // Continue and fallthrough retain the provider for the backedge.
                _ => return None,
            };
            if id.source_unit() != source.source_unit()
                || exit.point() != UnitDropPoint::ControlTransfer(id)
            {
                return None;
            }
            // A nested exit contains all providers and the abandoned call prefix.
            // Only the drop immediately following this provider belongs to it.
            for pair in exit.actions().windows(2) {
                if let [Action::EndSource(statement), Action::Drop(drop)] = pair
                    && *statement == plan.descriptor().statement()
                    && drop.point() == exit.point()
                    && drop.target() == UnitDropTarget::Temporary(source)
                    && !drop.is_conditional_temporary()
                {
                    return Some(((id, source), *drop));
                }
            }
            None
        };
        // Check this provider's propagation before recording any other exit.
        // A break or explicit return can appear before the first reachable `?`.
        let qualifies = plan.exits().iter().any(|exit| {
            matches!(exit.kind(), UnitIterationExitKind::Return(id)
                if self.inputs.typed.result_propagation(id).is_some()
                    && source_drop(exit).is_some())
        });
        if qualifies {
            self.scoped_transfer_drops
                .extend(plan.exits().iter().filter_map(source_drop));
        }
        qualifies
    }
}
