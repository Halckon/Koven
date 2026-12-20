//! Subset rules for class construction, field reads and `!!`; they mirror the builder.
mod box_storage;
mod direct_field;
mod mixed_constructor_exit;
mod temporary_field;
mod terminated_construction;

use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{
        ConstructionRootKind, NonNullAssertionTransferKind, OwnershipBindingKind,
    },
    parser::Expression,
    type_checking::{
        Copyability, NullableWhenSubjectCategory, ParameterMode, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitConstructionTarget, UnitTypeId, UnitTypeKind,
    },
};

use super::{Checker, receiver::Owner};

mod field_conflicts;

impl Checker<'_, '_> {
    pub(super) fn view_inner_seen(
        &self,
        ty: UnitTypeId,
        active: &mut BTreeSet<UnitTypeId>,
    ) -> bool {
        self.string(ty)
            || self.class_seen(ty, active)
            || self.move_value_class_seen(ty, active)
            || self.container_element_seen(ty, active).is_some()
            || self.map_kv_seen(ty, active).is_some()
            || self.box_payload_seen(ty, active).is_some()
            || self.rc_payload_seen(ty, active).is_some()
    }

    pub(super) fn class_seen(&self, ty: UnitTypeId, active: &mut BTreeSet<UnitTypeId>) -> bool {
        let Some(fields) = self.class_fields(ty) else {
            return false;
        };
        if !active.insert(ty) {
            return false;
        }
        let nongeneric = matches!(
            self.kind(ty),
            Some(UnitTypeKind::Nominal { arguments, .. }) if arguments.is_empty()
        );
        let ok = fields.iter().all(|field| {
            // A direct nullable self field stores the class handle, not an inline payload.
            // The class signature has already resolved the field's concrete type.
            (nongeneric
                && matches!(self.kind(*field), Some(UnitTypeKind::Nullable(inner)) if *inner == ty))
                || self.storage_type_seen(*field, active)
        });
        active.remove(&ty);
        ok
    }

    pub(super) fn class_has_non_scalar_field(&self, ty: UnitTypeId) -> bool {
        self.class(ty)
            && self.class_fields(ty).is_some_and(|fields| {
                fields
                    .iter()
                    .any(|field| !(self.scalar(*field) || self.string(*field)))
            })
    }

    pub(super) fn class_has_deinit(&self, ty: UnitTypeId) -> bool {
        self.class_signature(ty)
            .is_some_and(|(nominal, _)| nominal.deinit().is_some())
    }

    pub(super) fn push_demand(
        &self,
        ty: UnitTypeId,
        seen: &mut BTreeSet<UnitTypeId>,
        ordered: &mut Vec<UnitTypeId>,
    ) {
        if !(self.unit(ty) || self.storage_type(ty)) || !seen.insert(ty) {
            return;
        }
        if let Some(element) = self.container_element(ty) {
            self.push_demand(element, seen, ordered);
        }
        if let Some(element) = self.range_view_element(ty) {
            self.push_demand(element, seen, ordered);
        }
        if let Some((key, value)) = self.map_kv(ty) {
            self.push_demand(key, seen, ordered);
            self.push_demand(value, seen, ordered);
        }
        if let Some(payload) = self.box_payload(ty) {
            self.push_demand(payload, seen, ordered);
        }
        if let Some(payload) = self.rc_payload(ty) {
            self.push_demand(payload, seen, ordered);
        }
        if self.class(ty)
            && let Some(fields) = self.class_fields(ty)
        {
            for field in fields {
                self.push_demand(field, seen, ordered);
            }
        }
        if (self.value_class(ty) || self.move_value_class(ty))
            && let Some(fields) = self.value_fields(ty)
        {
            for field in fields {
                self.push_demand(field, seen, ordered);
            }
        }
        let boxed_enum = self.box_enum_type(ty);
        if (boxed_enum || self.enum_type(ty))
            && let Some(cases) = self.enum_payload_types(ty)
        {
            for payload in cases.into_iter().flatten() {
                // Preserve the previous scalar demand order for Copyable enums.
                if boxed_enum || !self.scalar(payload) {
                    self.push_demand(payload, seen, ordered);
                }
            }
        }
        if let Some(UnitTypeKind::Nullable(inner)) = self.kind(ty) {
            self.push_demand(*inner, seen, ordered);
        }
        ordered.push(ty);
    }

