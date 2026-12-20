//! Bind caller-owned hidden loans only for the exact worker variant.
use super::*;
use crate::ssa::model::{EntityId, FunctionId, LoanKind};
use lang_frontend::ownership_checking::{LoanKind as CheckedLoanKind, UnitLoanTarget};

pub(super) struct Worker {
    pub(super) formal: UnitSymbolId,
    pub(super) thunk: FunctionId,
    pub(super) invokes: BTreeSet<UnitExpressionId>,
    pub(super) emitted: BTreeSet<UnitExpressionId>,
    /// Forwarding calls of this body: the callee's callback slot and its private variant.
    pub(super) forwards: BTreeMap<UnitExpressionId, (usize, FunctionId)>,
    pub(super) forwarded: BTreeSet<UnitExpressionId>,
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
        // The outer worker serves the custody itself; a helper hop serves one
        // forwarding call of it, with that helper's own formal and uses.
        let (expected, index, formal, invokes, forwards) = match input.hop {
            None => (
                Some(&proof.worker),
                proof.parameter_index,
                proof.formal,
                &proof.invokes,
                &proof.forwards,
            ),
            Some(call) => {
                let hop = proof.forward(call).ok_or_else(invalid)?;
                let key = self.inputs.source_plan.source(self.inputs.source_token);
                (
                    key.filter(|key| key.target() == hop.target),
                    hop.parameter_index,
                    hop.formal,
                    &hop.invokes,
                    &hop.forwards,
                )
            }
        };
        let expected = expected.ok_or_else(invalid)?;
        let invokes = match (proof.initializer, input.initializer, &self.inputs.body) {
            (Some((_, lambda)), Some(id), RefineBody::Lambda(thunk))
                if input.worker == id
                    && input.hop.is_none()
                    && thunk.expression == lambda
                    && thunk.environment.is_none()
                    && thunk.captures.is_empty()
                    && thunk.direct_capture_call.is_none()
                    && self.inputs.function_item.is_none() =>
            {
                invokes.clone()
            }
            (Some((call, _)), Some(id), RefineBody::Expression(body))
                if input.worker != id
                    && input.hop.is_none()
                    && call == self.unit(*body)
                    && self.inputs.function_item.is_some() =>
            {
                BTreeSet::from([call])
            }
            (None, None, RefineBody::Block(_) | RefineBody::Expression(_))
                if self.inputs.function_item.is_some() =>
            {
                invokes.clone()
            }
            _ => return Err(invalid()),
        };
        let forwards = forwards
            .iter()
            .map(|hop| {
                let function = *input.hops.get(&hop.call).ok_or_else(invalid)?;
                Ok((hop.call, (hop.parameter_index, function)))
            })
            .collect::<Result<BTreeMap<_, _>, LoweringError>>()?;
        let capture_count = proof.capture_order.len();
        let expected_count = self
            .inputs
            .parameters
            .len()
            .checked_sub(1)
            .and_then(|count| count.checked_add(capture_count))
            .ok_or_else(invalid)?;
        if self.inputs.source_plan.source(self.inputs.source_token) != Some(expected)
            || self.inputs.source_plan.source(input.caller).is_none()
            || self
                .inputs
                .function_ids
                .get(expected)
                .is_none_or(|&ordinary| ordinary == input.worker)
            || forwards
                .values()
                .any(|&(_, function)| function == input.worker)
            || self.inputs.parameters.get(index) != Some(&formal)
            || self.inputs.modes.get(index) != Some(&ParameterMode::Borrow)
            || input.worker == input.thunk
            || capture_count == 0
            || entities.len() != expected_count
            || self.inputs.receiver.is_some()
            || self.inputs.partial_resource.is_some()
            || self.inputs.loop_resource.is_some()
            || self.inputs.borrow_return.is_some()
            || self.inputs.carrier_return.is_some()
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
        let thunk = input.thunk;
        let slots =
            self.bind_parameters_with_hidden(entities, &[], Some((index, &capture_types)))?;
        self.direct_capture_worker = Some(Worker {
            formal,
            thunk,
            invokes,
            emitted: BTreeSet::new(),
            forwards,
            forwarded: BTreeSet::new(),
            capture_slots: slots,
        });
        Ok(())
    }

    pub(super) fn check_direct_worker_uses(&self) -> Result<(), LoweringError> {
        if self.direct_capture_worker.as_ref().is_some_and(|worker| {
            worker.invokes != worker.emitted || worker.forwards.keys().ne(worker.forwarded.iter())
        }) {
            return Err(error(LoweringErrorKind::MissingFact, self.inputs.span));
        }
        Ok(())
    }

    /// The inline initializer is a virtual temporary. Its original shared loan
    /// and cleanup must still be present at the constructor, never on a later edge.
    pub(super) fn direct_list_initializer(
        &mut self,
        call: UnitExpressionId,
        formation: UnitExpressionId,
        span: Span,
    ) -> Result<Option<FunctionId>, LoweringError> {
        let Some(input) = self.inputs.direct_capture_worker.as_ref() else {
            return Ok(None);
        };
        let Some(init) = input.initializer else {
            return Ok(None);
        };
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let proof = self
            .inputs
            .source_plan
            .direct_capture_custody(input.caller, input.outer_call, input.formation)
            .ok_or_else(missing)?;
        // A constructor in the size expression keeps its ordinary initializer.
        let (constructor, lambda) = proof.initializer.ok_or_else(missing)?;
        if call != constructor {
            return Ok(None);
        }
        let loan = self
            .inputs
            .drop_index
            .and_then(|index| index.exact_call_loan(call, formation, self.inputs.owned.loans()))
            .ok_or_else(missing)?;
        if lambda != formation
            || init == input.worker
            || loan.kind() != CheckedLoanKind::Shared
            || loan.target() != &UnitLoanTarget::Temporary(formation)
        {
            return Err(missing());
        }
        let worker = self.direct_capture_worker.as_mut().ok_or_else(missing)?;
        if !worker.invokes.contains(&call) || !worker.emitted.insert(call) {
            return Err(missing());
        }
        Ok(Some(init))
    }

    pub(super) fn finish_list_initializer(
        &mut self,
        call: UnitExpressionId,
        formation: UnitExpressionId,
    ) -> Result<(), LoweringError> {
        let point = UnitDropPoint::CallReturn(call);
        self.end_result_bindings(point)?;
        let rows = self.collect_drops(point);
        let span = self.span(formation.expression());
        if !matches!(rows.as_slice(), [(_, UnitDropTarget::Temporary(actual), origin)] if *actual == formation && *origin == span)
        {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        self.finish_drops(&rows);
        Ok(())
    }

    /// The private helper variant a forwarding call reaches when `operand`, at callee
    /// slot `parameter`, is this body's own callback formal; `None` for any other operand.
    pub(super) fn direct_forward(
        &mut self,
        call: UnitExpressionId,
        operand: ExpressionId,
        parameter: usize,
    ) -> Result<Option<(FunctionId, Vec<Slot>)>, LoweringError> {
        let Some(worker) = self.direct_capture_worker.as_ref() else {
            return Ok(None);
        };
        let Some(&(slot, function)) = worker.forwards.get(&call) else {
            return Ok(None);
        };
        if slot != parameter {
            return Ok(None);
        }
        let (node, span) = self.node(operand)?;
        if !matches!(node, Expression::Name) || self.reference(span) != Ok(worker.formal) {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let worker = self
            .direct_capture_worker
            .as_mut()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        if !worker.forwarded.insert(call) {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        Ok(Some((function, worker.capture_slots.clone())))
    }
}
