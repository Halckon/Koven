//! A synchronous Borrow of a direct field of an owning inline parameter.
//! Keep the original owned aggregate and use the ordinary scoped field-loan
//! emitter; the source proof is not permission to extract or retain its field.
use super::Checker;
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::OwnershipBindingKind,
    parser::Expression,
    type_checking::{
        CallableResultSource, ParameterMode, UnitAggregateProjectionDescriptor,
        UnitAggregateProjectionKind, UnitAggregateProjectionReceiver, UnitCallTarget,
        UnitCallableTarget, UnitTypeId,
    },
};

impl Checker<'_, '_> {
    pub(super) fn owned_value_class_field_argument(
        &self,
        call: ExpressionId,
        argument: ExpressionId,
        parameter: UnitTypeId,
        root: UnitSymbolId,
        projection: UnitAggregateProjectionDescriptor,
    ) -> bool {
        let checked = || {
            let inputs = self.inputs;
            let typed = inputs.typed;
            let owned = inputs.owned;
            let call = self.id(call);
            let argument = self.id(argument);
            // Only the actual single owning formal, not an outer capture,
            // local, receiver or a borrowed/partially moved aggregate.
            if inputs.parameters.as_slice() != [root]
                || inputs.modes.as_slice() != [ParameterMode::Value]
                || root.source_unit() != inputs.source_unit
                || inputs.receiver.is_some()
                || inputs.static_self.is_some()
                || !inputs.substitutions.is_empty()
                || owned.binding_kind(root) != Some(OwnershipBindingKind::Owned)
                || projection.expression() != argument
                || projection.kind() != UnitAggregateProjectionKind::Field
                || self.c(projection.ty()) != parameter
                || self.expression_type_of(argument) != Some(parameter)
            {
                return None;
            }
            let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver()
            else {
                return None;
            };
            let nodes = inputs.parsed.ast().expressions();
            if receiver.source_unit() != inputs.source_unit
                || !matches!(
                    nodes.get(receiver.expression()).ok()?.payload(),
                    Expression::Name
                )
                || self.reference(receiver.expression()) != Some(root)
                || typed.non_null_use(receiver).is_some()
            {
                return None;
            }
            let owner_ty = self.symbol_type(root)?;
            let (owner, args) = self.value_signature(owner_ty)?;
            let [field] = owner.fields() else {
                return None;
            };
            let (payload, payload_args) = self.class_signature(parameter)?;
            if !args.is_empty()
                || !owner.type_parameters().is_empty()
                || !payload_args.is_empty()
                || !payload.type_parameters().is_empty()
                || owner.ty() != owner_ty
                || payload.ty() != parameter
                || field.symbol().source_unit() != owner.symbol().source_unit()
                || !self.move_value_class(owner_ty)
                || self.expression_type_of(receiver) != Some(owner_ty)
                || field.symbol() != projection.field()
                || self.c(field.ty()) != parameter
            {
                return None;
            }

            // The actual ordinary call must lend this exact field to one
            // concrete Borrow formal, not promise a borrowed/carrier result.
            let descriptor = typed.call(call)?;
            let UnitCallTarget::Declaration(target) = descriptor.target() else {
                return None;
            };
            let declaration = inputs
                .names
                .names()
                .index()
                .declarations()
                .get(target.index())?;
            let signature = typed.signatures().declaration(target)?.callable()?;
            let [formal] = signature.parameters() else {
                return None;
            };
            let [mapping] = descriptor.arguments() else {
                return None;
            };
            let Expression::Call {
                callee,
                arguments,
                type_arguments,
                ..
            } = nodes.get(call.expression()).ok()?.payload()
            else {
                return None;
            };
            let [actual] = arguments.as_slice() else {
                return None;
            };
            if declaration.id() != target
                || declaration.kind() != SymbolKind::Function
                || signature.target() != UnitCallableTarget::Declaration(target)
                || signature.receiver().is_some()
                || !signature.type_parameters().is_empty()
                || signature.result_source() != CallableResultSource::Owned
                || signature.return_type() != descriptor.return_type()
                || !self.unit(signature.return_type())
                || formal.mode() != ParameterMode::Borrow
                || self.c(formal.ty()) != parameter
                || formal
                    .symbol()
                    .is_none_or(|symbol| symbol.source_unit() != declaration.source_unit())
                || descriptor.expression() != call
                || descriptor.receiver().is_some()
                || descriptor.aborts()
                || descriptor.result_source() != CallableResultSource::Owned
                || !descriptor.instance().type_arguments().is_empty()
                || !type_arguments.is_empty()
                || !matches!(nodes.get(*callee).ok()?.payload(), Expression::Name)
                || actual.named_prefix.is_some()
                || actual.mode_marker.is_some()
                || self.id(actual.value) != argument
                || mapping.argument_index() != 0
                || mapping.parameter_index() != 0
                || mapping.mode() != ParameterMode::Borrow
                || self.c(mapping.parameter_type()) != parameter
                || mapping.crosses_thread()
                || typed.expression_falls_through(call) != Some(true)
                || typed.expression_falls_through(argument) != Some(true)
                || !owned.call_site_was_entered(call)
                || owned.call_may_dispatch(call) != Some(true)
                || !owned.call_argument_completed(argument)
            {
                return None;
            }
            let site = inputs.source_plan.call_site(inputs.source_token, call)?;
            let key = site.dispatch_key()?;
            if !site.delegation().is_empty()
                || key.is_specialized()
                || key.target() != UnitCallableTarget::Declaration(target)
                || !inputs.function_ids.contains_key(key)
            {
                return None;
            }
            inputs
                .has_shared_field_argument(call, argument, root, field.symbol())
                .then_some(())
        };
        checked().is_some()
    }
}