    pub(super) fn storage_type_seen(
        &self,
        ty: UnitTypeId,
        active: &mut BTreeSet<UnitTypeId>,
    ) -> bool {
        match self.kind(ty) {
            Some(UnitTypeKind::Builtin(
                lang_frontend::type_checking::BuiltinType::String
                | lang_frontend::type_checking::BuiltinType::Char
                | lang_frontend::type_checking::BuiltinType::Float
                | lang_frontend::type_checking::BuiltinType::Double,
            )) => true,
            Some(UnitTypeKind::Nullable(inner)) => {
                self.nothing(*inner)
                    || self.unit(*inner)
                    || self.nullable_scalar_inner(*inner)
                    || self.enum_type(*inner)
                    || self.range_type(*inner)
                    || self.value_class_seen(*inner, active)
                    || self.view_inner_seen(*inner, active)
            }
            _ => {
                self.scalar(ty)
                    || self.range_type(ty)
                    || self.class_seen(ty, active)
                    || self.enum_type(ty)
                    || self.box_enum_type_seen(ty, active)
                    || self.box_payload_seen(ty, active).is_some()
                    || self.rc_payload_seen(ty, active).is_some()
                    || self.value_class_seen(ty, active)
                    || self.move_value_class_seen(ty, active)
                    || self.object_type(ty)
                    || self.container_element_seen(ty, active).is_some()
                    || self.range_view_element_seen(ty, active).is_some()
                    || self.map_kv_seen(ty, active).is_some()
                    || self.thread_type_seen(ty, active)
                    || self.channel_endpoint_type_seen(ty, active)
                    // SPEC-0927：宿主 socket token，只在授权标准源中出现。
                    || matches!(
                        self.kind(ty),
                        Some(UnitTypeKind::Intrinsic {
                            constructor:
                                lang_frontend::type_checking::IntrinsicTypeConstructor::NetHandle,
                            ..
                        })
                    )
            }
        }
    }

    /// `T?` whose payload is a supported storage type.
    pub(super) fn nullable_storage(&self, ty: UnitTypeId) -> bool {
        matches!(self.kind(ty), Some(UnitTypeKind::Nullable(inner)) if self.storage_type(*inner))
    }

    /// A plain-class construction with a complete root or a proven terminating prefix.
    pub(super) fn construction(&mut self, expression: ExpressionId) -> bool {
        if self.terminated_construction(expression) {
            return true;
        }
        let id = self.id(expression);
        let typed = self.inputs.typed;
        let Some(descriptor) = typed
            .construction(id)
            .filter(|descriptor| descriptor.expression() == id)
            .cloned()
        else {
            return false;
        };
        let result = self.c(descriptor.result_type());
        let UnitConstructionTarget::Nominal(declaration) = descriptor.target() else {
            return false;
        };
        let (Some((nominal, type_arguments)), Some(fields)) =
            (self.class_signature(result), self.class_fields(result))
        else {
            return false;
        };
        let instance_arguments: Vec<_> = descriptor
            .instance()
            .type_arguments()
            .iter()
            .map(|ty| self.c(*ty))
            .collect();
        let nominal_fields: Vec<_> = nominal
            .fields()
            .iter()
            .map(|field| field.symbol())
            .collect();
        if !type_arguments.is_empty()
            || self.class_has_non_scalar_field(result)
            || self.class_has_deinit(result)
        {
            self.migrated = true;
        }
        let Some(plan) = self.inputs.unique_construction_plan(id) else {
            return false;
        };
        let identity = matches!(
            self.kind(result),
            Some(UnitTypeKind::Nominal { declaration: own, .. }) if *own == declaration
        ) && self.class(result)
            && self.expression_type(expression) == Some(result)
            && instance_arguments == type_arguments
            && descriptor.arguments().len() == fields.len()
            && plan.target() == descriptor.target()
            && plan.terminating_operand().is_none()
            && plan.deliveries().len() == fields.len()
            && plan.root_obligation().is_some_and(|root| {
                root.construction() == id
                    && self.c(root.result_type()) == result
                    && root.kind() == ConstructionRootKind::HeapOwner
            });
        if !identity {
            return false;
        }
        let mut arguments = descriptor.arguments().iter().collect::<Vec<_>>();
        arguments.sort_by_key(|argument| argument.evaluation_index());
        let checked_arms = type_arguments.is_empty()
            && typed.is_resource_type(result) == Some(false)
            && fields.len() == 2
            && fields.iter().all(|ty| {
                self.kind(*ty)
                    == Some(&UnitTypeKind::Builtin(
                        lang_frontend::type_checking::BuiltinType::Int,
                    ))
            })
            && matches!(arguments.as_slice(), [prefix, last]
                if self.checked_constructor_arms_route(plan, prefix.argument(), last.argument()));
        let supported = arguments
            .into_iter()
            .zip(plan.deliveries().to_vec())
            .enumerate()
            .all(|(index, (argument, delivery))| {
                let value = argument.argument();
                let parameter = self.c(argument.parameter_type());
                argument.evaluation_index() == index
                    && value.source_unit() == self.inputs.source_unit
                    && fields.get(argument.parameter_index()) == Some(&parameter)
                    && nominal_fields.get(argument.parameter_index()).copied()
                        == argument.parameter_symbol()
                    && delivery.construction() == id
                    && delivery.argument() == value
                    && delivery.parameter_index() == argument.parameter_index()
                    && delivery.evaluation_index() == index
                    && self.adaptable(value.expression(), parameter)
                    && self.expression(value.expression())
            });
        self.migrated |= supported && checked_arms;
        supported
    }

