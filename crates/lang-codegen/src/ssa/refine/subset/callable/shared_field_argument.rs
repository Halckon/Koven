//! Admission for already-checked synchronous shared field arguments.

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{DeclarationId, UnitSymbolId},
    ownership_checking::OwnershipBindingKind,
    parser::Expression,
    type_checking::{
        CallableResultSource, Copyability, IntrinsicTypeConstructor, ParameterMode,
        UnitAggregateProjectionDescriptor, UnitAggregateProjectionReceiver, UnitCallTarget,
        UnitTypeId, UnitTypeKind,
    },
};

use super::{Checker, Owner, RefineBody};

impl Checker<'_, '_> {
    /// Borrow a direct String or String? field from an active Result.Err payload for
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

    /// `owner.f1.f2` 或值类 `owner.f`：自有局部字段里的 MoveOnly 值借给一次同步调用。前端必须已为这条
    /// 精确路径登记共享借用，构造端沿同一路径借用并在调用后归还。
    pub(super) fn nested_local_string_argument(
        &mut self,
        call: ExpressionId,
        argument: ExpressionId,
        parameter: UnitTypeId,
    ) -> bool {
        let leaf = self.ungrouped(argument);
        let typed = self.inputs.typed;
        if matches!(self.inputs.body, RefineBody::Lambda(_))
            || self.copyability_of(parameter) != Copyability::MoveOnly
            || !self.storage_type(parameter)
            || typed
                .call(self.id(call))
                .is_none_or(|call| call.result_source() != CallableResultSource::Owned)
            || self
                .inputs
                .parsed
                .ast()
                .expressions()
                .get(call)
                .is_ok_and(|node| self.span_has_control_transfer_except(node.span(), Some(call)))
        {
            return false;
        }
        let mut fields = Vec::new();
        let mut current = leaf;
        while let Some(projection) = typed.aggregate_projection(self.id(current)) {
            let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver()
            else {
                return false;
            };
            if receiver.source_unit() != self.inputs.source_unit {
                return false;
            }
            fields.push(projection.field());
            current = self.ungrouped(receiver.expression());
        }
        fields.reverse();
        if fields.is_empty() {
            return false;
        }
        let Some(owner) = self.reference(current) else {
            return false;
        };
        // 判空后的 owner 沿视图借用字段，视图是否有效由 `owner_type` 核对。
        let narrowed = typed
            .non_null_use(self.id(current))
            .map(|fact| self.c(fact.narrowed_type()));
        // 单层普通类字段由既有准入负责，这里只补齐自有值类、`own` 形参与多层字段。
        let owned_parameter = self.inputs.owned_parameter(owner);
        let nested = fields.len() > 1
            || owned_parameter
            || narrowed
                .or_else(|| self.symbol_type(owner))
                .is_some_and(|ty| self.move_value_class(ty));
        let admitted = nested
            && (narrowed.is_some() || owned_parameter || self.inputs.holds_owned_local(owner))
            && [argument, leaf].into_iter().any(|operand| {
                self.inputs
                    .has_shared_call_place(self.id(call), self.id(operand), owner, &fields)
            })
            && self.shared_field_read_type(argument, None) == Some(parameter);
        self.migrated |= admitted;
        admitted
    }

    /// `this.f`，写不写出 `this` 都算。
    pub(super) fn receiver_field(&self, projection: UnitAggregateProjectionDescriptor) -> bool {
        match projection.receiver() {
            UnitAggregateProjectionReceiver::This(_) => true,
            UnitAggregateProjectionReceiver::Expression(receiver) => {
                receiver.source_unit() == self.inputs.source_unit
                    && self
                        .inputs
                        .parsed
                        .ast()
                        .expressions()
                        .get(self.ungrouped(receiver.expression()))
                        .is_ok_and(|node| matches!(node.payload(), Expression::This))
            }
        }
    }

    /// 插值片段里的 `String` 字段：具名字段链就地借用，临时父对象则先求值再借用。
    pub(in crate::ssa::refine::subset) fn interpolated_string_field(
        &mut self,
        expression: ExpressionId,
        ty: UnitTypeId,
    ) -> bool {
        if let Some(parent) = self.inputs.field_chain_temporary(expression) {
            let admitted = self.shared_field_read_type(expression, Some(parent)) == Some(ty);
            // 后续片段提前跳转时，父对象与普通插值临时值一样随跳转恰好释放一次。
            if admitted {
                self.interpolation_operands.insert(parent);
            }
            return admitted;
        }
        self.field_loan_receiver(expression, true) == Some(ty)
            || self.interpolated_value_class_string_field(expression, ty)
            || self.shared_field_read_type(expression, None) == Some(ty)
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
                && !self.inputs.holds_owned_local(symbol))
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

    /// True for a `for`-loop element binding (not a `borrow val` binding) or an
    /// explicit parameter of the current lambda thunk over a `MoveOnly` value class.
    pub(super) fn borrowed_move_value_root(
        &self,
        symbol: UnitSymbolId,
        owner_ty: UnitTypeId,
    ) -> bool {
        if !self.move_value_class(owner_ty) {
            return false;
        }
        if self.for_borrowed.contains(&symbol) && !self.borrowed_bindings.contains(&symbol) {
            return true;
        }
        self.parameter_mode(symbol).is_some()
            && matches!(
                &self.inputs.body,
                RefineBody::Lambda(thunk)
                    if thunk.expression.source_unit() == self.inputs.source_unit
                        && self
                            .inputs
                            .parsed
                            .ast()
                            .expressions()
                            .get(thunk.expression.expression())
                            .is_ok_and(|node| matches!(
                                node.payload(),
                                Expression::Lambda { parameters, .. } if !parameters.is_empty()
                            ))
                        && !thunk
                            .captures
                            .iter()
                            .any(|capture| capture.symbol == symbol)
            )
    }

    pub(super) fn allowed_field_loan_name(
        &self,
        ungrouped: ExpressionId,
        owner_ty: UnitTypeId,
        allow_local_root: bool,
    ) -> bool {
        self.reference(ungrouped).is_some_and(|symbol| {
            matches!(
                self.parameter_mode(symbol),
                Some(ParameterMode::Borrow | ParameterMode::Inout)
            ) || self.inputs.typed.non_null_use(self.id(ungrouped)).is_some()
                || (allow_local_root
                    && self.parameter_mode(symbol).is_none()
                    && self.class_signature(owner_ty).is_some())
        })
    }
}
