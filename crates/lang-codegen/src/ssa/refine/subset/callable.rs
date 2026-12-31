//! Subset rules for the closure family (SPEC-0364, SPEC-0365, SPEC-0370, ADR-0034):
//! Borrow function parameters are callable views, local callable bindings hold concrete
//! function pointers or closures, and lambda bodies lower as thunks.
mod argument_storage;
mod arguments;
mod capture;
mod conditional_target;
#[cfg(test)]
mod direct_field;
mod direct_unwind;
mod factory_callee;
mod joins;
mod nullable_place;
mod owned_string_print;
mod owned_value_field;
mod projected_map_print;
mod shared_field_argument;
mod stored_function;

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::{ClosureCaptureEffect, ClosureCaptureMode, LoanKind},
    parser::Expression,
    type_checking::{
        Copyability, ParameterMode, UnitAggregateProjectionKind, UnitAggregateProjectionReceiver,
        UnitCallTarget, UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};

use super::{Checker, receiver::Owner};
use crate::ssa::refine::{RefineBody, RefineThunk};

impl Checker<'_, '_> {
    /// A lambda thunk body and its captured environment bindings.
    pub(super) fn thunk_body(&mut self, thunk: &RefineThunk) -> bool {
        self.migrated = true;
        thunk.captures.iter().all(|capture| {
            capture.captured_view
                || capture.callable_view.is_some()
                || (capture.mode == ClosureCaptureMode::Shared
                    && capture.borrow_kind == Some(LoanKind::Shared)
                    && self.inputs.views.get(&capture.ty) == Some(&capture.target))
                || self.storage_type(capture.ty)
        }) && self.statement(thunk.body)
    }

    /// A concrete function type whose callable view target is interned.
    pub(super) fn view_function(&self, ty: UnitTypeId) -> bool {
        matches!(self.kind(ty), Some(UnitTypeKind::Function { .. }))
            && self.inputs.views.contains_key(&ty)
    }
    /// A Borrow parameter of function type: a callable view.
    pub(super) fn view_parameter(&self, symbol: UnitSymbolId) -> bool {
        self.parameter_mode(symbol) == Some(ParameterMode::Borrow)
            && self
                .symbol_type(symbol)
                .is_some_and(|ty| self.view_function(ty))
    }

    /// `f(...)` where `f` names a view parameter or a local callable binding.
    pub(super) fn function_callee(&mut self, call: ExpressionId, values: &[ExpressionId]) -> bool {
        let id = self.id(call);
        let Some(descriptor) = self.inputs.typed.call(id) else {
            return false;
        };
        let Ok(node) = self.inputs.parsed.ast().expressions().get(call) else {
            return false;
        };
        let Expression::Call { callee, .. } = node.payload() else {
            return false;
        };
        let grouped = *callee;
        let callee = self.ungrouped(grouped);
        #[cfg(test)]
        if let Some(supported) = self.direct_field_invoke(id, descriptor, callee, values) {
            return supported;
        }
        let callee_ok = self.lent_stored_function(callee)
            || match self
                .inputs
                .parsed
                .ast()
                .expressions()
                .get(callee)
                .map(|node| node.payload())
            {
                Ok(Expression::Name) => self.reference(callee).is_some_and(|symbol| {
                    self.known.contains(&symbol)
                        && (self.view_parameter(symbol)
                            || self.callables.contains(&symbol)
                            || matches!(&self.inputs.body, RefineBody::Lambda(thunk)
                            if thunk.captures.iter().any(|capture| capture.symbol == symbol
                                && (capture.captured_view || capture.callable_view.is_some()))))
                }),
                Ok(
                    Expression::Lambda { .. }
                    | Expression::CallableReference { receiver: None, .. },
                ) => self.callable_value_expr(callee),
                Ok(Expression::If {
                    condition,
                    else_branch: Some(_),
                    ..
                }) => self.conditional_callable_target(id, callee, *condition, values),
                Ok(Expression::Call { .. }) => self.returned_callable_callee(id, grouped),
                // Other temporary callees lack the frontend cleanup facts a call needs.
                _ => false,
            };
        let supported = descriptor.target() == UnitCallTarget::FunctionValue
            && descriptor.receiver().is_none()
            // A loop jump out of an argument stays on the per-family path unless the scope
            // forms a capturing closure, which lowers only here.
            && (self.scope_requires_refine()
                || !values
                    .iter()
                    .any(|value| self.argument_has_bare_loop_jump(*value)))
            && callee_ok;
        self.has_function_value_call |= supported;
        self.migrated |= supported;
        supported
    }

