//! Read-only convenience queries over already issued lowering facts.
use super::*;

// Inherent dyn helpers retain the original stable filter order without boxing iterators.
impl dyn UnitLoweringFacts + '_ {
    /// A missing evaluation is distinct from an evaluated operand known to exit.
    #[must_use]
    pub fn interpolation_operand_completes(&self, operand: UnitExpressionId) -> Option<bool> {
        let evaluations = self.interpolation_evaluations();
        evaluations
            .binary_search_by_key(&operand, |entry| entry.operand())
            .ok()
            .map(|index| evaluations[index].completes())
    }

    /// Contracts for one original call, in source argument order.
    pub fn call_argument_contracts_for(
        &self,
        call: UnitExpressionId,
    ) -> impl Iterator<Item = &UnitCallArgumentOwnershipContract> {
        self.call_argument_contracts()
            .iter()
            .filter(move |contract| contract.call() == call)
    }
    /// Captures for one original lambda, in source order.
    pub fn captures_of(
        &self,
        lambda: UnitExpressionId,
    ) -> impl Iterator<Item = &UnitClosureCaptureDescriptor> {
        self.captures()
            .iter()
            .filter(move |capture| capture.lambda() == lambda)
    }
}