    /// The value's type is the parameter type or its frontend-approved nullable wrap.
    pub(super) fn adaptable(&self, value: ExpressionId, expected: UnitTypeId) -> bool {
        self.expression_type(value).is_some_and(|actual| {
            actual == expected
                || matches!(self.kind(expected), Some(UnitTypeKind::Nullable(inner)) if *inner == actual)
        })
    }

    /// A Copyable field read from a class owner: a narrowed name through its proof
    /// view, a known local, a Borrow/Inout parameter or the current receiver.
    pub(super) fn projection(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        if let Some(receiver) = self.inputs.non_completing_projection_receiver(id) {
            if let Some(ok) = self.non_dispatching_factory_projection(expression, receiver) {
                return ok;
            }
            return self.expression(receiver);
        }
        let typed = self.inputs.typed;
        let Some(projection) = typed.aggregate_projection(id) else {
            return false;
        };
        if let Some((owner, field, address, intermediate)) = self.inputs.indexed_copy_field(id) {
            let receiver = address.receiver().expression();
            let index = address.index().expression();
            let Some(container) = self.expression_type(receiver) else {
                return false;
            };
            let element = self.c(address.element_type());
            let parent = intermediate.map_or(element, |field| self.c(field.ty()));
            let admitted = field == projection
                && intermediate.is_none_or(|field| self.class_field(element, field.field()))
                && self.class_field(parent, field.field())
                && self.container_element(container) == Some(element)
                && self.named_container_owner(receiver, container, false) == Some(owner)
                && self.is_int_index(index)
                && self.expression(index);
            self.migrated |= admitted;
            return admitted;
        }
        if projection.kind() != UnitAggregateProjectionKind::Field
            || self.expression_type_of(id) != Some(self.c(projection.ty()))
            || !self.storage_type(self.c(projection.ty()))
            || self.copyability_of(self.c(projection.ty())) != Copyability::Copyable
        {
            return false;
        }
        let owner = match projection.receiver() {
            UnitAggregateProjectionReceiver::Expression(receiver)
                if typed
                    .rc_operation(self.id(self.ungrouped(receiver.expression())))
                    .is_some() =>
            {
                // `rc.value.f`: the payload is read through its place (SPEC-0359).
                if receiver.source_unit() != self.inputs.source_unit {
                    return false;
                }
                self.rc_value_owner(receiver.expression())
            }
            UnitAggregateProjectionReceiver::Expression(receiver) => {
                if receiver.source_unit() != self.inputs.source_unit {
                    return false;
                }
                let receiver_expression = receiver.expression();
                if typed
                    .aggregate_projection(self.id(self.ungrouped(receiver_expression)))
                    .is_some()
                {
                    let Some(owner) = self.field_loan_receiver(receiver_expression, true) else {
                        return false;
                    };
                    if !self.class_field(owner, projection.field()) {
                        return false;
                    }
                    self.migrated = true;
                    return true;
                }
                let constructor = self.ungrouped(receiver_expression);
                if typed.construction(self.id(constructor)).is_some()
                    || self.owned_factory_result(constructor)
                {
                    return self.temporary_field_read(
                        receiver_expression,
                        constructor,
                        projection.field(),
                    );
                }
                if !self.plain(receiver_expression) {
                    return false;
                }
                // Transparent groups around the narrowed name keep the same proof.
                let root = self.ungrouped(receiver_expression);
                let use_fact = typed
                    .non_null_use(receiver)
                    .or_else(|| typed.non_null_use(self.id(root)));
                match use_fact {
                    // A smart-cast receiver is read through the condition's proof view.
                    Some(fact) => {
                        let named = self
                            .inputs
                            .parsed
                            .ast()
                            .expressions()
                            .get(root)
                            .is_ok_and(|node| matches!(node.payload(), Expression::Name));
                        (named
                            && self.reference(root) == Some(fact.symbol())
                            && self.known.contains(&fact.symbol())
                            && self.view_symbols.contains(&fact.symbol()))
                        .then(|| self.c(fact.narrowed_type()))
                    }
                    None => self.owner_type(
                        Owner::Expression(receiver_expression),
                        ParameterMode::Borrow,
                    ),
                }
            }
            UnitAggregateProjectionReceiver::This(declaration) => {
                self.owner_type(Owner::This(declaration), ParameterMode::Borrow)
            }
        };
        let Some(owner) = owner.filter(|owner| self.class_field(*owner, projection.field())) else {
            return false;
        };
        self.note_when_field_read(projection.receiver(), owner);
        if self
            .class_signature(owner)
            .is_some_and(|(_, arguments)| !arguments.is_empty())
            || self.class_has_non_scalar_field(owner)
            || !self.scalar(self.c(projection.ty()))
            || self.direct_borrowed_scalar_field(
                expression,
                projection.receiver(),
                owner,
                self.c(projection.ty()),
            )
        {
            self.migrated = true;
        }
        true
    }

