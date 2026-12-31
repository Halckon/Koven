//! Source-bound field layout for the dormant complete RCB08 plan. No global
//! function-type storage mapping, and no ordinary/default admission.
use super::super::callable_abi::CallableAbi;
use super::*;
use crate::ssa::{
    model::{ClosureCaptureMode, Ownership},
    unit_plan::{UnitCallablePlan, UnitFunctionInstanceKey},
};

impl UnitTypeLowering {
    pub(in crate::ssa::unit_lower) fn intern_direct_field_probe(
        &mut self,
        module: &mut Module,
        typed: &CompilationUnitTypes,
        plan: &UnitCallablePlan,
        abi: &CallableAbi,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(field) = plan.direct_owned_field_probe() else {
            return Ok(());
        };
        let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
        let authored = field.source;
        let nominal = typed
            .signatures()
            .declaration(authored.holder_declaration)
            .and_then(|row| row.nominal())
            .ok_or_else(missing)?;
        let [slot] = nominal.fields() else {
            return Err(missing());
        };
        // The function field's actual typed return is frozen by the same
        // source-qualified invocation. Layout never substitutes Int for it.
        let result = field.return_type;
        if nominal.kind() != NominalKind::Class
            || nominal.has_deinit()
            || !nominal.type_parameters().is_empty()
            || slot.symbol() != authored.field
            || !matches!(typed.types().get(authored.holder_type), Some(UnitTypeKind::Nominal{declaration,arguments}) if *declaration==authored.holder_declaration && arguments.is_empty())
            || !matches!(typed.types().get(slot.ty()), Some(UnitTypeKind::Function{move_only:true,parameters,return_type}) if parameters.is_empty() && *return_type==result)
            || typed.expression_type(authored.formation) != Some(slot.ty())
            || plan.source(field.owner)
                != Some(&UnitFunctionInstanceKey::for_entry(authored.caller))
            || self.type_ids.contains_key(&authored.holder_type)
            || self.type_ids.contains_key(&slot.ty())
            || self.stored_callables().types().contains_key(&slot.ty())
        {
            return Err(missing());
        }
        let callable = abi.token_type(plan, field.callable, span)?;
        let capture = *self.type_ids.get(&field.capture_type).ok_or_else(missing)?;
        let result = *self.type_ids.get(&result).ok_or_else(missing)?;
        let Some(SsaTypeKind::ConcreteClosure {
            signature,
            environment,
            captures,
            ..
        }) = module.type_kind(callable)
        else {
            return Err(missing());
        };
        let [capture_field] = captures.as_slice() else {
            return Err(missing());
        };
        if capture_field.mode != ClosureCaptureMode::Owned
            || capture_field.ty != capture
            || !signature.parameters.is_empty()
            || signature.returns != [result]
            || signature.never_returns
            || !matches!(module.type_kind(*environment), Some(SsaTypeKind::Aggregate{fields,..}) if fields.as_slice()==[capture])
            || module.type_ownership(callable) != Some(Ownership::MoveOnly)
            || module.type_ownership(capture) != Some(Ownership::MoveOnly)
        {
            return Err(missing());
        }

        // Reuse actual nominal owner/field identity allocation; consume only
        // this exact pending one-slot Class, not the Function's UnitTypeId.
        let owner = self.intern_inner(module, typed, authored.holder_type, span)?;
        let Some(PendingOwnerDefinition::Class {
            owner: pending,
            payload_name,
            fields,
            span: source_span,
        }) = self.pending_owners.remove(&authored.holder_type)
        else {
            return Err(missing());
        };
        if owner != pending
            || fields.as_slice() != [(slot.ty(), slot.span())]
            || self
                .field_indices
                .get(&(authored.holder_type, authored.field))
                != Some(&0)
            || !self.pending_owners.is_empty()
        {
            return Err(missing());
        }
        let payload = module
            .add_aggregate_type(payload_name, vec![callable])
            .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, source_span))?;
        module
            .define_heap_owner(owner, payload)
            .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, source_span))?;
        if let Some(origin) = module.type_origin(owner) {
            module.set_type_origin(payload, origin);
        }
        if self.heap_payloads.insert(owner, payload).is_some() {
            return Err(missing());
        }
        if module.type_ownership(owner) != Some(Ownership::MoveOnly)
            || self.type_ids.contains_key(&slot.ty())
            || self.stored_callables().types().contains_key(&slot.ty())
        {
            return Err(missing());
        }
        Ok(())
    }
}
