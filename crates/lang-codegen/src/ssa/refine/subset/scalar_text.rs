//! Subset rules for integer intrinsics (`inv`, checked conversions), prefix `+`/`-`,
//! `IntRange`/`LongRange` value operations, and `String.clone()` (SPEC-0371).
mod abandoned_call_prefix;
mod entry_owner_return;
mod float_loop;
mod guarded_string_return;
mod receiver_routes;
mod safe_clone;
mod shared_string_loop;
mod signature_routes;
mod string_clone;
mod unused_shared_block;
mod unused_shared_condition;
mod unused_shared_literal;
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    parser::{
        AssignmentOperator, BinaryOperator, Expression, Item, LiteralKind, PrefixOperator,
        Statement, StringPart, VariableKind,
    },
    type_checking::{
        BuiltinType, IntegerOperationKind, ParameterMode, StringOperationKind, UnitExpressionId,
        UnitStatementId, UnitTypeId, UnitTypeKind,
    },
};

use super::{Checker, RefineBody};
use shared_string_loop::SharedLoop;

#[derive(Clone, Copy)]
enum ScalarBodyContext<'a> {
    Ordinary,
    SharedLoop(SharedLoop<'a>),
    ClosedUnusedShared,
}

impl Checker<'_, '_> {
    /// SPEC-0454 only supplies a trigger; the enclosing signature/body/drop checks still apply.
    pub(super) fn linear_scalar_body(&self) -> bool {
        self.shared_string_scalar_loop()
            || self.unused_shared_scalar_block()
            || self.inputs.function_item.is_some()
                && self.inputs.receiver.is_none()
                && self.inputs.static_self.is_none()
                && self.inputs.borrow_return.is_none()
                && self.inputs.carrier_return.is_none()
                && (self.linear_scalar_parameters() || self.unused_shared_closed_scalar_signature())
                && (self.scalar(self.inputs.return_type) || self.unit(self.inputs.return_type))
                && match self.inputs.body {
                    RefineBody::Expression(expression) => self.linear_scalar_expression(expression),
                    RefineBody::Block(statement) => self.linear_scalar_statement(statement),
                    RefineBody::Lambda(_) => false,
                }
    }

    /// Restrict shape, not semantics: typed facts and the normal Checker validate each node.
    pub(super) fn linear_scalar_expression(&self, expression: ExpressionId) -> bool {
        self.linear_scalar_expression_with_string(expression, ScalarBodyContext::Ordinary)
    }

