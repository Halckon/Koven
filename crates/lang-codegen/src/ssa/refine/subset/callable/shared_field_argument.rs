//! Admission for already-checked synchronous shared field arguments.

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{DeclarationId, UnitSymbolId},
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
    /// Borrow a direct String field from an active Result.Err payload for
    /// one synchronous call. Do not extend its lifetime through a return.
    pub(super) fn has_shared_error_field_argument(
        &self,
        call: ExpressionId,
        argument: ExpressionId,
        projection: UnitAggregateProjectionDescriptor,
    ) -> bool {
        let call = self.id(call);
        let Some(descriptor) = self.inputs.typed.call(call) else {
            return false;
        };
        if matches!(self.inputs.body, RefineBody::Lambda(_))
            || descriptor.receiver().is_some()
            || descriptor.arguments().len() != 1
            || descriptor.result_source() != CallableResultSource::Owned
            || !(descriptor.prints_line()
                || matches!(descriptor.target(), UnitCallTarget::Declaration(_)))
        {
            return false;
        }
        let UnitAggregateProjectionReceiver::Expression(parent) = projection.receiver() else {
            return false;
        };
        if parent.source_unit() != self.inputs.source_unit {
            return false;
        }
        let parent = self.id(self.ungrouped(parent.expression()));
        let Some(ty) = self.expression_type_of(parent) else {
            return false;
        };
        let Some(payload) = self.inputs.owned_result_error_display_payload(parent, ty) else {
            return false;
        };
        let UnitAggregateProjectionReceiver::Expression(base) = payload.receiver() else {
            return false;
        };
        let Some(owner) = self.reference(self.ungrouped(base.expression())) else {
            return false;
        };
        [self.id(argument), projection.expression()]
            .into_iter()
            .any(|operand| {
                self.inputs.has_shared_call_place(
                    call,
                    operand,
                    owner,
                    &[payload.field(), projection.field()],
                )
            })
    }

    /// Route a direct field of an imported shared receiver through the existing
    /// projection builder. Only the child is call-scoped.
    pub(super) fn has_imported_field_argument(
        &self,
        call: ExpressionId,
        argument: ExpressionId,
        projection: UnitAggregateProjectionDescriptor,
        heap_field_supported: bool,
    ) -> bool {
        let typed = self.inputs.typed;
        let call = self.id(call);
        let Some(descriptor) = typed.call(call) else {
            return false;
        };
        // PrintLine already requires Borrow String. Only the current class receiver
        // joins this path; named print parameters keep their own lifetime checks.
        let declared = matches!(descriptor.target(), UnitCallTarget::Declaration(_));
        if matches!(self.inputs.body, RefineBody::Lambda(_))
            || descriptor.expression() != call
            || !(declared || (descriptor.prints_line() && heap_field_supported))
            || descriptor.receiver().is_some()
            || descriptor.result_source() != CallableResultSource::Owned
        {
            return false;
        }

        let field = projection.field();
        let has_loan = |root, fields: &[UnitSymbolId]| {
            [self.id(argument), projection.expression()]
                .into_iter()
                .any(|operand| {
                    self.inputs
                        .has_shared_call_place(call, operand, root, fields)
                })
        };
        let shares_this = |declaration: Option<DeclarationId>| {
            self.inputs.receiver.is_some_and(|current| {
                current.mode == ParameterMode::Borrow
                    && declaration.is_none_or(|owner| current.owner == owner)
                    && (heap_field_supported && self.class(current.ty)
                        || self.resource_value_receiver_field(current.ty, projection))
            }) && has_loan(field, &[])
        };
        match projection.receiver() {
            UnitAggregateProjectionReceiver::This(owner) => shares_this(Some(owner)),
            UnitAggregateProjectionReceiver::Expression(receiver)
                if receiver.source_unit() == self.inputs.source_unit =>
            {
                let root = self.ungrouped(receiver.expression());
                let Ok(node) = self.inputs.parsed.ast().expressions().get(root) else {
                    return false;
                };
                match node.payload() {
                    Expression::This => shares_this(None),
                    Expression::Name if declared => self.reference(root).is_some_and(|symbol| {
                        heap_field_supported
                            && self.parameter_mode(symbol) == Some(ParameterMode::Borrow)
                            && self.inputs.parameters.contains(&symbol)
                            && self.inputs.owned.binding_kind(symbol)
                                == Some(OwnershipBindingKind::Shared)
                            && typed.non_null_use(self.id(root)).is_none()
                            && has_loan(symbol, &[field])
                    }),
                    _ => false,
                }
            }
            _ => false,
        }
    }

    fn resource_value_receiver_field(
        &self,
        receiver: UnitTypeId,
        projection: UnitAggregateProjectionDescriptor,
    ) -> bool {
        self.inputs.typed.is_resource_type(receiver) == Some(true)
            && self.move_value_class(receiver)
            && self
                .value_signature(receiver)
                .is_some_and(|(nominal, arguments)| {
                    arguments.is_empty()
                        && nominal.type_parameters().is_empty()
                        && nominal.fields().iter().any(|field| {
                            field.symbol() == projection.field()
                                && self.c(field.ty()) == self.c(projection.ty())
                        })
                })
    }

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
