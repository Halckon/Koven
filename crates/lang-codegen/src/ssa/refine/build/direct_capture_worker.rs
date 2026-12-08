//! Bind caller-owned hidden loans only for the exact worker variant.
use super::*;
use crate::ssa::model::{EntityId, FunctionId, LoanKind};
use lang_frontend::ownership_checking::LoanKind as CheckedLoanKind;

pub(super) struct Worker {
    pub(super) formal: UnitSymbolId,
    pub(super) thunk: FunctionId,
    pub(super) invokes: BTreeSet<UnitExpressionId>,
    pub(super) emitted: BTreeSet<UnitExpressionId>,
    pub(super) capture_slots: Vec<Slot>,
}

impl Builder<'_, '_> {
    pub(super) fn bind_direct_worker_parameters(
        &mut self,
        entities: &[EntityId],
    ) -> Result<(), LoweringError> {
        let at = self.inputs.span;
        let invalid = || error(LoweringErrorKind::InvalidModel, at);
        let input = self
            .inputs
            .direct_capture_worker
            .as_ref()
            .ok_or_else(invalid)?;
        let proof = self
            .inputs
            .source_plan
            .direct_capture_custody(input.caller, input.outer_call, input.formation)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, at))?;
        let index = proof.parameter_index;
        let capture_count = proof.capture_order.len();
        let expected_count = self
            .inputs
            .parameters
            .len()
            .checked_sub(1)
            .and_then(|count| count.checked_add(capture_count))
            .ok_or_else(invalid)?;
        if self.inputs.source_plan.source(self.inputs.source_token) != Some(&proof.worker)
            || self.inputs.source_plan.source(input.caller).is_none()
            || self
                .inputs
                .function_ids
                .get(&proof.worker)
                .is_none_or(|&ordinary| ordinary == input.worker)
            || self.inputs.parameters.get(index) != Some(&proof.formal)
            || self.inputs.modes.get(index) != Some(&ParameterMode::Borrow)
            || input.worker == input.thunk
            || capture_count == 0
            || entities.len() != expected_count
            || self.inputs.receiver.is_some()
            || self.inputs.function_item.is_none()
            || self.inputs.partial_resource.is_some()
            || self.inputs.loop_resource.is_some()
            || self.inputs.borrow_return.is_some()
            || self.inputs.carrier_return.is_some()
            || !self.is_unit(self.inputs.return_type)
        {
            return Err(invalid());
        }
        let capture_types = proof
            .capture_order
            .iter()
            .map(|symbol| {
                let target = self.symbol_ssa_type(*symbol, at)?;
                let kind = match proof.captures.get(symbol) {
                    Some(CheckedLoanKind::Shared) => LoanKind::Shared,
                    Some(CheckedLoanKind::Exclusive) => LoanKind::Exclusive,
                    None => return Err(invalid()),
                };
                Ok(EntityType::Loan { kind, target })
            })
            .collect::<Result<Vec<_>, LoweringError>>()?;
        let formal = proof.formal;
        let thunk = input.thunk;
        let invokes = proof.invokes.clone();
        let slots =
            self.bind_parameters_with_hidden(entities, &[], Some((index, &capture_types)))?;
        self.direct_capture_worker = Some(Worker {
            formal,
            thunk,
            invokes,
            emitted: BTreeSet::new(),
            capture_slots: slots,
        });
        Ok(())
    }
}
