use super::*;

/// The worker already passed exact source admission, the real worklist, and
/// physical declaration. Bind its affine Value by identity without putting the
/// carrier into the normal source type map. Use the existing Refine builder
/// and emitter for the actual body, invocation, and all frontend drop facts.
pub(in crate::ssa) fn lower_scoped_worker(
    inputs: &RefineInputs<'_>,
    function: &mut Function,
    entry: BlockId,
    parameters: &[EntityId],
    types: &RefineTypes<'_>,
    receipt: &crate::ssa::unit_plan::scoped_owned::Worker,
) -> Result<(), LoweringError> {
    let refused = || {
        crate::ssa::lowering_support::error(
            crate::ssa::lowering_support::LoweringErrorKind::UnsupportedNode,
            inputs.span,
        )
    };
    let primary = receipt.argument_ordinal(0).ok_or_else(refused)?;
    let Some(parameter @ EntityId::Value(_)) = parameters.get(primary) else {
        return Err(refused());
    };
    let Some(EntityType::Value(physical)) = function.entity(*parameter).map(|entity| entity.ty)
    else {
        return Err(refused());
    };
    let Some(source) = inputs.source_plan.source(inputs.source_token) else {
        return Err(refused());
    };
    let call_shape_matches = match (receipt.owners(), receipt.invariant_provider, receipt.rhs) {
        (1, None, None) => {
            inputs.modes.as_slice() == [ParameterMode::Value] && parameters.len() == 1
        }
        (1, None, Some(rhs)) => {
            primary == 1
                && rhs.control.source_unit() == inputs.source_unit
                && inputs.parameters.first() == Some(&rhs.list)
                && inputs.modes.as_slice()
                    == [
                        ParameterMode::Value,
                        ParameterMode::Value,
                        ParameterMode::Borrow,
                    ]
                && matches!(
                    parameters,
                    [EntityId::Value(_), EntityId::Value(_), EntityId::Loan(_)]
                )
        }
        (1, Some(provider), None) => {
            provider.source_unit() == inputs.source_unit
                && inputs.modes.as_slice() == [ParameterMode::Value, ParameterMode::Borrow]
                && matches!(parameters, [EntityId::Value(_), EntityId::Loan(_)])
        }
        (2, Some(provider), None) => {
            provider.source_unit() == inputs.source_unit
                && inputs.modes.as_slice()
                    == [
                        ParameterMode::Value,
                        ParameterMode::Value,
                        ParameterMode::Borrow,
                    ]
                && matches!(
                    parameters,
                    [EntityId::Value(_), EntityId::Value(_), EntityId::Loan(_)]
                )
        }
        _ => false,
    };
    if inputs.source_plan.scoped_worker(source) != Some(receipt)
        || inputs.function_ids.get(source) != Some(&function.id())
        || !call_shape_matches
        || inputs.receiver.is_some()
        || inputs.borrow_return.is_some()
        || inputs.carrier_return.is_some()
        || inputs.function_item.is_none_or(|item| {
            inputs
                .owned
                .requires_named_owned_body(lang_frontend::type_checking::UnitItemId::new(
                    inputs.source_unit,
                    item,
                ))
        })
        || function
            .block(entry)
            .is_none_or(|block| block.parameters.as_slice() != parameters)
        || types.ssa_types.get(physical.index())
            != Some(&crate::ssa::model::SsaTypeKind::ScopedOwningCallable)
    {
        return Err(refused());
    }
    if let Some(forward) = receipt.forward {
        use crate::ssa::model::{Operation, Origin, TerminatorKind};
        use crate::ssa::unit_plan::UnitFunctionInstanceKey;
        use lang_frontend::ownership_checking::UnitCallableOrigin;
        use lang_frontend::type_checking::UnitCallTarget;
        let key = UnitFunctionInstanceKey::for_entry(forward.target);
        let callee = *inputs.function_ids.get(&key).ok_or_else(refused)?;
        let route = inputs
            .source_plan
            .call_site(inputs.source_token, receipt.invoke)
            .ok_or_else(refused)?;
        let terminal = inputs.source_plan.scoped_worker(&key).ok_or_else(refused)?;
        let descriptor = inputs.typed.call(receipt.invoke).ok_or_else(refused)?;
        let invocation = inputs
            .parsed
            .ast()
            .expressions()
            .get(receipt.invoke.expression())
            .map_err(|_| refused())?;
        if primary != 0
            || receipt.owners() != 1
            || receipt.invariant_provider.is_some()
            || receipt.rhs.is_some()
            || receipt.nested.is_some()
            || inputs.parameters.as_slice() != [receipt.formal]
            || parameters != [*parameter]
            || route.dispatch_key() != Some(&key)
            || !route.delegation().is_empty()
            || terminal.forward.is_some()
            || terminal.owners() != 1
            || terminal.invariant_provider.is_some()
            || terminal.rhs.is_some()
            || terminal.nested.is_some()
            || descriptor.target() != UnitCallTarget::Declaration(forward.target)
            || receipt.invoke.source_unit() != inputs.source_unit
            || forward.actual.source_unit() != inputs.source_unit
            || !matches!(inputs.owned.callable_origin(forward.actual).map(|fact| fact.origin()),
                Some(UnitCallableOrigin::Parameter(symbol)) if symbol == receipt.formal)
        {
            return Err(refused());
        }
        let origin = Origin::Source(invocation.span());
        function
            .append_instruction(
                entry,
                Operation::DirectCall {
                    callee,
                    receiver: None,
                    arguments: vec![*parameter],
                },
                Vec::new(),
                origin.clone(),
            )
            .map_err(|_| refused())?;
        function
            .set_terminator(entry, TerminatorKind::Return { values: Vec::new() }, origin)
            .map_err(|_| refused())?;
        return Ok(());
    }
    let mut owned_formals = [(receipt.formal, physical); 2];
    for (ordinal, binding) in owned_formals.iter_mut().take(receipt.owners()).enumerate() {
        let index = receipt.argument_ordinal(ordinal).ok_or_else(refused)?;
        let actual = parameters.get(index).ok_or_else(refused)?;
        let formal = receipt.at(ordinal).ok_or_else(refused)?;
        if inputs.parameters.get(index) != Some(&formal.formal)
            || function.entity(*actual).map(|entity| entity.ty) != Some(EntityType::Value(physical))
        {
            return Err(refused());
        }
        *binding = (formal.formal, physical);
    }
    let refined = if let Some(nested) = receipt.nested {
        scoped_nested::build(
            inputs, function, parameters, types, receipt, nested, physical,
        )?
    } else {
        build::build(
            inputs,
            parameters,
            types,
            None,
            &owned_formals[..receipt.owners()],
            receipt.rhs.map(|rhs| (receipt.formal, rhs)),
        )?
    };
    emit::emit(&refined, function, entry, parameters, inputs.span)?;
    let mut invokes = function.instructions.iter().filter(|inst| {
        matches!(
            inst.operation,
            crate::ssa::model::Operation::CallableInvoke { .. }
        )
    });
    for ordinal in 0..receipt.owners() {
        let index = receipt.argument_ordinal(ordinal).ok_or_else(refused)?;
        let actual = parameters.get(index).ok_or_else(refused)?;
        let formal = receipt.at(ordinal).ok_or_else(refused)?;
        let invocation = inputs
            .parsed
            .ast()
            .expressions()
            .get(formal.invoke.expression())
            .map_err(|_| refused())?;
        if formal.invoke.source_unit() != inputs.source_unit
            || !invokes.next().is_some_and(|inst| inst.origin.span() == invocation.span()
                && matches!(inst.operation, crate::ssa::model::Operation::CallableInvoke { callable, .. }
                    if function.entity(EntityId::Value(callable)).is_some_and(|entity|
                        entity.ty == EntityType::Value(physical))
                    && (receipt.invariant_provider.is_some()
                        || receipt.rhs.is_some()
                        || EntityId::Value(callable) == *actual)))
        {
            return Err(refused());
        }
    }
    if invokes.next().is_some() {
        return Err(refused());
    }
    #[cfg(test)]
    ROUTED.with(|routed| {
        if let Some(routed) = routed.borrow_mut().as_mut() {
            routed.push(function.name.clone());
        }
    });
    Ok(())
}