    /// Whether the argument *is* a bare `break`/`continue`; an `if`/`when` wrapper
    /// lowers as a diverging branch value in the refinement layer.
    fn argument_has_bare_loop_jump(&self, argument: ExpressionId) -> bool {
        let Ok(argument) = self.inputs.parsed.ast().expressions().get(argument) else {
            return true;
        };
        matches!(
            argument.payload(),
            Expression::Break { .. } | Expression::Continue { .. }
        )
    }

    /// The operand of a Borrow function parameter: a view parameter passed on, a local
    /// callable binding lent as a view, or a lambda literal formed and lent at the call.
    pub(super) fn callable_argument(&mut self, value: ExpressionId) -> bool {
        let root = self.ungrouped(value);
        if self.lent_stored_function(root) {
            return true;
        }
        let Ok(node) = self.inputs.parsed.ast().expressions().get(root) else {
            return false;
        };
        let supported = match node.payload() {
            Expression::Name => {
                self.reference(root).is_some_and(|symbol| {
                    self.known.contains(&symbol)
                        && (self.view_parameter(symbol) || self.callables.contains(&symbol))
                }) || self.known_function(root)
            }
            Expression::Lambda { .. } => self.lambda_formation(root),
            _ => self.callable_value_expr(root),
        };
        self.migrated |= supported;
        supported
    }

    pub(super) fn known_function(&self, expression: ExpressionId) -> bool {
        use lang_frontend::{
            name_resolution::{Namespace, UnitReferenceTarget},
            ownership_checking::UnitCallableOrigin,
            type_checking::UnitCallableTarget,
        };
        let root = self.ungrouped(expression);
        let Ok(node) = self.inputs.parsed.ast().expressions().get(root) else {
            return false;
        };
        let span = match node.payload() {
            Expression::Name => node.span(),
            Expression::CallableReference {
                receiver: None,
                name_span,
                ..
            } => *name_span,
            _ => return false,
        };
        let id = self.id(root);
        let Some(fact) = self.inputs.owned.callable_origin(id) else {
            return false;
        };
        let UnitCallableOrigin::KnownFunction(target) = fact.origin() else {
            return false;
        };
        self.inputs.known_functions.contains_key(&target)
            && self
                .expression_type(root)
                .is_some_and(|ty| matches!(self.kind(ty), Some(UnitTypeKind::Function { .. })))
            && self.references_at(span).iter().any(|reference| {
                reference.source_unit() == self.inputs.source_unit
                    && reference.namespace() == Some(Namespace::Value)
                    && match (target, reference.target()) {
                        (
                            UnitCallableTarget::Declaration(expected),
                            UnitReferenceTarget::Declaration(actual),
                        ) => expected == *actual,
                        (
                            UnitCallableTarget::Declaration(expected),
                            UnitReferenceTarget::OverloadSet(actual),
                        ) => actual.contains(&expected),
                        (
                            UnitCallableTarget::Symbol(expected),
                            UnitReferenceTarget::Symbol(actual),
                        ) => expected == *actual,
                        _ => false,
                    }
            })
    }

    pub(super) fn lambda_formation(&self, lambda: ExpressionId) -> bool {
        self.inputs
            .callables
            .get(&self.id(lambda))
            .is_some_and(|callable| {
                callable
                    .captures
                    .iter()
                    .all(|capture| self.capture_supported(capture))
            })
    }

    /// A lambda returned by this function (its body or a `return` operand), whose closure
    /// return provenance the planner froze (SPEC-0365).
    pub(super) fn returned_lambda(&mut self, lambda: ExpressionId) -> bool {
        let supported = self.callable_return() && self.lambda_formation(lambda);
        self.migrated |= supported;
        supported
    }

    /// The function returns a callable whose provenance the planner froze.
    pub(super) fn callable_return(&self) -> bool {
        self.view_or_function(self.inputs.return_type)
            && self
                .inputs
                .source_plan
                .callable_return(self.inputs.source_token)
                .is_some()
    }

    pub(super) fn view_or_function(&self, ty: UnitTypeId) -> bool {
        matches!(self.kind(ty), Some(UnitTypeKind::Function { .. }))
    }