    pub(super) fn class_field(
        &self,
        owner: lang_frontend::type_checking::UnitTypeId,
        field: lang_frontend::name_resolution::UnitSymbolId,
    ) -> bool {
        self.class(owner)
            && self.class_signature(owner).is_some_and(|(nominal, _)| {
                nominal
                    .fields()
                    .iter()
                    .any(|candidate| candidate.symbol() == field)
            })
    }

    /// `operand!!` consuming a MoveOnly nullable owner or unwrapping a Copyable nullable:
    /// a (grouped) named root or a temporary call, index, or `if` result.
    pub(super) fn non_null_assertion(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let Some(descriptor) = self.inputs.typed.non_null_assertion(id) else {
            return false;
        };
        let operand = descriptor.operand();
        let inner = self.c(descriptor.inner_type());
        let nullable = self.c(descriptor.nullable_type());
        self.note_nullable(nullable);
        if self.nothing(inner) {
            let source = operand.source_unit() == self.inputs.source_unit
                && crate::ssa::lowering_support::is_null_only(self.inputs.typed, nullable)
                && (self.inputs.typed.expression_falls_through(operand) == Some(false)
                    || self
                        .inputs
                        .owned
                        .non_null_assertion(id)
                        .is_some_and(|plan| plan.descriptor() == &descriptor));
            self.migrated |= source;
            return source && self.expression(operand.expression());
        }
        let Some(plan) = self.inputs.owned.non_null_assertion(id) else {
            return false;
        };
        let transfer_ok = (plan.non_null_transfer() == NonNullAssertionTransferKind::Consume
            && self.view_inner(inner))
            || (plan.non_null_transfer() == NonNullAssertionTransferKind::Copy
                && self.copyability_of(inner) == Copyability::Copyable
                && self.storage_type(inner));
        let shape = plan.descriptor() == &descriptor
            && operand.source_unit() == self.inputs.source_unit
            && transfer_ok
            && matches!(
                self.kind(self.c(descriptor.nullable_type())),
                Some(UnitTypeKind::Nullable(nullable_inner)) if *nullable_inner == inner
            )
            && self.expression_type(expression) == Some(inner);
        if !shape {
            return false;
        }
        let operand = operand.expression();
        let root = self.ungrouped(operand);
        let Ok(node) = self.inputs.parsed.ast().expressions().get(root) else {
            return false;
        };
        let source = match node.payload() {
            Expression::Name => {
                (plan.non_null_transfer() == NonNullAssertionTransferKind::Copy
                    || descriptor.source_category() == NullableWhenSubjectCategory::OwnedRoot)
                    && self.inputs.typed.non_null_use(self.id(root)).is_none()
            }
            // Temporaries, including branch results whose other branches leave the
            // enclosing call, loop or function before the assertion.
            Expression::Call { .. }
            | Expression::If { .. }
            | Expression::When { .. }
            | Expression::Index { .. } => {
                descriptor.source_category() == NullableWhenSubjectCategory::Temporary
            }
            Expression::Member { .. } => {
                plan.non_null_transfer() == NonNullAssertionTransferKind::Copy
            }
            _ => false,
        };
        self.migrated |= source && matches!(node.payload(), Expression::Member { .. });
        source && self.expression(operand)
    }

