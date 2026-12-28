//! Exact source-plan authority for an experimental concrete generic Value
//! callback. No other generic Function parameter or ABI is admitted.
use super::*;

impl RefineInputs<'_> {
    pub(super) fn staged_identity_worker(&self) -> Option<(UnitSymbolId, SsaTypeId)> {
        let (authored, worker) = self.source_plan.staged_identity_body(self.source_token)?;
        if !worker
            || self.span != authored.worker_item_span
            || self.parameters.as_slice() != [authored.source.formal]
            || self.modes.as_slice() != [ParameterMode::Value]
            || self.receiver.is_some()
            || self.static_self.is_some()
            || self.borrow_return.is_some()
            || self.carrier_return.is_some()
            || self.return_type != authored.source.concrete
        {
            return None;
        }
        let key = self.source_plan.source(self.source_token)?;
        self.source_plan
            .staged_identity_abi(key, self.span)
            .ok()??;
        let function = self.function_ids.get(key)?;
        let physical = *self.callable_returns.get(function)?;
        Some((authored.source.formal, physical))
    }

    pub(super) fn staged_identity_ingress(
        &self,
        call: UnitExpressionId,
        operand: UnitExpressionId,
        position: usize,
        mode: ParameterMode,
        concrete: UnitTypeId,
    ) -> Option<SsaTypeId> {
        let (authored, worker) = self.source_plan.staged_identity_body(self.source_token)?;
        if worker
            || self.span != authored.caller_item_span
            || call != authored.source.ingress
            || operand != authored.source.operand
            || position != 0
            || mode != ParameterMode::Value
            || concrete != authored.source.concrete
            || self.owned.call_may_dispatch(call) != Some(true)
            || !self.owned.call_argument_completed(operand)
        {
            return None;
        }
        let site = self.source_plan.call_site(self.source_token, call)?;
        let key = site.dispatch_key()?;
        let (actual, _) = self
            .source_plan
            .staged_identity_abi(key, self.span)
            .ok()??;
        if actual != authored {
            return None;
        }
        let function = self.function_ids.get(key)?;
        self.callable_returns.get(function).copied()
    }
}
