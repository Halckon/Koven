//! Ordinary prefix storage and exact direct-unwind admission.
use super::*;
use lang_frontend::ownership_checking::{UnitDropFact, UnitLoanFact};

impl Checker<'_, '_> {
    /// Ordinary control exits end pending call loans before emitting any drops.
    pub(in crate::ssa::refine::subset) fn pending_direct_borrow_temporary(
        &self,
        owner: UnitExpressionId,
        transfer: UnitExpressionId,
        drop: &UnitDropFact,
        loan: &UnitLoanFact,
    ) -> bool {
        let call = loan.call();
        self.inputs.borrow_return.is_none()
            && self.inputs.carrier_return.is_none()
            && loan.kind() == LoanKind::Shared
            && loan.argument() == owner
            && loan.target() == &UnitLoanTarget::Temporary(owner)
            && !drop.is_conditional_temporary()
            && drop.value_origin() == loan.begin_span()
            && self.inputs.owned.call_argument_completed(owner)
            && self
                .inputs
                .source_plan
                .call_site(self.inputs.source_token, call)
                .is_some_and(|site| {
                    site.delegation().is_empty()
                        && self.inputs.owned.call_may_dispatch(call)
                            == Some(site.dispatch_key().is_some())
                })
            && crate::ssa::refine::RefineDropIndex::ends_before_drops(
                self.inputs.drop_index,
                [
                    self.inputs.owned.direct_call_loan_ends(),
                    self.inputs.owned.class_result_argument_unwinds(),
                ],
                transfer,
                loan,
            )
    }
}
