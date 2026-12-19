//! Refine consumption of one sealed environment-free owning invocation.
use super::*;
use crate::ssa::{
    lowering_support::{LoweringErrorKind, callable_instances::CallableKey, error},
    model::SsaTypeKind,
    unit_plan::{ThinOwnedExit, ThinOwnedWorker},
};
use lang_frontend::type_checking::{
    BuiltinType, ParameterMode, UnitCallDescriptor, UnitExpressionId,
};

impl RefineInputs<'_> {
    pub(super) fn thin_owned_worker(&self) -> Option<&ThinOwnedWorker> {
        self.source_plan
            .thin_owned_worker(self.source_plan.source(self.source_token)?)
    }

    pub(super) fn thin_owned_argument(
        &self,
        descriptor: &UnitCallDescriptor,
        argument: UnitExpressionId,
        ordinal: usize,
    ) -> Option<SsaTypeId> {
        let call = descriptor.expression();
        let site = self.source_plan.thin_owned_site(self.source_token, call)?;
        let (target, _) = site.delivery.destination();
        let key = self
            .source_plan
            .call_site(self.source_token, call)?
            .dispatch_key()?;
        let local = self.callables.get(&argument)?;
        (ordinal == 0
            && site.delivery.argument() == argument
            && self.owned.thin_owned_delivery_at(call) == Some(&site.delivery)
            && self.function_ids.contains_key(key)
            && key.callable_arguments() == [(0, site.token)]
            && descriptor.target() == lang_frontend::type_checking::UnitCallTarget::Declaration(target)
            && call.source_unit() == self.source_unit
            && argument.source_unit() == self.source_unit
            && local.captures.is_empty()
            && matches!(self.source_plan.callable(site.token), Some(CallableKey::Lambda { owner, expression })
                if *owner == self.source_token && *expression == argument))
        .then_some(local.callable)
    }

    // A relay sends its entry formal, never a new closure of the same type.
    pub(super) fn thin_owned_forward_argument(
        &self,
        descriptor: &UnitCallDescriptor,
        argument: UnitExpressionId,
        ordinal: usize,
    ) -> Option<UnitSymbolId> {
        let call = descriptor.expression();
        let current = self.thin_owned_worker()?;
        let ThinOwnedExit::Relay { forward, .. } = current.exit else {
            return None;
        };
        let target = self.source_plan.thin_owned_site(self.source_token, call)?;
        let key = self
            .source_plan
            .call_site(self.source_token, call)?
            .dispatch_key()?;
        let formal = current.delivery.destination().1;
        (ordinal == 0
            && forward.call() == call
            && forward.argument() == argument
            && target.delivery == forward
            && descriptor.target()
                == lang_frontend::type_checking::UnitCallTarget::Declaration(
                    forward.destination().0,
                )
            && matches!(target.exit, ThinOwnedExit::Terminal { .. })
            && current.token == target.token
            && key.callable_arguments() == [(0, current.token)]
            && self.function_ids.contains_key(key)
            && self.owned.thin_owned_forward_at(call) == Some(&forward)
            && argument.source_unit() == self.source_unit
            && matches!(self.owned.callable_origin(argument).map(|fact| fact.origin()),
                Some(lang_frontend::ownership_checking::UnitCallableOrigin::Parameter(actual))
                    if actual == formal))
        .then_some(formal)
    }
}