    /// The mode of a parameter of this function (or a thunk capture); `None` for locals.
    pub(super) fn parameter_mode(
        &self,
        symbol: lang_frontend::name_resolution::UnitSymbolId,
    ) -> Option<ParameterMode> {
        if self.for_borrowed.contains(&symbol) {
            return Some(ParameterMode::Borrow);
        }
        if let crate::ssa::refine::RefineBody::Lambda(thunk) = &self.inputs.body
            && let Some(capture) = thunk
                .captures
                .iter()
                .find(|capture| capture.symbol == symbol)
        {
            return Some(
                if thunk.direct_capture_call.is_some()
                    && capture.borrow_kind
                        == Some(lang_frontend::ownership_checking::LoanKind::Exclusive)
                {
                    ParameterMode::Inout
                } else {
                    ParameterMode::Borrow
                },
            );
        }
        let index = self
            .inputs
            .parameters
            .iter()
            .position(|parameter| *parameter == symbol)?;
        self.inputs.modes.get(index).copied()
    }

    /// `&x` for an `Inout` parameter: a known local with supported storage, or an `Inout`
    /// parameter passed on, whose exclusive loan the ownership facts publish.
    pub(super) fn inout_argument(
        &mut self,
        call: ExpressionId,
        value: ExpressionId,
        parameter: UnitTypeId,
    ) -> bool {
        self.migrated = true;
        if let Some(element) =
            self.inputs
                .inout_array_element_argument(self.id(call), value, parameter)
        {
            return self.named_container_binding(element.receiver, element.container)
                == Some(element.owner)
                && self.is_int_index(element.index)
                && self.expression(element.index);
        }
        if let Some(field) = self.inputs.inout_field(self.id(call), value, parameter) {
            return self.known.contains(&field.owner)
                && self.parameter_mode(field.owner).is_none()
                && self.class_field(field.owner_ty, field.field)
                && self.storage_type(field.target);
        }
        let Some(symbol) = self.direct_place_symbol(value) else {
            return false;
        };
        let (call, value_id) = (self.id(call), self.id(value));
        let typed = self.inputs.typed;
        self.known.contains(&symbol)
            && matches!(
                self.parameter_mode(symbol),
                None | Some(ParameterMode::Inout)
            )
            && typed.non_null_use(value_id).is_none()
            && self.symbol_type(symbol).is_some_and(|ty| {
                self.storage_type(ty) && self.expression_type_of(value_id) == Some(ty)
            })
            && (self.inputs.owned.loans().iter().any(|loan| {
                loan.call() == call
                    && loan.argument() == value_id
                    && loan.kind() == lang_frontend::ownership_checking::LoanKind::Exclusive
                    && matches!(loan.target(), lang_frontend::ownership_checking::UnitLoanTarget::Place(place)
                        if place.is_root() && place.root() == symbol)
            }) || self.inputs.owned.receiver_fact(call).is_some_and(|fact| {
                fact.source()
                    == lang_frontend::type_checking::UnitCallReceiverOrigin::Expression(value_id)
                    && fact.kind()
                        == lang_frontend::ownership_checking::UnitReceiverOwnershipKind::ExclusiveLoan
                    && matches!(fact.target(), lang_frontend::ownership_checking::UnitReceiverOwnershipTarget::Place(place)
                        if place.is_root() && place.root() == symbol)
            }))
    }

