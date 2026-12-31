//! Subset rules for class construction, field reads and `!!`; they mirror the builder.
mod box_storage;
mod direct_field;
mod inout;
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
            || self.box_enum_type_seen(ty, active)
            || self.container_element_seen(ty, active).is_some()
            || self.map_kv_seen(ty, active).is_some()
            || self.box_payload_seen(ty, active).is_some()
            || self.rc_payload_seen(ty, active).is_some()
    }

    pub(super) fn class_seen(&self, ty: UnitTypeId, active: &mut BTreeSet<UnitTypeId>) -> bool {
        #[cfg(test)]
        if let Some((field, _)) = self.inputs.direct_field()
            && ty == field.source.holder_type
        {
            return self
                .inputs
                .typed
                .expression_type(field.source.formation)
                .is_some_and(|field_type| {
                    self.class_fields(ty)
                        .is_some_and(|fields| fields.as_slice() == [field_type])
                });
        }
        let Some(fields) = self.class_fields(ty) else {
            return false;
        };
        if !active.insert(ty) {
            // class 是固定大小的 handle，经容器或 `?` 回到自身合法；其余字段由外层那次检查。
            return true;
        }
        let nongeneric = matches!(
            self.kind(ty),
            Some(UnitTypeKind::Nominal { arguments, .. }) if arguments.is_empty()
        );
        let ok = fields.iter().all(|field| {
            // A nullable class field stores the heap handle, not an inline payload,
            // so direct or mutual recursion through non-generic `Class?` breaks the layout cycle.
            (nongeneric
                && matches!(
                    self.kind(*field),
                    Some(UnitTypeKind::Nullable(inner))
                        if active.contains(inner)
                            && self
                                .class_signature(*inner)
                                .is_some_and(|(_, arguments)| arguments.is_empty())
                ))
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
                                lang_frontend::type_checking::IntrinsicTypeConstructor::NetHandle
                                    | lang_frontend::type_checking::IntrinsicTypeConstructor::FileHandle,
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
                    && {
                        #[cfg(test)]
                        if let Some((field, _)) = self.inputs.direct_field()
                            && id == field.source.constructor
                        {
                            return index == 0
                                && value == field.source.formation
                                && argument.parameter_symbol() == Some(field.source.field)
                                && self.callable_value_expr(value.expression());
                        }
                        self.delivered(value.expression())
                    }
            });
        self.migrated |= supported
            && (checked_arms
                || (!self.migrated
                    && (self.direct_companion_factory_construction(expression)
                        || self.direct_plain_long_factory_construction(expression, &descriptor))));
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
                let owner = self.rc_value_owner(receiver.expression());
                if owner.is_some_and(|o| self.rc_inline_payload_field(o, projection.field())) {
                    return self.shared_field_read_type(expression, None)
                        == Some(self.c(projection.ty()));
                }
                owner
            }
            UnitAggregateProjectionReceiver::Expression(receiver) => {
                if receiver.source_unit() != self.inputs.source_unit {
                    return false;
                }
                let receiver_expression = receiver.expression();
                // MoveOnly 值类临时值按字段链借用，与多级读取同一路径。
                if typed
                    .aggregate_projection(self.id(self.ungrouped(receiver_expression)))
                    .is_some()
                    || (self.inputs.field_chain_temporary(expression).is_some()
                        && self
                            .expression_type(receiver_expression)
                            .is_some_and(|ty| self.move_value_class(ty)))
                {
                    if let Some(parent) = self.inputs.field_chain_temporary(expression) {
                        // 只读取已登记析构的临时父对象。
                        if self
                            .expression_type(parent.expression())
                            .is_none_or(|ty| self.copyability_of(ty) == Copyability::MoveOnly)
                            && !self
                                .inputs
                                .is_retired_parent(self.ungrouped(parent.expression()))
                        {
                            return false;
                        }
                        // `mk().p.id`：父对象先求值为临时值，读完叶子后析构。
                        let admitted = self.shared_field_read_type(expression, Some(parent))
                            == Some(self.c(projection.ty()));
                        self.migrated |= admitted;
                        return admitted;
                    }
                    // 构造端对整条字段链统一就地借用后按值读取，值类中间层同样适用。
                    let admitted = self
                        .field_loan_receiver(receiver_expression, true)
                        .is_some_and(|owner| self.class_field(owner, projection.field()))
                        || self.shared_field_read_type(expression, None)
                            == Some(self.c(projection.ty()));
                    self.migrated |= admitted;
                    return admitted;
                }
                let constructor = self.ungrouped(receiver_expression);
                if self.inputs.value_element(self.id(constructor)).is_some() {
                    let admitted = self.shared_field_read_type(expression, None)
                        == Some(self.c(projection.ty()));
                    self.migrated |= admitted;
                    return admitted;
                }
                if typed.construction(self.id(constructor)).is_some()
                    || self.owned_call_result(constructor)
                    || (self.inputs.is_joined_value(constructor)
                        && self
                            .expression_type(constructor)
                            .is_some_and(|ty| self.class(ty)))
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
            || self.direct_borrowed_this_int_field(expression).is_some()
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

    /// `operand!!` consumes a MoveOnly nullable owner or copies a nullable payload.
    /// Field and sequential element places permit only a checked copy.
    pub(super) fn non_null_assertion(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let Some(descriptor) = self.inputs.typed.non_null_assertion(id) else {
            return false;
        };
        let operand = descriptor.operand();
        let inner = self.c(descriptor.inner_type());
        let nullable = self.c(descriptor.nullable_type());
        self.note_nullable(nullable);
        if operand.source_unit() != self.inputs.source_unit
            || !matches!(self.kind(nullable), Some(UnitTypeKind::Nullable(actual)) if *actual == inner)
        {
            return false;
        }
        // No payload transfer is planned when evaluation stops inside the operand.
        if self.inputs.typed.expression_falls_through(operand) == Some(false) {
            self.migrated = true;
            return self.expression(operand.expression());
        }
        let Some(plan) = self.inputs.owned.non_null_assertion(id) else {
            return false;
        };
        if plan.descriptor() != &descriptor {
            return false;
        }
        if self.nothing(inner) {
            self.migrated = true;
            return self.expression(operand.expression());
        }
        let copy = plan.non_null_transfer() == NonNullAssertionTransferKind::Copy;
        let transfer_ok = (copy
            && self.copyability_of(inner) == Copyability::Copyable
            && (self.unit(inner) || self.storage_type(inner)))
            || (plan.non_null_transfer() == NonNullAssertionTransferKind::Consume
                && self.view_inner(inner));
        if !transfer_ok || self.expression_type(expression) != Some(inner) {
            return false;
        }
        let operand = operand.expression();
        let root = self.ungrouped(operand);
        let Ok(node) = self.inputs.parsed.ast().expressions().get(root) else {
            return false;
        };
        let category = descriptor.source_category();
        let source = match node.payload() {
            Expression::Name => {
                (copy || category == NullableWhenSubjectCategory::OwnedRoot)
                    && self.inputs.typed.non_null_use(self.id(root)).is_none()
            }
            Expression::Index { .. }
                if category == NullableWhenSubjectCategory::ContainerElement =>
            {
                copy && self.inputs.value_element(self.id(root)).is_some()
                    && self.expression_type(root) == Some(nullable)
            }
            Expression::Call { .. }
            | Expression::If { .. }
            | Expression::When { .. }
            | Expression::Index { .. } => category == NullableWhenSubjectCategory::Temporary,
            Expression::Member { .. } => copy,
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
                if capture.borrow_kind
                    == Some(lang_frontend::ownership_checking::LoanKind::Exclusive)
                {
                    ParameterMode::Inout
                } else {
                    ParameterMode::Borrow
                },
            );
        }
        if self.inputs.lives_in_slot(symbol) {
            return Some(ParameterMode::Inout);
        }
        let index = self
            .inputs
            .parameters
            .iter()
            .position(|parameter| *parameter == symbol)?;
        self.inputs.modes.get(index).copied()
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
        if self.inputs.placed_primitive(id, arguments) {
            return self.placed_primitive(expression, primitive.kind(), arguments, value_ty);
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