    fn linear_scalar_expression_with_string(
        &self,
        expression: ExpressionId,
        context: ScalarBodyContext<'_>,
    ) -> bool {
        let Ok(node) = self.inputs.parsed.ast().expressions().get(expression) else {
            return false;
        };
        if matches!(context, ScalarBodyContext::ClosedUnusedShared)
            && !self.unused_shared_scalar_expression_facts(expression)
        {
            return false;
        }
        let ty = self.expression_type(expression);
        // The ordinary typed backend already handles these primitive
        // values locally. Keep callable parameter/return admission separate.
        let scalar = ty.is_some_and(|ty| self.nullable_scalar_inner(ty));
        let value_or_exit = scalar || ty.is_some_and(|ty| self.unit(ty) || self.nothing(ty));
        match node.payload() {
            Expression::Literal(_) | Expression::Name => scalar,
            Expression::Group { expression } => {
                self.linear_scalar_expression_with_string(*expression, context)
            }
            Expression::Prefix { operand, .. } => {
                scalar && self.linear_scalar_expression_with_string(*operand, context)
            }
            Expression::Binary { left, right, .. } => {
                scalar
                    && self.linear_scalar_expression_with_string(*left, context)
                    && self.linear_scalar_expression_with_string(*right, context)
            }
            Expression::If {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                value_or_exit
                    && ((matches!(context, ScalarBodyContext::Ordinary)
                        && self.linear_scalar_returning_if(expression))
                        || self.linear_scalar_expression_with_string(*condition, context)
                            && self.linear_scalar_statement_with_string(*then_branch, context)
                            && else_branch.is_none_or(|branch| {
                                self.linear_scalar_statement_with_string(branch, context)
                            }))
            }
            Expression::Call { arguments, .. } => {
                value_or_exit
                    && match context {
                        ScalarBodyContext::SharedLoop(shared) => {
                            self.shared_string_scalar_loop_call(expression, shared)
                        }
                        ScalarBodyContext::ClosedUnusedShared => false,
                        ScalarBodyContext::Ordinary => {
                            match self.linear_scalar_abandoned_call_prefix(expression) {
                                Some(prefix) => prefix
                                    .into_iter()
                                    .all(|operand| self.linear_scalar_expression(operand)),
                                None => arguments
                                    .iter()
                                    .all(|argument| self.linear_scalar_expression(argument.value)),
                            }
                        }
                    }
            }
            Expression::Assignment {
                target,
                operator: AssignmentOperator::Assign,
                value,
                ..
            } => {
                self.linear_scalar_expression_with_string(*target, context)
                    && self.linear_scalar_expression_with_string(*value, context)
            }
            Expression::Assignment {
                target,
                operator,
                value,
                ..
            } => {
                let Some(symbol) = self.reference(*target) else {
                    return false;
                };
                let Some(target_ty) = self.expression_type(*target) else {
                    return false;
                };
                matches!(
                    self.inputs
                        .parsed
                        .ast()
                        .expressions()
                        .get(*target)
                        .ok()
                        .map(|node| node.payload()),
                    Some(Expression::Name)
                ) && self.parameter_mode(symbol).is_none()
                    && self.integer_type(target_ty)
                    && self.expression_type(*value) == Some(target_ty)
                    && self
                        .inputs
                        .typed
                        .assignment(self.id(expression))
                        .is_some_and(|fact| {
                            fact.target() == self.id(*target)
                                && fact.value() == self.id(*value)
                                && fact.operator() == *operator
                                && self.c(fact.target_type()) == target_ty
                        })
                    && self.linear_scalar_expression_with_string(*value, context)
            }
            Expression::Return { value, .. } => {
                value.is_none_or(|value| self.linear_scalar_expression_with_string(value, context))
            }
            Expression::Break { .. } | Expression::Continue { .. } => true,
            _ => false,
        }
    }