    pub(super) fn direct_place_symbol(
        &self,
        mut expression: ExpressionId,
    ) -> Option<lang_frontend::name_resolution::UnitSymbolId> {
        loop {
            let node = self
                .inputs
                .parsed
                .ast()
                .expressions()
                .get(expression)
                .ok()?;
            match node.payload() {
                Expression::This if self.inputs.receiver.is_some() => return None,
                Expression::Name | Expression::This => return self.reference(expression),
                Expression::Group { expression: inner } => expression = *inner,
                _ => return None,
            }
        }
    }

    /// Root `replace(&local, value)`, direct field `replace(&holder.field, value)`, and
    /// `swap(&left, &right)` on local bindings.
    pub(super) fn ownership_primitive(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let Some(primitive) = self.inputs.typed.ownership_primitive(id) else {
            return false;
        };
        let Some(call) = self.inputs.typed.call(id) else {
            return false;
        };
        let Ok(node) = self.inputs.parsed.ast().expressions().get(expression) else {
            return false;
        };
        let Expression::Call { arguments, .. } = node.payload() else {
            return false;
        };
        if primitive.expression() != id
            || arguments.len() != 2
            || call.arguments().len() != 2
            || call.receiver().is_some()
        {
            return false;
        }
        let call_span = node.span();
        let value_ty = self.c(primitive.value_type());
        self.note_nullable(value_ty);
        if !(self.unit(value_ty) || self.storage_type(value_ty)) {
            return false;
        }
        let modes = match primitive.kind() {
            lang_frontend::type_checking::OwnershipPrimitiveKind::Replace => {
                [ParameterMode::Inout, ParameterMode::Value]
            }
            lang_frontend::type_checking::OwnershipPrimitiveKind::Swap => {
                [ParameterMode::Inout, ParameterMode::Inout]
            }
        };
        for (index, argument) in arguments.iter().enumerate() {
            let Some(mapping) = call
                .arguments()
                .iter()
                .find(|mapping| mapping.argument_index() == index)
            else {
                return false;
            };
            let arg_id = self.id(argument.value);
            if primitive.operands()[index] != arg_id
                || mapping.parameter_index() != index
                || mapping.mode() != modes[index]
                || mapping.parameter_type() != primitive.value_type()
            {
                return false;
            }
        }
        if let Some(operands) = self.inputs.projected_swap(id, arguments) {
            return self.swap_projected(&operands, value_ty);
        }
        if let Some(element) = self.inputs.inout_array_element_replace(id, arguments) {
            let supported = self.named_container_binding(element.receiver, element.container)
                == Some(element.owner)
                && self.is_int_index(element.index)
                && self.expression(element.index)
                && (element.begin.is_none() || self.expression(arguments[1].value));
            self.migrated |= supported;
            return supported;
        }
        if self.inputs.borrowed_replace(id, arguments).is_some() {
            let supported = self.expression(arguments[1].value);
            self.migrated |= supported;
            return supported;
        }
        let projected = self.ungrouped(arguments[0].value);
        let projection = self.inputs.typed.aggregate_projection(self.id(projected));
        if primitive.kind() == lang_frontend::type_checking::OwnershipPrimitiveKind::Replace
            && let Some(projection) = projection
            && projection.kind() == lang_frontend::type_checking::UnitAggregateProjectionKind::Field
        {
            if matches!(
                self.kind(value_ty),
                Some(lang_frontend::type_checking::UnitTypeKind::Nullable(inner))
                    if self.rc_payload(*inner).is_some()
            ) {
                return false;
            }
            if self.inputs.receiver_field_replace(id, arguments).is_some() {
                let supported = self.expression(arguments[1].value);
                self.migrated |= supported;
                return supported;
            }
            let lang_frontend::type_checking::UnitAggregateProjectionReceiver::Expression(receiver) =
                projection.receiver()
            else {
                return false;
            };
            let Some(symbol) = self
                .direct_place_symbol(receiver.expression())
                .filter(|_| receiver.source_unit() == self.inputs.source_unit)
            else {
                return false;
            };
            let Some(owner_ty) = self.symbol_type(symbol) else {
                return false;
            };
            if self.c(projection.ty()) != value_ty
                || !self.known.contains(&symbol)
                || self.callables.contains(&symbol)
                || self.parameter_mode(symbol).is_some()
                || !self.class(owner_ty)
                || !self
                    .class_signature(owner_ty)
                    .is_some_and(|(nominal, args)| {
                        args.is_empty() && nominal.type_parameters().is_empty()
                    })
                || !self.class_field(owner_ty, projection.field())
            {
                return false;
            }
            let arg0_id = self.id(arguments[0].value);
            let mut loans = self
                .inputs
                .owned
                .loans()
                .iter()
                .filter(|loan| loan.call() == id && loan.argument() == arg0_id);
            let Some(fact) = loans.next() else {
                return false;
            };
            if loans.next().is_some()
                || fact.kind() != lang_frontend::ownership_checking::LoanKind::Exclusive
                || fact.end_span() != call_span
                || !matches!(
                    fact.target(),
                    lang_frontend::ownership_checking::UnitLoanTarget::Place(place)
                        if place.root() == symbol
                            && place.fields() == [projection.field()]
                            && place.element().is_none()
                )
            {
                return false;
            }
            if let Some(field_plan) = self.inputs.owned.field_replacement(id) {
                if field_plan.descriptor() != &primitive
                    || field_plan.owner_type() != owner_ty
                    || field_plan.place().root() != symbol
                    || field_plan.place().fields() != [projection.field()]
                    || field_plan.place().element().is_some()
                {
                    return false;
                }
                let Some(delivery) = self
                    .inputs
                    .owned
                    .value_deliveries()
                    .iter()
                    .find(|delivery| {
                        delivery.call() == id && delivery.argument() == primitive.operands()[1]
                    })
                else {
                    return false;
                };
                let expected = match delivery.kind() {
                    lang_frontend::ownership_checking::UnitValueDeliveryKind::Copy => {
                        lang_frontend::ownership_checking::OwnershipPrimitiveValueTransfer::Copy
                    }
                    lang_frontend::ownership_checking::UnitValueDeliveryKind::Move => {
                        lang_frontend::ownership_checking::OwnershipPrimitiveValueTransfer::Move
                    }
                    lang_frontend::ownership_checking::UnitValueDeliveryKind::Temporary => {
                        lang_frontend::ownership_checking::OwnershipPrimitiveValueTransfer::Temporary
                    }
                };
                if field_plan.new_value_transfer() != expected {
                    return false;
                }
            } else if self.inputs.owned.value_deliveries().iter().any(|delivery| {
                delivery.call() == id && delivery.argument() == primitive.operands()[1]
            }) {
                return false;
            }
            if self.field_replace_rhs_conflicts(arguments[1].value, symbol, projection.field())
                || !self.expression(arguments[1].value)
            {
                return false;
            }
            self.migrated = true;
            return true;
        }
        let diverges = arguments.iter().any(|arg| {
            self.expression_type(arg.value)
                .is_some_and(|ty| self.nothing(ty))
        });
        let mut roots = Vec::new();
        for (index, argument) in arguments.iter().enumerate() {
            let arg_id = self.id(argument.value);
            if modes[index] == ParameterMode::Inout {
                let Some(symbol) = self.direct_place_symbol(argument.value) else {
                    return false;
                };
                if !self.known.contains(&symbol)
                    || self.callables.contains(&symbol)
                    || self.parameter_mode(symbol).is_some()
                    || self.inputs.typed.non_null_use(arg_id).is_some()
                    || self.symbol_type(symbol) != Some(value_ty)
                    || self.expression_type_of(arg_id) != Some(value_ty)
                {
                    return false;
                }
                let mut loans = self
                    .inputs
                    .owned
                    .loans()
                    .iter()
                    .filter(|loan| loan.call() == id && loan.argument() == arg_id);
                let Some(fact) = loans.next() else {
                    return false;
                };
                if loans.next().is_some()
                    || fact.kind() != lang_frontend::ownership_checking::LoanKind::Exclusive
                    || fact.end_span() != call_span
                    || !matches!(
                        fact.target(),
                        lang_frontend::ownership_checking::UnitLoanTarget::Place(place)
                            if place.is_root() && place.root() == symbol
                    )
                {
                    return false;
                }
                roots.push(symbol);
            } else if !self.expression(argument.value) {
                return false;
            }
        }
        if !diverges {
            let Some(plan) = self.inputs.owned.ownership_primitive(id) else {
                return false;
            };
            if plan.descriptor() != &primitive
                || plan.places().len() != roots.len()
                || plan
                    .places()
                    .iter()
                    .zip(&roots)
                    .any(|(place, symbol)| !place.is_root() || place.root() != *symbol)
            {
                return false;
            }
            let expected_transfer = match primitive.kind() {
                lang_frontend::type_checking::OwnershipPrimitiveKind::Swap => None,
                lang_frontend::type_checking::OwnershipPrimitiveKind::Replace => {
                    let Some(delivery) =
                        self.inputs
                            .owned
                            .value_deliveries()
                            .iter()
                            .find(|delivery| {
                                delivery.call() == id
                                    && delivery.argument() == primitive.operands()[1]
                            })
                    else {
                        return false;
                    };
                    Some(match delivery.kind() {
                        lang_frontend::ownership_checking::UnitValueDeliveryKind::Copy => {
                            lang_frontend::ownership_checking::OwnershipPrimitiveValueTransfer::Copy
                        }
                        lang_frontend::ownership_checking::UnitValueDeliveryKind::Move => {
                            lang_frontend::ownership_checking::OwnershipPrimitiveValueTransfer::Move
                        }
                        lang_frontend::ownership_checking::UnitValueDeliveryKind::Temporary => {
                            lang_frontend::ownership_checking::OwnershipPrimitiveValueTransfer::Temporary
                        }
                    })
                }
            };
            if plan.new_value_transfer() != expected_transfer {
                return false;
            }
        }
        self.migrated = true;
        true
    }