pub(super) fn physical_formal(
    inputs: &RefineInputs<'_>,
    function: &Function,
    entry: BlockId,
    parameters: &[EntityId],
    types: &RefineTypes<'_>,
    worker: &ThinOwnedWorker,
) -> Result<(UnitSymbolId, SsaTypeId), LoweringError> {
    let miss = || error(LoweringErrorKind::MissingFact, inputs.span);
    let key = inputs
        .source_plan
        .source(inputs.source_token)
        .ok_or_else(miss)?;
    let (declaration, formal) = worker.delivery.destination();
    let [entity @ EntityId::Value(_)] = parameters else {
        return Err(miss());
    };
    let Some(EntityType::Value(physical)) = function.entity(*entity).map(|row| row.ty) else {
        return Err(miss());
    };
    if inputs.function_item != Some(worker.item)
        || !matches!(inputs.body, RefineBody::Expression(tail)
            if UnitExpressionId::new(inputs.source_unit, tail) == worker.exit.site())
        || inputs.parameters.as_slice() != [formal]
        || inputs.modes.as_slice() != [ParameterMode::Value]
        || inputs.receiver.is_some()
        || inputs.borrow_return.is_some()
        || inputs.carrier_return.is_some()
        || key.target()
            != lang_frontend::type_checking::UnitCallableTarget::Declaration(declaration)
        || key.callable_arguments() != [(0, worker.token)]
        || inputs.function_ids.get(key) != Some(&function.id())
        || inputs.typed.types().builtin(BuiltinType::Int) != Some(inputs.return_type)
        || match worker.exit {
            ThinOwnedExit::Terminal {
                drop_ordinal, drop, ..
            } => inputs.owned.drops().get(drop_ordinal) != Some(&drop),
            ThinOwnedExit::Relay { forward, .. } => {
                inputs.owned.thin_owned_forward_at(forward.call()) != Some(&forward)
                    || inputs.owned.drops().iter().any(|row| {
                        row.target()
                            == lang_frontend::ownership_checking::UnitDropTarget::Named(formal)
                    })
            }
        }
        || !matches!(types.ssa_types.get(physical.index()),
            Some(SsaTypeKind::FunctionPointer { signature }) if signature.parameters.is_empty() && signature.returns.len() == 1 && !signature.never_returns)
        || function
            .block(entry)
            .is_none_or(|block| block.parameters.as_slice() != parameters)
    {
        return Err(miss());
    }
    Ok((formal, physical))
}

pub(super) fn checked_body(
    inputs: &RefineInputs<'_>,
    worker: &ThinOwnedWorker,
    body: &body::RefinedBody,
) -> Result<(), LoweringError> {
    use body::{ROp, RTerm};
    let miss = || error(LoweringErrorKind::MissingFact, inputs.span);
    let [formal] = body.parameters.as_slice() else {
        return Err(miss());
    };
    let [entry] = body.blocks.as_slice() else {
        return Err(miss());
    };
    let result = match worker.exit {
        ThinOwnedExit::Terminal { span, drop, .. } => {
            let [invoke, cleanup] = entry.statements.as_slice() else {
                return Err(miss());
            };
            let [result] = invoke.results.as_slice() else {
                return Err(miss());
            };
            if invoke.span != span
                || !matches!(&invoke.op, ROp::CallableInvoke { callable, arguments } if callable == formal && arguments.is_empty())
                || cleanup.span != drop.value_origin()
                || !cleanup.results.is_empty()
                || !matches!(&cleanup.op, ROp::Drop { owner } if owner == formal)
            {
                return Err(miss());
            }
            result
        }
        ThinOwnedExit::Relay { forward, span } => {
            let [call] = entry.statements.as_slice() else {
                return Err(miss());
            };
            let [result] = call.results.as_slice() else {
                return Err(miss());
            };
            let descriptor = inputs.typed.call(forward.call()).ok_or_else(miss)?;
            let target = inputs
                .source_plan
                .call_site(inputs.source_token, forward.call())
                .and_then(|site| site.dispatch_key())
                .and_then(|key| inputs.function_ids.get(key))
                .ok_or_else(miss)?;
            if inputs
                .thin_owned_forward_argument(descriptor, forward.argument(), 0)
                .is_none()
                || call.span != span
                || !matches!(&call.op, ROp::DirectCall { callee, receiver: None, arguments }
                    if callee == target && arguments.as_slice() == [*formal])
            {
                return Err(miss());
            }
            result
        }
    };
    if !matches!(&entry.terminator, Some((RTerm::Return(Some(slot)), _)) if slot == result) {
        return Err(miss());
    }
    Ok(())
}
