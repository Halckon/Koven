//! Admission for an already-checked shared field loan from a concrete generic local owner.

use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::OwnershipBindingKind,
    parser::Expression,
    type_checking::{
        CallableResultSource, IntrinsicTypeConstructor, ParameterMode,
        UnitAggregateProjectionDescriptor, UnitAggregateProjectionReceiver, UnitCallTarget,
        UnitTypeId, UnitTypeKind,
    },
};

use super::{Checker, Owner, RefineBody};

impl Checker<'_, '_> {
    pub(super) fn has_owned_generic_list_field_argument(
        &self,
        call: ExpressionId,
        argument: ExpressionId,
        parameter: UnitTypeId,
        projection: UnitAggregateProjectionDescriptor,
    ) -> bool {
        if matches!(self.inputs.body, RefineBody::Lambda(_))
            || !matches!(
                self.kind(parameter),
                Some(UnitTypeKind::Intrinsic {
                    constructor: IntrinsicTypeConstructor::MutableList,
                    ..
                })
            )
        {
            return false;
        }

        // The caller has matched the argument's Borrow parameter and storage type.
        let typed = self.inputs.typed;
        let call = self.id(call);
        let Some(descriptor) = typed.call(call) else {
            return false;
        };
        if descriptor.expression() != call
            || !matches!(descriptor.target(), UnitCallTarget::Declaration(_))
            || descriptor.receiver().is_some()
            || descriptor.result_source() != CallableResultSource::Owned
        {
            return false;
        }

        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            return false;
        };
        if receiver.source_unit() != self.inputs.source_unit || !self.plain(receiver.expression()) {
            return false;
        }
        let root = self.ungrouped(receiver.expression());
        let root_id = self.id(root);
        let Ok(node) = self.inputs.parsed.ast().expressions().get(root) else {
            return false;
        };
        if !matches!(node.payload(), Expression::Name) || typed.non_null_use(root_id).is_some() {
            return false;
        }
        let Some(symbol) = self.reference(root) else {
            return false;
        };
        let owned = self.inputs.owned;
        if self.parameter_mode(symbol).is_some()
            || (owned.binding_kind(symbol) != Some(OwnershipBindingKind::Owned)
                && owned.formed_owned_locals().binary_search(&symbol).is_err())
        {
            return false;
        }

        let Some(owner_type) = self.owner_type(Owner::Expression(root), ParameterMode::Borrow)
        else {
            return false;
        };
        self.expression_type_of(receiver) == Some(owner_type)
            && self
                .class_signature(owner_type)
                .is_some_and(|(_, arguments)| !arguments.is_empty())
            && self.class_field(owner_type, projection.field())
            && self.inputs.has_shared_field_argument(
                call,
                self.id(argument),
                symbol,
                projection.field(),
            )
    }
}