    /// A local variable binding initialized with a lambda literal, a moved local callable,
    /// a direct call returning a concrete callable, or a matching `if`/`when`.
    pub(super) fn callable_local(
        &mut self,
        symbol: UnitSymbolId,
        initializer: ExpressionId,
        immutable: bool,
    ) -> bool {
        let supported = self.callable_value_expr(initializer);
        self.migrated |= supported;
        if let Some(ssa_ty) = self.callable_ssa_type(initializer) {
            self.callable_ssa_types.insert(symbol, ssa_ty);
        }
        let lambda = self.id(self.ungrouped(initializer));
        if immutable
            && supported
            && self.inputs.callables.get(&lambda).is_some_and(|lambda| {
                !lambda.captures.is_empty()
                    && lambda.captures.iter().all(|capture| {
                        capture.mode == ClosureCaptureMode::Shared
                            && capture.effect == ClosureCaptureEffect::Borrow
                    })
            })
        {
            self.shared_capture_bindings.insert(symbol, lambda);
        }
        self.callables.insert(symbol);
        self.known.insert(symbol);
        supported
    }

    /// A Borrow String parameter or capture read through its shared loan in `==`, `!=`, `+`.
    pub(super) fn borrowed_string_name(&self, expression: ExpressionId) -> bool {
        let root = self.ungrouped(expression);
        self.inputs
            .parsed
            .ast()
            .expressions()
            .get(root)
            .is_ok_and(|node| matches!(node.payload(), Expression::Name | Expression::This))
            && self.inputs.typed.non_null_use(self.id(root)).is_none()
            && self.reference(root).is_some_and(|symbol| {
                self.known.contains(&symbol)
                    && matches!(
                        self.parameter_mode(symbol),
                        Some(ParameterMode::Borrow | ParameterMode::Inout)
                    )
                    && self.symbol_type(symbol).is_some_and(|ty| self.string(ty))
            })
    }

    /// A MoveOnly Borrow parameter or capture lent directly to a Borrow call parameter.
    pub(super) fn borrowed_move_only_name(
        &self,
        expression: ExpressionId,
        parameter: UnitTypeId,
    ) -> bool {
        let root = self.ungrouped(expression);
        let Ok(node) = self.inputs.parsed.ast().expressions().get(root) else {
            return false;
        };
        if self.inputs.typed.non_null_use(self.id(root)).is_some()
            || self.copyability_of(parameter) != Copyability::MoveOnly
        {
            return false;
        }
        match node.payload() {
            Expression::Name => self.reference(root).is_some_and(|symbol| {
                self.known.contains(&symbol)
                    && matches!(
                        self.parameter_mode(symbol),
                        Some(ParameterMode::Borrow | ParameterMode::Inout)
                    )
                    && self.symbol_type(symbol) == Some(parameter)
            }),
            Expression::This => {
                self.inputs.receiver.is_some_and(|receiver| {
                    matches!(receiver.mode, ParameterMode::Borrow | ParameterMode::Inout)
                        && receiver.ty == parameter
                }) || self.reference(root).is_some_and(|symbol| {
                    self.known.contains(&symbol)
                        && matches!(
                            self.parameter_mode(symbol),
                            Some(ParameterMode::Borrow | ParameterMode::Inout)
                        )
                        && self.symbol_type(symbol) == Some(parameter)
                })
            }
            _ => false,
        }
    }