    /// Borrow the real static message up to the process-fatal terminator. A
    /// normal CallReturn End/Drop is neither available nor emitted here.
    fn literal_string_abort(&self, expression: ExpressionId) -> bool {
        use lang_frontend::{
            ownership_checking::{LoanKind, UnitLoanTarget},
            type_checking::{ExpressionCategory, UnitCallTarget},
        };
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let call = self.id(expression);
        let Ok(node) = ast.expressions().get(expression) else {
            return false;
        };
        let Expression::Call {
            arguments,
            type_arguments,
            ..
        } = node.payload()
        else {
            return false;
        };
        let [argument] = arguments.as_slice() else {
            return false;
        };
        let message = self.id(argument.value);
        let (Some(descriptor), Some(index)) = (inputs.typed.call(call), inputs.drop_index) else {
            return false;
        };
        if argument.mode_marker.is_some()
            || argument.named_prefix.is_some()
            || !type_arguments.is_empty()
            || !matches!(descriptor.target(), UnitCallTarget::External(_))
            || !descriptor.aborts()
            || descriptor.receiver().is_some()
            || !self.nothing(self.c(descriptor.return_type()))
            || inputs.typed.expression_falls_through(call) != Some(false)
            || inputs.owned.call_may_dispatch(call) != Some(true)
            || !inputs.owned.call_argument_completed(message)
            || inputs.typed.expression_falls_through(message) != Some(true)
            || !matches!(descriptor.arguments(), [mapping] if mapping.argument_index() == 0
                && mapping.parameter_index() == 0 && mapping.mode() == ParameterMode::Borrow
                && mapping.category() == ExpressionCategory::Temporary && !mapping.crosses_thread()
                && self.string(self.c(mapping.parameter_type()))
                && self.expression_type_of(message) == Some(self.c(mapping.parameter_type())))
        {
            return false;
        }
        if !ast.expressions().get(argument.value).is_ok_and(|node| {
            matches!(node.payload(), Expression::String { parts }
                if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
        }) {
            return false;
        }
        let loans = inputs.owned.loans();
        index.call_loan_count(call, loans) == 1
            && index
                .exact_call_loan(call, message, loans)
                .is_some_and(|loan| {
                    loan.kind() == LoanKind::Shared
                        && loan.target() == &UnitLoanTarget::Temporary(message)
                })
    }

    pub(super) fn linear_scalar_statement(&self, statement: StatementId) -> bool {
        self.linear_scalar_statement_with_string(statement, ScalarBodyContext::Ordinary)
    }

    fn linear_scalar_statement_with_string(
        &self,
        statement: StatementId,
        context: ScalarBodyContext<'_>,
    ) -> bool {
        let Ok(node) = self.inputs.parsed.ast().statements().get(statement) else {
            return false;
        };
        match node.payload() {
            Statement::Block { elements } | Statement::ControlBody { elements } => {
                for element in elements {
                    if !self.linear_scalar_statement_with_string(*element, context) {
                        return false;
                    }
                    if matches!(context, ScalarBodyContext::Ordinary)
                        && !self.statement_may_continue(*element)
                        && self
                            .inputs
                            .parsed
                            .ast()
                            .statements()
                            .get(*element)
                            .is_ok_and(|node| {
                                matches!(node.payload(), Statement::Expression { expression }
                                if self.linear_scalar_returning_if(*expression))
                            })
                    {
                        // Only the same exact terminating-if proof can omit
                        // the unexecuted suffix in this shape trigger.
                        break;
                    }
                }
                true
            }
            Statement::While {
                condition, body, ..
            } => {
                self.linear_scalar_expression_with_string(*condition, context)
                    && self.linear_scalar_statement_with_string(*body, context)
            }
            Statement::Loop { body, .. } => {
                self.inputs.typed.loop_falls_through(
                    lang_frontend::type_checking::UnitStatementId::new(
                        self.inputs.source_unit,
                        statement,
                    ),
                ) == Some(true)
                    && self.linear_scalar_statement_with_string(*body, context)
            }
            Statement::Expression { expression } => {
                self.linear_scalar_expression_with_string(*expression, context)
                    || matches!(context, ScalarBodyContext::Ordinary)
                        && (self.literal_string_abort(*expression)
                            || crate::ssa::refine::nullable_when::static_output(
                                self.inputs,
                                *expression,
                                Some(UnitStatementId::new(self.inputs.source_unit, statement)),
                            )
                            .is_some())
            }
            Statement::LocalVariable { declaration } => self
                .inputs
                .parsed
                .ast()
                .items()
                .get(*declaration)
                .is_ok_and(|item| {
                    matches!(item.payload(),
                    Item::Variable { kind: VariableKind::Val | VariableKind::Var, initializer, .. }
                        if self.linear_scalar_expression_with_string(*initializer, context))
                }),
            _ => false,
        }
    }

    pub(super) fn range_type(&self, ty: UnitTypeId) -> bool {
        matches!(
            self.kind(ty),
            Some(UnitTypeKind::Builtin(
                BuiltinType::IntRange | BuiltinType::LongRange
            ))
        )
    }

    pub(super) fn prefix_integer(
        &mut self,
        operator: PrefixOperator,
        operand: ExpressionId,
    ) -> bool {
        let Ok(node) = self.inputs.parsed.ast().expressions().get(operand) else {
            return false;
        };
        if operator == PrefixOperator::Minus
            && let Expression::Literal(LiteralKind::Integer(kind)) = node.payload()
        {
            return self
                .inputs
                .sources
                .slice(node.span())
                .ok()
                .and_then(|text| {
                    lang_frontend::type_checking::integer_literal_magnitude(text, *kind)
                })
                .is_some_and(|magnitude| {
                    magnitude == (1u128 << 127)
                        || i128::try_from(magnitude)
                            .ok()
                            .and_then(i128::checked_neg)
                            .is_some()
                });
        }
        self.expression(operand)
    }

    pub(super) fn integer_operation(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let Some(descriptor) = self.inputs.typed.integer_operation(id) else {
            return false;
        };
        let receiver_ty = self.c(descriptor.receiver_type());
        let result_ty = self.c(descriptor.result_type());
        // SPEC-0882/0883：浮点与 Char 只经显式转换进入；精确组合已由前端事实校验固定。
        let numeric = |this: &Self, ty| {
            this.integer_type(ty)
                || matches!(
                    this.kind(ty),
                    Some(UnitTypeKind::Builtin(
                        BuiltinType::Float | BuiltinType::Double | BuiltinType::Char
                    ))
                )
        };
        let effective_receiver_ty = if descriptor.safe() {
            match self.kind(receiver_ty) {
                Some(UnitTypeKind::Nullable(inner)) => *inner,
                _ => receiver_ty,
            }
        } else {
            receiver_ty
        };
        let kind_ok = match descriptor.kind() {
            IntegerOperationKind::Invert if descriptor.safe() => {
                self.integer_type(effective_receiver_ty)
                    && self.kind(result_ty) == Some(&UnitTypeKind::Nullable(effective_receiver_ty))
            }
            IntegerOperationKind::Invert => {
                self.integer_type(receiver_ty) && receiver_ty == result_ty
            }
            IntegerOperationKind::CheckedConvert if descriptor.safe() => {
                numeric(self, effective_receiver_ty)
                    && matches!(self.kind(result_ty), Some(UnitTypeKind::Nullable(inner))
                        if numeric(self, *inner))
            }
            IntegerOperationKind::CheckedConvert => {
                numeric(self, receiver_ty) && numeric(self, result_ty)
            }
            IntegerOperationKind::ConvertOrNull => {
                numeric(self, effective_receiver_ty)
                    && matches!(self.kind(result_ty), Some(UnitTypeKind::Nullable(inner))
                        if numeric(self, *inner))
            }
            IntegerOperationKind::CheckedArithmetic(_) => {
                !descriptor.safe()
                    && self.integer_type(receiver_ty)
                    && self.kind(result_ty) == Some(&UnitTypeKind::Nullable(receiver_ty))
                    && descriptor.argument().is_some_and(|argument| {
                        argument.source_unit() == self.inputs.source_unit
                            && self
                                .expression_type_of(argument)
                                .is_some_and(|ty| ty == receiver_ty || self.nothing(ty))
                    })
            }
        };
        let ok = descriptor.expression() == id
            && descriptor.receiver().source_unit() == self.inputs.source_unit
            && kind_ok
            && self.expression_type_of(descriptor.receiver()) == Some(receiver_ty)
            && self.expression_type(expression) == Some(result_ty)
            && (crate::ssa::integer::intrinsic_call_matches(
                self.inputs.parsed,
                expression,
                descriptor.receiver().expression(),
                descriptor.argument().map(UnitExpressionId::expression),
                descriptor.safe(),
            ) || (descriptor.argument().is_none()
                && code_point_matches(
                    self.inputs.parsed,
                    expression,
                    descriptor.receiver().expression(),
                    descriptor.safe(),
                )))
            && self.expression(descriptor.receiver().expression())
            && descriptor
                .argument()
                .is_none_or(|argument| self.expression(argument.expression()));
        self.migrated |= ok;
        ok
    }

    pub(super) fn integer_range_operation(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let Some(descriptor) = self.inputs.typed.integer_range_operation(id).copied() else {
            return false;
        };
        let left_ty = self.c(descriptor.left_type());
        let right_ty = self.c(descriptor.right_type());
        let result_ty = self.c(descriptor.result_type());
        let types = [left_ty, right_ty, result_ty].map(|ty| match self.kind(ty) {
            Some(UnitTypeKind::Builtin(builtin)) => Some(*builtin),
            _ => None,
        });
        let ok = descriptor.expression() == id
            && descriptor.left().source_unit() == self.inputs.source_unit
            && descriptor.right().source_unit() == self.inputs.source_unit
            && self.expression_type_of(descriptor.left()) == Some(left_ty)
            && self.expression_type_of(descriptor.right()) == Some(right_ty)
            && self.expression_type(expression) == Some(result_ty)
            && crate::ssa::integer::matches_range_fact(
                self.inputs.parsed,
                expression,
                descriptor.left().expression(),
                descriptor.right().expression(),
                descriptor.kind(),
                types,
            )
            && self.expression(descriptor.left().expression())
            && self.expression(descriptor.right().expression());
        self.migrated |= ok;
        ok
    }

    pub(super) fn string_operation(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        #[cfg(test)]
        let (scope, point) = (
            self.inputs.span,
            self.inputs
                .parsed
                .ast()
                .expressions()
                .get(expression)
                .ok()
                .map(|node| node.span()),
        );
        #[cfg(test)]
        let trace = |stage, accepted| {
            super::super::route_gate_trace::x03_stage(scope, point, stage, accepted)
        };
        if let Some(receiver) = self.inputs.non_completing_projection_receiver(id) {
            return self.expression(receiver);
        }
        let Some(descriptor) = self.inputs.typed.string_operation(id) else {
            #[cfg(test)]
            trace("clone-descriptor", false);
            return false;
        };
        #[cfg(test)]
        trace("clone-descriptor", true);
        let Some(effect) = self.inputs.owned.string_effect(id) else {
            #[cfg(test)]
            trace("clone-ownership-effect", false);
            return false;
        };
        #[cfg(test)]
        trace("clone-ownership-effect", true);
        if descriptor.kind() != StringOperationKind::Clone
            || descriptor.receiver_mode() != ParameterMode::Borrow
            || descriptor.result_mode() != ParameterMode::Value
            || effect.receiver() != descriptor.receiver()
            || effect.receiver_type() != descriptor.receiver_type()
            || effect.result_type() != descriptor.result_type()
            || effect.kind() != descriptor.kind()
            || descriptor.receiver().source_unit() != self.inputs.source_unit
        {
            #[cfg(test)]
            trace("clone-exact-mode-effect", false);
            return false;
        }
        #[cfg(test)]
        trace("clone-exact-mode-effect", true);
        let receiver = descriptor.receiver().expression();
        let receiver_ty = self.c(descriptor.receiver_type());
        let result_ty = self.c(descriptor.result_type());
        if descriptor.is_safe() {
            return self.safe_string_clone(expression, receiver, receiver_ty, result_ty);
        }
        if !self.string(receiver_ty) || !self.string(result_ty) {
            #[cfg(test)]
            trace("clone-type", false);
            return false;
        }
        let accepted = self.string_clone_receiver(expression, receiver, receiver_ty);
        #[cfg(test)]
        trace("clone-receiver", accepted);
        accepted
    }

    pub(super) fn operand(
        &mut self,
        binary: ExpressionId,
        expression: ExpressionId,
        string: bool,
    ) -> bool {
        if let Some(ok) = self.element_operand(expression) {
            return ok;
        }
        if string {
            if self
                .expression_type(expression)
                .is_some_and(|ty| self.string(ty) && self.borrowed_move_only_name(expression, ty))
            {
                return true;
            }
            if let Some(ok) = self.string_proof_operand(expression) {
                return ok;
            }
            if let Some(ok) = self.shared_field_operand(binary, expression, Self::string) {
                return ok;
            }
            if let Some((root, payload)) = self.inputs.rc_value_access(expression) {
                let ok = self.string(payload)
                    && self.storage_type(payload)
                    && self.rc_operation_on_owner(root).is_some();
                self.migrated |= ok;
                return ok;
            }
        }
        self.expression(expression)
    }

    /// 二元运算就地借用的 `owner.field`；`None` 表示操作数没有登记字段借用。
    pub(super) fn shared_field_operand(
        &mut self,
        binary: ExpressionId,
        expression: ExpressionId,
        accepts: impl Fn(&Self, UnitTypeId) -> bool,
    ) -> Option<bool> {
        let root = self.id(self.ungrouped(expression));
        if self.inputs.borrowed_case_field(root).is_some() {
            let admitted = self
                .inputs
                .shared_field_operand_target(binary, expression)
                .is_some();
            self.migrated |= admitted;
            return Some(admitted);
        }
        if self
            .inputs
            .has_shared_field_operand_loan(binary, expression)
        {
            let projection = self
                .inputs
                .typed
                .aggregate_projection(self.id(self.ungrouped(expression)));
            let admitted = if let Some(ok) =
                projection.and_then(|projection| self.borrowed_enum_payload(projection))
            {
                ok && self
                    .expression_type(expression)
                    .is_some_and(|ty| accepts(self, ty))
            } else {
                self.shared_field_read_type(expression, None)
                    .is_some_and(|ty| accepts(self, ty))
            };
            self.migrated |= admitted;
            return Some(admitted);
        }
        // `mk().name == other`：字段借自调用结果，父对象保留到运算完成后由前端清理。
        if let Some(&lang_frontend::ownership_checking::UnitLoanTarget::Temporary(parent)) =
            self.inputs.shared_field_operand_target(binary, expression)
        {
            let admitted = self
                .shared_field_read_type(expression, Some(parent))
                .is_some_and(|ty| accepts(self, ty));
            if admitted {
                self.temporary_field_parents.insert(parent);
            }
            self.migrated |= admitted;
            return Some(admitted);
        }
        None
    }

    /// The caller has selected a String operation that reads through a shared proof.
    pub(super) fn string_proof_operand(&mut self, expression: ExpressionId) -> Option<bool> {
        let root = self.ungrouped(expression);
        let id = self.id(root);
        let fact = self.inputs.typed.non_null_use(id)?;
        let ok = self.string(self.c(fact.narrowed_type()))
            && self.reference(root) == Some(fact.symbol())
            && self.known.contains(&fact.symbol())
            && self.view_symbols.contains(&fact.symbol());
        if ok && self.inputs.scoped_when_use(id).is_some() {
            self.when_view_reads.insert(id);
        }
        Some(ok)
    }

    pub(super) fn shared_field_read_type(
        &mut self,
        expression: ExpressionId,
        temporary_parent: Option<UnitExpressionId>,
    ) -> Option<UnitTypeId> {
        self.field_read_type(expression, temporary_parent, true)
    }

    pub(super) fn stable_index_field_type(
        &mut self,
        expression: ExpressionId,
    ) -> Option<UnitTypeId> {
        self.field_read_type(expression, None, false)
    }

    fn field_read_type(
        &mut self,
        expression: ExpressionId,
        temporary_parent: Option<UnitExpressionId>,
        allow_rc_parent: bool,
    ) -> Option<UnitTypeId> {
        use super::receiver::Owner;
        use lang_frontend::type_checking::{
            UnitAggregateProjectionKind, UnitAggregateProjectionReceiver,
        };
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
        if self.inputs.owned_case_payload(projection) {
            let active = self.borrowed_enum_payload(projection) == Some(true);
            self.migrated |= active;
            return active.then_some(field_ty);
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
                    let parent =
                        self.field_read_type(receiver_expr, temporary_parent, allow_rc_parent)?;
                    if !(self.class(parent)
                        || self.value_class(parent)
                        || self.move_value_class(parent))
                    {
                        return None;
                    }
                    parent
                } else if allow_rc_parent && let Some(parent) = self.rc_value_owner(receiver_expr) {
                    parent
                } else if temporary_parent == Some(receiver)
                    || temporary_parent == Some(self.id(self.ungrouped(receiver_expr)))
                {
                    let parent = self.expression_type(receiver_expr)?;
                    if self
                        .inputs
                        .typed
                        .expression_falls_through(self.id(receiver_expr))
                        != Some(true)
                        || !self.expression(receiver_expr)
                    {
                        return None;
                    }
                    parent
                } else if self
                    .inputs
                    .value_element(self.id(self.ungrouped(receiver_expr)))
                    .is_some()
                {
                    self.element_field_parent(receiver_expr)?
                } else {
                    let root = self.ungrouped(receiver_expr);
                    if !self.plain(receiver_expr)
                        || !self.plain(root)
                        || !matches!(
                            self.inputs
                                .parsed
                                .ast()
                                .expressions()
                                .get(root)
                                .ok()?
                                .payload(),
                            Expression::Name | Expression::This
                        )
                    {
                        return None;
                    }
                    self.owner_type(Owner::Expression(root), ParameterMode::Borrow)?
                }
            }
        };
        self.nominal_field(parent_ty, projection.field())
            .then_some(field_ty)
    }

    /// `field` 属于这个普通类或值类。
    pub(super) fn nominal_field(
        &self,
        parent: UnitTypeId,
        field: lang_frontend::name_resolution::UnitSymbolId,
    ) -> bool {
        self.class_field(parent, field)
            || ((self.value_class(parent) || self.move_value_class(parent))
                && self.value_signature(parent).is_some_and(|(nominal, _)| {
                    nominal
                        .fields()
                        .iter()
                        .any(|candidate| candidate.symbol() == field)
                }))
    }

    pub(super) fn numeric_for(
        &mut self,
        statement: lang_frontend::ast::StatementId,
        source: ExpressionId,
        body: lang_frontend::ast::StatementId,
    ) -> bool {
        let statement_id =
            lang_frontend::type_checking::UnitStatementId::new(self.inputs.source_unit, statement);
        if self.inputs.typed.map_iteration(statement_id).is_some() {
            return false;
        }
        let Some(plan) = self.inputs.owned.iteration(statement_id) else {
            return false;
        };
        let descriptor = plan.descriptor();
        let source_id = self.id(source);
        if self.inputs.typed.sequential_iteration(statement_id) != Some(descriptor)
            || !matches!(
                descriptor.provider(),
                lang_frontend::type_checking::IterationProvider::NumericRange(
                    BuiltinType::Int | BuiltinType::Long
                )
            )
            || descriptor.statement() != statement_id
            || descriptor.source() != source_id
            || plan.source_access()
                != lang_frontend::ownership_checking::UnitIterationSourceAccess::Owned
            || plan.source_kind()
                != &lang_frontend::ownership_checking::IterationSource::OwnedSnapshot(source_id)
        {
            return false;
        }
        let element_ty = self.c(descriptor.element_type());
        let source_ty = self.c(descriptor.source_type());
        if !self.integer_type(element_ty)
            || !self.range_type(source_ty)
            || self.expression_type(source) != Some(source_ty)
            || !self.expression(source)
        {
            return false;
        }
        match descriptor.binding() {
            lang_frontend::type_checking::UnitSequentialIterationBinding::Discard => {}
            lang_frontend::type_checking::UnitSequentialIterationBinding::Name(symbol) => {
                if self.symbol_type(*symbol) != Some(element_ty) {
                    return false;
                }
                self.known.insert(*symbol);
            }
            lang_frontend::type_checking::UnitSequentialIterationBinding::Destructure(_) => {
                return false;
            }
        }
        let ok = self.loop_body(body);
        self.migrated |= ok;
        ok
    }

    pub(super) fn constant_materialization(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let Some(facts) = self.inputs.typed.constants() else {
            return false;
        };
        let Ok(index) = facts
            .uses()
            .binary_search_by_key(&id, |use_| use_.expression())
        else {
            return false;
        };
        let descriptor = &facts.uses()[index];
        if let Some(owned) = self.inputs.constant_owned {
            let Some(plan) = owned.materialization_at(id) else {
                return false;
            };
            if plan.descriptor() != descriptor {
                return false;
            }
        }
        let Some(ty) = self.expression_type(expression) else {
            return false;
        };
        let supported = match descriptor.value() {
            lang_frontend::type_checking::ConstValue::Boolean(_) => matches!(
                self.kind(ty),
                Some(UnitTypeKind::Builtin(BuiltinType::Boolean))
            ),
            lang_frontend::type_checking::ConstValue::Integer { .. } => self.integer_type(ty),
            lang_frontend::type_checking::ConstValue::Char(_) => matches!(
                self.kind(ty),
                Some(UnitTypeKind::Builtin(BuiltinType::Char))
            ),
            lang_frontend::type_checking::ConstValue::String(_) => self.string(ty),
            lang_frontend::type_checking::ConstValue::Float(_) => matches!(
                self.kind(ty),
                Some(UnitTypeKind::Builtin(BuiltinType::Float))
            ),
            lang_frontend::type_checking::ConstValue::Double(_) => matches!(
                self.kind(ty),
                Some(UnitTypeKind::Builtin(BuiltinType::Double))
            ),
        };
        if supported {
            self.migrated = true;
        }
        supported
    }
}

pub(in crate::ssa::refine) mod control;

/// SPEC-0883 / SPEC-1404：`c.code`、`c?.code` 或 `Char(code)`。
fn code_point_matches(
    parsed: &lang_frontend::parser::ParsedFile,
    expression: ExpressionId,
    receiver: ExpressionId,
    expected_safe: bool,
) -> bool {
    let Ok(node) = parsed.ast().expressions().get(expression) else {
        return false;
    };
    match node.payload() {
        Expression::Member {
            receiver: actual,
            safe,
            ..
        } => *actual == receiver && *safe == expected_safe,
        Expression::Call {
            callee,
            type_arguments,
            arguments,
            ..
        } if !expected_safe => {
            type_arguments.is_empty()
                && matches!(arguments.as_slice(), [argument] if argument.value == receiver
                    && argument.named_prefix.is_none() && argument.mode_marker.is_none())
                && parsed
                    .ast()
                    .expressions()
                    .get(*callee)
                    .is_ok_and(|callee| matches!(callee.payload(), Expression::Name))
        }
        _ => false,
    }
}