impl RefineInputs<'_> {
    /// Shared admission and actual packing predicate. Neither the source function
    /// type nor a concrete layout alone permits an arbitrary owning call.
    pub(in crate::ssa) fn scoped_owned_delivery(
        &self,
        call: &lang_frontend::type_checking::UnitCallDescriptor,
        argument: lang_frontend::type_checking::UnitExpressionId,
        ordinal: usize,
    ) -> Option<(UnitSymbolId, SsaTypeId)> {
        use crate::ssa::lowering_support::callable_instances::CallableKey;
        use crate::ssa::unit_plan::UnitFunctionInstanceKey;
        use lang_frontend::ownership_checking::UnitCallableOrigin;
        use lang_frontend::type_checking::{BuiltinType, UnitTypeKind};
        let site = call.expression();
        let receipt = self
            .source_plan
            .scoped_site(self.source_token, site)?
            .at(ordinal)?;
        if receipt.delivery.argument != argument || receipt.delivery.ordinal != ordinal {
            return None;
        }
        let lang_frontend::type_checking::UnitCallTarget::Declaration(target) = call.target()
        else {
            return None;
        };
        let key = UnitFunctionInstanceKey::for_entry(target);
        let route = self.source_plan.call_site(self.source_token, site)?;
        let worker = self.source_plan.scoped_worker(&key)?;
        let formal = worker.at_argument(ordinal)?.formal;
        let mapping = call.arguments().get(ordinal)?;
        let expected = mapping.parameter_type();
        if route.dispatch_key() != Some(&key)
            || receipt.delivery.formal != formal
            || !route.delegation().is_empty()
            || !self.function_ids.contains_key(&key)
            || call.receiver().is_some()
            || call.aborts()
            || call.borrow_return().is_some()
            || site.source_unit() != self.source_unit
            || argument.source_unit() != self.source_unit
            || (
                mapping.argument_index(),
                mapping.parameter_index(),
                mapping.mode(),
            ) != (ordinal, ordinal, ParameterMode::Value)
            || self.typed.expression_type(argument) != Some(expected)
            || self.typed.types().get(call.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || !matches!(self.typed.types().get(expected),
                Some(UnitTypeKind::Function { move_only: true, parameters, return_type }) if parameters.is_empty()
                && self.typed.types().get(*return_type) == Some(&UnitTypeKind::Builtin(BuiltinType::Unit)))
            || self.owned.call_may_dispatch(site) != Some(true)
            || !self.owned.call_argument_completed(argument)
            || self.typed.expression_falls_through(argument) != Some(true)
        {
            return None;
        }
        let Some(CallableKey::Lambda {
            owner,
            expression: formation,
        }) = self.source_plan.callable(receipt.token)
        else {
            return None;
        };
        if *owner != self.source_token
            || formation.source_unit() != self.source_unit
            || *formation != receipt.delivery.formation
            || self.owned.callable_origin(argument)?.origin()
                != UnitCallableOrigin::Lambda(*formation)
        {
            return None;
        }
        let callable = self.callables.get(formation)?;
        if let Some(source) = receipt.delivery.single_capture {
            use lang_frontend::ownership_checking::UnitClosureCaptureSource;
            let [capture] = callable.captures.as_slice() else {
                return None;
            };
            if source.lambda() != *formation
                || source.source() != UnitClosureCaptureSource::Symbol(capture.symbol)
                || self.concrete(source.ty()) != Some(capture.unit_ty)
                || source.mode() != capture.mode
                || source.effect() != capture.effect
                || capture.borrow_kind.is_some()
            {
                return None;
            }
        }
        Some((receipt.delivery.moved, callable.callable))
    }

    /// Selection does not mint a pack. Recheck the concrete closure and its
    /// exact scalar capture at the existing fresh-pack emission boundary.
    /// There is no provisional relay route.
    pub(super) fn scoped_snapshot_pack_layout(
        &self,
        site: lang_frontend::type_checking::UnitExpressionId,
        ordinal: usize,
        payload: SsaTypeId,
        types: &RefineTypes<'_>,
    ) -> bool {
        use crate::ssa::model::{ClosureCaptureMode, SsaTypeKind};
        let Some(receipt) = self
            .source_plan
            .scoped_site(self.source_token, site)
            .and_then(|scope| scope.at(ordinal))
        else {
            return false;
        };
        let Some(selection) = receipt.delivery.scalar_snapshot else {
            return true;
        };
        let Some(callable) = self.callables.get(&receipt.delivery.formation) else {
            return false;
        };
        let [planned] = callable.captures.as_slice() else {
            return false;
        };
        let Some(SsaTypeKind::ConcreteClosure {
            environment,
            captures,
            ..
        }) = types.ssa_types.get(payload.index())
        else {
            return false;
        };
        let [capture] = captures.as_slice() else {
            return false;
        };
        callable.callable == payload
            && selection.initializer.source_unit() == self.source_unit
            && self.typed.expression_type(selection.initializer) == Some(selection.ty)
            && self.owned.call_may_dispatch(selection.initializer) == Some(true)
            && planned.symbol == selection.root
            && self.concrete(selection.ty) == Some(planned.unit_ty)
            && capture.mode == ClosureCaptureMode::Owned
            && capture.ty == planned.ty
            && types.ssa_types.get(capture.ty.index())
                == Some(&SsaTypeKind::Integer {
                    bits: 32,
                    signed: true,
                })
            && matches!(types.ssa_types.get(environment.index()),
                Some(SsaTypeKind::Aggregate { fields, .. }) if fields.as_slice() == [capture.ty])
    }
}