    fn is_disjoint_sibling_field_borrow(
        &self,
        rhs_span: lang_frontend::source::Span,
        name_expr: ExpressionId,
        outer_field: lang_frontend::name_resolution::UnitSymbolId,
    ) -> bool {
        self.inputs
            .parsed
            .ast()
            .expressions()
            .iter()
            .any(|(call_expr, call_node)| {
                let cspan = call_node.span();
                if rhs_span.source_id() != cspan.source_id()
                    || cspan.start() < rhs_span.start()
                    || cspan.end() > rhs_span.end()
                {
                    return false;
                }
                let Expression::Call { arguments, .. } = call_node.payload() else {
                    return false;
                };
                let call_id = self.id(call_expr);
                arguments.iter().any(|arg| {
                    let projected = self.ungrouped(arg.value);
                    let Some(projection) =
                        self.inputs.typed.aggregate_projection(self.id(projected))
                    else {
                        return false;
                    };
                    let lang_frontend::type_checking::UnitAggregateProjectionReceiver::Expression(
                        receiver,
                    ) = projection.receiver()
                    else {
                        return false;
                    };
                    if receiver.source_unit() != self.inputs.source_unit
                        || self.ungrouped(receiver.expression()) != name_expr
                        || projection.field() == outer_field
                    {
                        return false;
                    }
                    let arg_id = self.id(arg.value);
                    self.inputs.owned.loans().iter().any(|loan| {
                        loan.call() == call_id
                            && (loan.argument() == arg_id || loan.argument() == self.id(projected))
                            && loan.kind() == lang_frontend::ownership_checking::LoanKind::Shared
                    })
                })
            })
    }

