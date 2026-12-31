//! Refine consumption of one sealed environment-free owning invocation.
use super::*;
use crate::ssa::{
    lowering_support::{LoweringErrorKind, callable_instances::CallableKey, error},
    model::SsaTypeKind,
    unit_plan::{ThinOwnedExit, ThinOwnedWorker},
};
use lang_frontend::type_checking::{
    CallableResultSource, ParameterMode, UnitCallDescriptor, UnitExpressionId,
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
            && descriptor.return_type() == site.delivery.result_type()
            && descriptor.result_source() == CallableResultSource::Owned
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
            && descriptor.return_type() == forward.result_type()
            && descriptor.result_source() == CallableResultSource::Owned
            && current.delivery.result_type() == forward.result_type()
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
    let result = *types
        .type_ids
        .get(&worker.delivery.result_type())
        .ok_or_else(miss)?;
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
        || inputs.return_type != worker.delivery.result_type()
        || function.return_types != [result]
        || function.never_returns
        || match worker.exit {
            ThinOwnedExit::Terminal {
                drop_ordinal, drop, ..
            } => inputs.owned.drops().get(drop_ordinal) != Some(&drop),
            ThinOwnedExit::Relay { forward, .. } => {
                inputs.owned.thin_owned_forward_at(forward.call()) != Some(&forward)
                    || inputs.owned.has_named_drop(formal)
            }
        }
        || !matches!(types.ssa_types.get(physical.index()),
            Some(SsaTypeKind::FunctionPointer { signature }) if signature.parameters.is_empty() && signature.returns == [result] && !signature.never_returns)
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
    types: &RefineTypes<'_>,
) -> Result<(), LoweringError> {
    use body::ROp;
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
    let result_ty = *types
        .type_ids
        .get(&worker.delivery.result_type())
        .ok_or_else(miss)?;
    if !returns_exact_result(body, entry, *result, result_ty) {
        return Err(miss());
    }
    Ok(())
}

fn returns_exact_result(
    body: &body::RefinedBody,
    entry: &body::RBlock,
    result: body::Slot,
    result_ty: SsaTypeId,
) -> bool {
    body.slots.get(result.0) == Some(&EntityType::Value(result_ty))
        && matches!(&entry.terminator, Some((body::RTerm::Return(Some(slot)), _)) if *slot == result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_same_typed_substitute_or_wrong_physical_type_is_not_the_actual_returned_result() {
        use crate::ssa::model::Program;
        let mut program = Program::default();
        let module_id = program.add_module("thin-result");
        let module = program.module_mut(module_id).unwrap();
        let string = module.intern_type(SsaTypeKind::StringOwner);
        let float = module.intern_type(SsaTypeKind::Float32);
        let mut sources = lang_frontend::source::SourceMap::new();
        let source = sources.add_source("thin-result.ko", "result").unwrap();
        let span = sources.span(source, 0, 6).unwrap();
        for result_ty in [string, float] {
            let mut body = body::RefinedBody::default();
            let block = body.block();
            let invoked = body.slot(EntityType::Value(result_ty));
            let substitute = body.slot(EntityType::Value(result_ty));
            body.blocks[block.0].terminator = Some((body::RTerm::Return(Some(invoked)), span));
            assert!(returns_exact_result(
                &body,
                &body.blocks[block.0],
                invoked,
                result_ty
            ));
            // The result identity is part of the narrow gate; matching types alone cannot authorize this.
            body.blocks[block.0].terminator = Some((body::RTerm::Return(Some(substitute)), span));
            assert!(!returns_exact_result(
                &body,
                &body.blocks[block.0],
                invoked,
                result_ty
            ));
            body.blocks[block.0].terminator = Some((body::RTerm::Return(Some(invoked)), span));
            let wrong_ty = if result_ty == string { float } else { string };
            assert!(!returns_exact_result(
                &body,
                &body.blocks[block.0],
                invoked,
                wrong_ty
            ));
        }
    }
}