    /// `owner.field` (or nested `this.a.b` / `owner.a.b`) of a MoveOnly type lent to a Borrow
    /// call parameter via `SharedHeapFieldLoan` / `SharedFieldLoan`.
    pub(super) fn borrowed_string_field(
        &mut self,
        call: ExpressionId,
        value: ExpressionId,
        parameter: UnitTypeId,
    ) -> bool {
        let Ok(call_node) = self.inputs.parsed.ast().expressions().get(call) else {
            return false;
        };
        let is_extension = self
            .inputs
            .typed
            .call(self.id(call))
            .is_some_and(|d| self.is_extension_call(d));
        let is_deinit = self.inputs.function_item.is_some_and(|item| {
            matches!(
                self.inputs
                    .parsed
                    .ast()
                    .items()
                    .get(item)
                    .map(|node| node.payload()),
                Ok(lang_frontend::parser::Item::Deinit { .. })
            )
        });
        // A terminal abort uses its message after operand evaluation, with no normal cleanup.
        let has_control_transfer =
            self.span_has_control_transfer_except(call_node.span(), Some(call));
        if (has_control_transfer
            && !self.call_has_field_replace(call)
            && !is_extension
            && !is_deinit
            && !self.scope_requires_refine())
            || (self.copyability_of(parameter) != Copyability::MoveOnly && !is_deinit)
            || !self.storage_type(parameter)
        {
            return false;
        }
        let root = self.ungrouped(value);
        let id = self.id(root);
        let typed = self.inputs.typed;
        let Some(projection) = typed.aggregate_projection(id) else {
            return false;
        };
        if projection.kind() != UnitAggregateProjectionKind::Field
            || self.c(projection.ty()) != parameter
            || self.expression_type_of(id) != Some(parameter)
            || !self.unspecialized(root)
        {
            return false;
        }
        if !has_control_transfer
            && self.has_owned_generic_list_field_argument(call, value, parameter, projection)
            && !self.span_has_result_propagation(call_node.span())
        {
            self.migrated = true;
            return true;
        }
        let indexed_receiver = is_extension
            && matches!(
                projection.receiver(),
                UnitAggregateProjectionReceiver::Expression(owner)
                    if owner.source_unit() == self.inputs.source_unit
                        && typed.element_place(self.id(self.ungrouped(owner.expression()))).is_some()
            );
        let (field_ok, is_migrated_field) = if indexed_receiver {
            (
                self.shared_field_read_type(root, None) == Some(parameter),
                true,
            )
        } else if self.inputs.borrowed_case_field(id).is_some() {
            (true, true)
        } else if let Some(ok) = self.borrowed_enum_payload(projection) {
            (ok, ok)
        } else {
            let multi_hop = matches!(
                projection.receiver(),
                UnitAggregateProjectionReceiver::Expression(receiver)
                    if receiver.source_unit() == self.inputs.source_unit
                        && typed
                            .aggregate_projection(
                                self.id(self.ungrouped(receiver.expression())),
                            )
                            .is_some()
            );
            let value_field = !multi_hop && self.borrowed_value_class_field(call, value, parameter);
            // Only the active Err class of a named owner may add this extra
            // hop. The ordinary projection checker still verifies its layout.
            let local_error = multi_hop
                && !has_control_transfer
                && (self.string(parameter) || self.inputs.is_nullable_string(parameter))
                && self.has_shared_error_field_argument(call, value, projection);
            let class_field =
                self.field_loan_receiver(root, !multi_hop || local_error) == Some(parameter);
            let imported_field = !multi_hop
                && !has_control_transfer
                && self.has_imported_field_argument(call, value, projection, class_field);
            // `w.v.name`、值类方法里的 `this.name`：构造端沿字段链逐层借用。
            let chained_field = (multi_hop || self.receiver_field(projection))
                && !(class_field || value_field || imported_field)
                && !has_control_transfer
                && !matches!(self.inputs.body, RefineBody::Lambda(_))
                && !self.field_is_result_source(call, root)
                && self.shared_field_read_type(root, None) == Some(parameter);
            (
                class_field || value_field || imported_field || chained_field,
                imported_field || value_field || chained_field,
            )
        };
        let owned = self.inputs.owned;
        let call = self.id(call);
        let argument = self.id(value);
        let ok = field_ok && self.inputs.single_receiver_facts.map_or_else(
            || {
                owned.loans().iter().any(|loan| {
                    loan.call() == call
                        && (loan.argument() == argument || loan.argument() == id)
                        && loan.kind() == LoanKind::Shared
                }) || owned.receiver_facts().iter().any(|fact| {
                    fact.call() == call
                        && matches!(
                            fact.source(),
                            lang_frontend::type_checking::UnitCallReceiverOrigin::Expression(expr)
                                if expr == argument || expr == id
                        )
                        && fact.kind()
                            == lang_frontend::ownership_checking::UnitReceiverOwnershipKind::SharedLoan
                })
            },
            |index| index.has_shared_call_operand(owned, call, argument, id),
        );
        if ok && is_migrated_field {
            self.migrated = true;
        }
        ok
    }