    fn is_disjoint_nested_field_replace_receiver(
        &self,
        rhs_span: lang_frontend::source::Span,
        name_expr: ExpressionId,
        owner_symbol: lang_frontend::name_resolution::UnitSymbolId,
        outer_field: lang_frontend::name_resolution::UnitSymbolId,
    ) -> bool {
        self.inputs
            .parsed
            .ast()
            .expressions()
            .iter()
            .any(|(call_expr, call_node)| {
                let cspan = call_node.span();
                if rhs_span.source_id() != cspan.source_id()
                    || cspan.start() < rhs_span.start()
                    || cspan.end() > rhs_span.end()
                {
                    return false;
                }
                let Expression::Call { arguments, .. } = call_node.payload() else {
                    return false;
                };
                let Some(arg0) = arguments.first() else {
                    return false;
                };
                let call_id = self.id(call_expr);
                let Some(plan) = self.inputs.owned.field_replacement(call_id) else {
                    return false;
                };
                let projected = self.ungrouped(arg0.value);
                let Some(projection) = self.inputs.typed.aggregate_projection(self.id(projected))
                else {
                    return false;
                };
                let lang_frontend::type_checking::UnitAggregateProjectionReceiver::Expression(
                    receiver,
                ) = projection.receiver()
                else {
                    return false;
                };
                receiver.source_unit() == self.inputs.source_unit
                    && self.ungrouped(receiver.expression()) == name_expr
                    && plan.place().root() == owner_symbol
                    && projection.field() != outer_field
            })
    }
}
