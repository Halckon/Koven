//! Bounded internal call specialization for a checked owned callable prefix.
//! A concrete callable never joins the opposite arm's nominal environment.
use super::*;
use lang_frontend::type_checking::BuiltinType;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ssa) struct PendingOwnedArm {
    formation: UnitExpressionId,
    key: UnitFunctionInstanceKey,
}

impl PendingOwnedArm {
    pub(in crate::ssa) const fn formation(&self) -> UnitExpressionId {
        self.formation
    }

    pub(in crate::ssa) const fn key(&self) -> &UnitFunctionInstanceKey {
        &self.key
    }
}

impl UnitCallablePlan {
    /// Separate from a generic joined call route, and keyed by the checked caller instance.
    pub(in crate::ssa) fn pending_owned_arms(
        &self,
        caller: SourceToken,
        call: UnitExpressionId,
    ) -> Option<&[PendingOwnedArm; 2]> {
        self.pending_owned.get(&caller)?.get(&call)
    }

    pub(in crate::ssa) fn has_pending_owned_calls(&self, caller: SourceToken) -> bool {
        self.pending_owned
            .get(&caller)
            .is_some_and(|calls| !calls.is_empty())
    }

    /// Only keys produced and reserved by an exact private prefix permit Value callable ABI.
    pub(in crate::ssa) fn is_pending_owned_instance(&self, key: &UnitFunctionInstanceKey) -> bool {
        self.pending_owned_instances.contains(key)
    }
}

impl CallablePlanner<'_> {
    pub(super) fn plan_pending_owned(
        &mut self,
        caller: SourceToken,
        substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
        call: &UnitCallDescriptor,
        resolved: &ResolvedUnitCallInstance,
        pending: &mut BTreeSet<UnitFunctionInstanceKey>,
        span: Span,
    ) -> Result<Option<()>, LoweringError> {
        let Some(receipt) = self.owned.pending_owned_callable_at(call.expression()) else {
            return Ok(None);
        };
        let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
        let (site, split, first, scalar, early) = receipt.points();
        let target = UnitCallableTarget::Declaration(receipt.target());
        if site != call.expression()
            || call.target() != UnitCallTarget::Declaration(receipt.target())
            || resolved.key() != &UnitFunctionInstanceKey::for_entry(receipt.target())
            || !resolved.delegation().is_empty()
            || call.receiver().is_some()
            || call.borrow_return().is_some()
            || call.aborts()
            || self.owned.call_may_dispatch(site) != Some(true)
            || !self.owned.call_argument_completed(first)
            || !self.owned.call_argument_completed(scalar)
            || [split, first, scalar, early]
                .iter()
                .any(|point| point.source_unit() != site.source_unit())
            || self.plan.call_site(caller, site).is_some()
        {
            return Err(missing());
        }
        let parsed = self
            .parsed
            .get(site.source_unit().index())
            .ok_or_else(missing)?;
        let Expression::Call { arguments, .. } = parsed
            .ast()
            .expressions()
            .get(site.expression())
            .map_err(|_| missing())?
            .payload()
        else {
            return Err(missing());
        };
        let [arg0, arg1] = arguments.as_slice() else {
            return Err(missing());
        };
        if [arg0.value, arg1.value] != [first.expression(), scalar.expression()] {
            return Err(missing());
        }
        let signature = unit_callable_signature(self.typed, target).ok_or_else(missing)?;
        let [formal, integer] = signature.parameters() else {
            return Err(missing());
        };
        let [a, b] = call.arguments() else {
            return Err(missing());
        };
        if (a.argument_index(), a.parameter_index(), a.mode()) != (0, 0, ParameterMode::Value)
            || (b.argument_index(), b.parameter_index(), b.mode()) != (1, 1, ParameterMode::Borrow)
            || formal.mode() != ParameterMode::Value
            || integer.mode() != ParameterMode::Borrow
            || a.parameter_type() != formal.ty()
            || b.parameter_type() != integer.ty()
            || self.typed.types().get(integer.ty())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            || self.typed.types().get(signature.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || !matches!(self.typed.types().get(formal.ty()),
                Some(UnitTypeKind::Function { move_only: true, parameters, return_type })
                    if parameters.is_empty() && self.typed.types().get(*return_type) == Some(&UnitTypeKind::Builtin(BuiltinType::Unit)))
        {
            return Err(missing());
        }

        let formal_ty = formal.ty();
        let [left, right] = receipt.arms();
        if left.0 == right.0 || left.1 == right.1 {
            return Err(missing());
        }
        let mut arms = Vec::with_capacity(2);
        for (formation, backing) in [left, right] {
            {
                let mut captures = self.owned.captures_of(formation);
                let capture = captures.next().ok_or_else(missing)?;
                if formation.source_unit() != site.source_unit()
                    || backing.source_unit() != site.source_unit()
                    || self.typed.expression_type(formation) != Some(formal_ty)
                    || !matches!(self.owned.callable_origin(formation).map(|f| f.origin()),
                    Some(UnitCallableOrigin::Lambda(actual)) if actual == formation)
                    || captures.next().is_some()
                    || capture.mode()
                        != lang_frontend::ownership_checking::ClosureCaptureMode::Owned
                    || capture.effect()
                        != lang_frontend::ownership_checking::ClosureCaptureEffect::Move
                    || capture.borrow_kind().is_some()
                    || capture.source()
                        != lang_frontend::ownership_checking::UnitClosureCaptureSource::Symbol(
                            backing,
                        )
                {
                    return Err(missing());
                }
            }
            let formation_span = parsed
                .ast()
                .expressions()
                .get(formation.expression())
                .map_err(|_| missing())?
                .span();
            let token = self
                .origin(caller, substitutions, formation, pending, formation_span)?
                .ok_or_else(missing)?;
            if !matches!(self.plan.callable(token), Some(CallableKey::Lambda { owner, expression })
                if *owner == caller && *expression == formation)
            {
                return Err(missing());
            }
            let mut key = resolved.key().clone();
            key.callable_arguments.push((0, token));
            arms.push(PendingOwnedArm { formation, key });
        }
        let [left, right]: [PendingOwnedArm; 2] = arms.try_into().map_err(|_| missing())?;
        if left.key == right.key {
            return Err(missing());
        }
        let arms = [left, right];
        if let Some(existing) = self.plan.pending_owned_arms(caller, site) {
            if existing != &arms {
                return Err(lowering_error(LoweringErrorKind::InvalidModel, span));
            }
            return Ok(Some(()));
        }
        for arm in &arms {
            self.plan.reserve_source(&arm.key, span)?;
            self.plan.pending_owned_instances.insert(arm.key.clone());
            pending.insert(arm.key.clone());
        }
        self.plan
            .pending_owned
            .entry(caller)
            .or_default()
            .insert(site, arms);
        Ok(Some(()))
    }
}