    fn borrowed_value_class_field(
        &self,
        call: ExpressionId,
        value: ExpressionId,
        parameter: UnitTypeId,
    ) -> bool {
        let field_expr = self.ungrouped(value);
        if matches!(self.inputs.body, RefineBody::Lambda(_))
            || self.field_is_result_source(call, field_expr)
        {
            return false;
        }
        let id = self.id(field_expr);
        let Some(projection) = self.inputs.typed.aggregate_projection(id) else {
            return false;
        };
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            return false;
        };
        if receiver.source_unit() != self.inputs.source_unit || !self.plain(receiver.expression()) {
            return false;
        }
        let ungrouped = self.ungrouped(receiver.expression());
        let Ok(node) = self.inputs.parsed.ast().expressions().get(ungrouped) else {
            return false;
        };
        if !matches!(node.payload(), Expression::Name) {
            return false;
        }
        let Some(symbol) = self.reference(ungrouped) else {
            return false;
        };
        if !self.known.contains(&symbol) {
            return false;
        }
        if self.inputs.typed.non_null_use(self.id(ungrouped)).is_some()
            || self.inputs.holds_owned_local(symbol)
        {
            // 自有值类就地借出字段；判空后沿视图借用，视图是否有效由 `owner_type` 核对。
            return self
                .owner_type(Owner::Expression(ungrouped), ParameterMode::Borrow)
                .filter(|owner| self.move_value_class(*owner))
                .and_then(|owner| self.value_field_type(owner, projection.field()))
                == Some(parameter);
        }
        if self.for_borrowed.contains(&symbol)
            && self.projected_map_print(call, value, parameter, symbol)
        {
            return true;
        }
        let sequential_element = self.sequential_elements.contains(&symbol);
        if !sequential_element && self.parameter_mode(symbol) == Some(ParameterMode::Value) {
            return !self.for_borrowed.contains(&symbol)
                && self
                    .owned_value_class_field_argument(call, value, parameter, symbol, projection);
        }
        if !sequential_element
            && (self.for_borrowed.contains(&symbol)
                || self.parameter_mode(symbol) != Some(ParameterMode::Borrow))
        {
            return false;
        }
        let Some(owner_ty) = self.symbol_type(symbol) else {
            return false;
        };
        let supported_layout = if sequential_element {
            self.string(parameter) && self.move_value_class(owner_ty)
        } else {
            self.value_class(owner_ty) || self.move_value_class(owner_ty)
        };
        if !supported_layout
            || !self
                .value_signature(owner_ty)
                .is_some_and(|(nominal, args)| {
                    args.is_empty()
                        && nominal.type_parameters().is_empty()
                        && nominal.fields().iter().any(|f| {
                            f.symbol() == projection.field() && self.c(f.ty()) == parameter
                        })
                })
        {
            return false;
        }
        !sequential_element
            || self.inputs.has_shared_field_argument(
                self.id(call),
                self.id(value),
                symbol,
                projection.field(),
            )
    }

    fn field_is_result_source(&self, call: ExpressionId, field_expression: ExpressionId) -> bool {
        use lang_frontend::type_checking::{
            BorrowReturnOrigin, CallableResultSource, UnitCallReceiverOrigin,
        };
        let call_id = self.id(call);
        let Some(descriptor) = self.inputs.typed.call(call_id) else {
            return false;
        };
        let origin = match descriptor.result_source() {
            CallableResultSource::Owned => return false,
            CallableResultSource::Borrow(contract) => contract.origin(),
            CallableResultSource::Carrier(contract) => contract.origin(),
        };
        let source = match origin {
            BorrowReturnOrigin::Parameter(index) => {
                let Ok(node) = self.inputs.parsed.ast().expressions().get(call) else {
                    return true;
                };
                let Expression::Call { arguments, .. } = node.payload() else {
                    return true;
                };
                let Some(arg) = descriptor
                    .arguments()
                    .iter()
                    .find(|mapping| mapping.parameter_index() == index)
                    .and_then(|mapping| arguments.get(mapping.argument_index()))
                else {
                    return true;
                };
                arg.value
            }
            BorrowReturnOrigin::Receiver => {
                let Some(receiver) = descriptor.receiver() else {
                    return true;
                };
                let UnitCallReceiverOrigin::Expression(source) = receiver.origin() else {
                    return false;
                };
                if source.source_unit() != self.inputs.source_unit {
                    return true;
                }
                source.expression()
            }
        };
        self.ungrouped(source) == field_expression
    }

    /// Resolves the projected field type of a single- or multi-hop class/value-class field
    /// projection `r.f1.f2...` that can be borrowed in place.
    /// Matches a direct `String` field projection on a borrowed or owned `value class`
    /// receiver inside string interpolation (backed by `ROp::SharedFieldLoan`).
    pub(super) fn interpolated_value_class_string_field(
        &mut self,
        expression: ExpressionId,
        expected_ty: UnitTypeId,
    ) -> bool {
        let root = self.ungrouped(expression);
        let id = self.id(root);
        let typed = self.inputs.typed;
        let Some(projection) = typed.aggregate_projection(id) else {
            return false;
        };
        if projection.kind() != UnitAggregateProjectionKind::Field
            || self.c(projection.ty()) != expected_ty
            || self.expression_type_of(id) != Some(expected_ty)
            || !self.unspecialized(root)
        {
            return false;
        }
        let parent_ty = match projection.receiver() {
            UnitAggregateProjectionReceiver::This(declaration) => {
                self.owner_type(Owner::This(declaration), ParameterMode::Borrow)
            }
            UnitAggregateProjectionReceiver::Expression(receiver) => {
                if receiver.source_unit() != self.inputs.source_unit {
                    return false;
                }
                let ungrouped = self.ungrouped(receiver.expression());
                if !self.plain(receiver.expression()) {
                    return false;
                }
                self.owner_type(Owner::Expression(ungrouped), ParameterMode::Borrow)
            }
        };
        let Some(parent_ty) = parent_ty else {
            return false;
        };
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = self.kind(parent_ty)
        else {
            return false;
        };
        let Some(nominal) = typed
            .signatures()
            .declaration(*declaration)
            .and_then(|s| s.nominal())
        else {
            return false;
        };
        if nominal.kind() != lang_frontend::type_checking::NominalKind::ValueClass {
            return false;
        }
        let Some(index) = nominal
            .fields()
            .iter()
            .position(|field| field.symbol() == projection.field())
        else {
            return false;
        };
        let Ok(fields) = crate::ssa::unit_plan::resolve_nominal_runtime_field_types(
            typed, parent_ty, nominal, arguments,
        ) else {
            return false;
        };
        fields.get(index) == Some(&expected_ty)
    }

    pub(super) fn field_loan_receiver(
        &mut self,
        expression: ExpressionId,
        allow_local_root: bool,
    ) -> Option<UnitTypeId> {
        let root = self.ungrouped(expression);
        let id = self.id(root);
        let typed = self.inputs.typed;
        let projection = typed.aggregate_projection(id)?;
        let field_ty = self.c(projection.ty());
        if projection.kind() != UnitAggregateProjectionKind::Field
            || self.expression_type_of(id) != Some(field_ty)
            || !self.storage_type(field_ty)
            || !self.unspecialized(root)
        {
            return None;
        }
        if self.inputs.borrowed_case_field(id).is_some() {
            self.migrated = true;
            return Some(field_ty);
        }
        if allow_local_root
            && self.inputs.owned_case_payload(projection)
            && self.borrowed_enum_payload(projection) == Some(true)
        {
            self.migrated = true;
            return Some(field_ty);
        }
        let parent_ty = match projection.receiver() {
            UnitAggregateProjectionReceiver::This(declaration) => {
                self.owner_type(Owner::This(declaration), ParameterMode::Borrow)?
            }
            UnitAggregateProjectionReceiver::Expression(receiver) => {
                if receiver.source_unit() != self.inputs.source_unit {
                    return None;
                }
                let receiver_expr = receiver.expression();
                if typed
                    .aggregate_projection(self.id(self.ungrouped(receiver_expr)))
                    .is_some()
                {
                    let parent = self.field_loan_receiver(receiver_expr, allow_local_root)?;
                    if !self.class(parent) {
                        return None;
                    }
                    parent
                } else if let Some(rc) = self.rc_operation_on_owner(self.ungrouped(receiver_expr))
                    && rc.kind() == lang_frontend::type_checking::RcOperationKind::Value
                {
                    let parent = self.c(rc.payload_type());
                    if self.rc_inline_payload_field(parent, projection.field()) {
                        self.migrated = true;
                        return Some(field_ty);
                    }
                    parent
                } else if self
                    .inputs
                    .box_value_access(self.ungrouped(receiver_expr))
                    .is_some()
                {
                    return self.box_field_read_type(root).filter(|ty| *ty == field_ty);
                } else {
                    if !self.plain(receiver_expr) {
                        return None;
                    }
                    let ungrouped = self.ungrouped(receiver_expr);
                    let owner_ty =
                        self.owner_type(Owner::Expression(ungrouped), ParameterMode::Borrow)?;
                    let allowed_source = match self
                        .inputs
                        .parsed
                        .ast()
                        .expressions()
                        .get(ungrouped)
                        .map(|node| node.payload())
                    {
                        Ok(Expression::This) => true,
                        Ok(Expression::Name) => {
                            if let Some(symbol) = self.reference(ungrouped)
                                && allow_local_root
                                && self.move_value_class(owner_ty)
                                && ((self.for_borrowed.contains(&symbol)
                                    && !self.borrowed_bindings.contains(&symbol))
                                    || (self.parameter_mode(symbol).is_some()
                                        && matches!(
                                            &self.inputs.body,
                                            RefineBody::Lambda(thunk)
                                                if thunk.expression.source_unit()
                                                    == self.inputs.source_unit
                                                    && self
                                                        .inputs
                                                        .parsed
                                                        .ast()
                                                        .expressions()
                                                        .get(thunk.expression.expression())
                                                        .is_ok_and(|node| matches!(
                                                            node.payload(),
                                                            Expression::Lambda {
                                                                parameters,
                                                                ..
                                                            } if !parameters.is_empty()
                                                        ))
                                                    && !thunk
                                                        .captures
                                                        .iter()
                                                        .any(|capture| capture.symbol == symbol)
                                        )))
                            {
                                return self
                                    .nominal_field(owner_ty, projection.field())
                                    .then_some(field_ty);
                            }
                            self.reference(ungrouped).is_some_and(|symbol| {
                                matches!(
                                    self.parameter_mode(symbol),
                                    Some(ParameterMode::Borrow | ParameterMode::Inout)
                                ) || typed.non_null_use(self.id(ungrouped)).is_some()
                                    || (allow_local_root
                                        && self.parameter_mode(symbol).is_none()
                                        && self.class_signature(owner_ty).is_some())
                            })
                        }
                        _ => false,
                    };
                    if !allowed_source {
                        return None;
                    }
                    owner_ty
                }
            }
        };
        // Only the exact published field layout at this concrete parent authorizes projection.
        if !self.class(parent_ty) {
            return None;
        }
        let (owner, _) = self.class_signature(parent_ty)?;
        let index = owner
            .fields()
            .iter()
            .position(|field| field.symbol() == projection.field())?;
        let fields = self.class_fields(parent_ty)?;
        (fields.get(index) == Some(&field_ty)).then_some(field_ty)
    }

    /// True if `call` contains a field replacement (`replace(&h.field, ...)`),
    /// which requires fine-grained loan cleanup on early-exit paths in `ssa::refine`.
    fn call_has_field_replace(&self, call: ExpressionId) -> bool {
        let Ok(node) = self.inputs.parsed.ast().expressions().get(call) else {
            return false;
        };
        let cspan = node.span();
        self.inputs
            .parsed
            .ast()
            .expressions()
            .iter()
            .any(|(expr_id, expr_node)| {
                let span = expr_node.span();
                cspan.source_id() == span.source_id()
                    && cspan.start() <= span.start()
                    && span.end() <= cspan.end()
                    && self
                        .inputs
                        .owned
                        .field_replacement(self.id(expr_id))
                        .is_some()
            })
    }

    pub(super) fn call(&mut self, expression: ExpressionId, values: &[ExpressionId]) -> bool {
        let id = self.id(expression);
        let Some(descriptor) = self.inputs.typed.call(id) else {
            return false;
        };
        let site = self
            .inputs
            .source_plan
            .call_site(self.inputs.source_token, id);
        let prefix_only = site.is_some_and(|site| site.dispatch_key().is_none());
        let function_prefix = descriptor.target() == UnitCallTarget::FunctionValue
            && self.inputs.owned.call_may_dispatch(id) == Some(false);
        let mut unit_prefix = false;
        let borrow_prefix =
            descriptor.borrow_return().is_some() && self.inputs.abandoned_borrow_result_call(id);
        let is_extension = self.is_extension_call(descriptor);
        let sealed_receiver = self
            .inputs
            .receiver_scalar_return(id)
            .or_else(|| self.inputs.receiver_normal_member_borrow(id))
            .is_some();
        if !sealed_receiver && self.inputs.requires_exact_member_entry_scalar(id) {
            return false;
        }
        let scoped = self
            .inputs
            .source_plan
            .scoped_site(self.inputs.source_token, id);
        if let Some(scoped) = scoped {
            for logical in 0..scoped.owners() {
                let Some(ordinal) = scoped.argument_ordinal(logical) else {
                    return false;
                };
                let Some(&value) = values.get(ordinal) else {
                    return false;
                };
                let Some((symbol, layout)) =
                    self.inputs
                        .scoped_owned_delivery(descriptor, self.id(value), ordinal)
                else {
                    return false;
                };
                if self.reference(value) != Some(symbol)
                    || !self.known.contains(&symbol)
                    || self.callable_ssa_types.get(&symbol) != Some(&layout)
                {
                    return false;
                }
            }
        }
        let thin_owned = self
            .inputs
            .source_plan
            .thin_owned_site(self.inputs.source_token, id);
        let simple = (descriptor.receiver().is_none()
            || is_extension
            || self.receiver_call(expression)
            || sealed_receiver)
            && descriptor.range_construction().is_none()
            && (borrow_prefix || descriptor.borrow_return().is_none())
            && descriptor
                .arguments()
                .iter()
                .filter(|argument| {
                    let function_unit_prefix = function_prefix
                        && argument.mode() != ParameterMode::Inout
                        && self.unit(self.c(argument.parameter_type()));
                    !(prefix_only || function_unit_prefix)
                        || values.get(argument.argument_index()).is_some_and(|&value| {
                            self.inputs.owned.call_argument_completed(self.id(value))
                        })
                })
                .all(|argument| {
                    let parameter = self.c(argument.parameter_type());
                    (thin_owned.is_some()
                        && values.get(argument.argument_index()).is_some_and(|&value| {
                            self.inputs
                                .thin_owned_argument(
                                    descriptor,
                                    self.id(value),
                                    argument.parameter_index(),
                                )
                                .is_some()
                                || self
                                    .inputs
                                    .thin_owned_forward_argument(
                                        descriptor,
                                        self.id(value),
                                        argument.parameter_index(),
                                    )
                                    .is_some_and(|formal| {
                                        self.reference(value) == Some(formal)
                                            && self.known.contains(&formal)
                                    })
                        }))
                        || scoped.is_some_and(|site| site.at(argument.parameter_index()).is_some())
                        // The later argument check must still validate the
                        // actual callable operand and its concrete SSA layout.
                        // This is only the same sealed ordinary identity ingress,
                        // not a general Function storage or Value argument rule.
                        || values.get(argument.argument_index()).is_some_and(|&value| {
                            self.inputs
                                .staged_identity_ingress(
                                    id,
                                    self.id(value),
                                    argument.parameter_index(),
                                    argument.mode(),
                                    parameter,
                                )
                                .is_some()
                        })
                        || self.storage_type(parameter)
                        || (argument.mode() == ParameterMode::Borrow
                            && self.view_function(parameter))
                        || values.get(argument.argument_index()).is_some_and(|&value| {
                            let supported = self.inputs.completed_unit_argument(
                                descriptor,
                                self.id(value),
                                parameter,
                                argument.mode(),
                            );
                            unit_prefix |= supported && prefix_only;
                            supported
                        })
                });
        // A call through a function value is further restricted to view parameters.
        let target = descriptor.prints_line()
            || descriptor.aborts()
            || descriptor.text_primitive().is_some()
            || descriptor.target() == UnitCallTarget::FunctionValue
            || (matches!(
                descriptor.target(),
                UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
            ) && site.is_some_and(|site| {
                let delegation_ok = site.delegation().is_empty()
                    || (descriptor
                        .receiver()
                        .is_some_and(|r| r.mode() == ParameterMode::Borrow)
                        && site.delegation().first().is_some_and(|first| {
                            Some(first.outer_receiver())
                                == descriptor.receiver().map(|r| self.c(r.ty()))
                        })
                        && site.delegation().iter().all(|route| {
                            self.class(route.outer_receiver())
                                && self.class(route.delegate_receiver())
                                && self.class_field(route.outer_receiver(), route.field())
                        }));
                if !site.delegation().is_empty() && delegation_ok {
                    self.migrated = true;
                }
                delegation_ok
                    && site
                        .dispatch_key()
                        .is_none_or(|key| self.inputs.function_ids.contains_key(key))
            }));
        let ok = simple && target;
        self.migrated |= ok
            && (scoped.is_some()
                || thin_owned.is_some()
                || self
                    .inputs
                    .direct_capture_calls
                    .is_some_and(|calls| calls.contains_key(&id))
                || borrow_prefix
                || unit_prefix
                || is_extension
                || sealed_receiver
                || descriptor.text_primitive().is_some()
                || self.named_nothing_call(descriptor)
                || (!self.migrated && self.direct_companion_factory_call(expression)));
        ok
    }
}
