//! Subset rules for integer intrinsics (`inv`, checked conversions), prefix `+`/`-`,
//! `IntRange`/`LongRange` value operations, and `String.clone()` (SPEC-0371).
mod receiver_routes;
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

impl Checker<'_, '_> {
    /// SPEC-0454 only supplies a trigger; the enclosing signature/body/drop checks still apply.
    pub(super) fn linear_scalar_body(&self) -> bool {
        self.inputs.function_item.is_some()
            && self.inputs.receiver.is_none()
            && self.inputs.static_self.is_none()
            && self.inputs.borrow_return.is_none()
            && self.inputs.carrier_return.is_none()
            && self.linear_scalar_parameters()
            && (self.scalar(self.inputs.return_type) || self.unit(self.inputs.return_type))
            && match self.inputs.body {
                RefineBody::Expression(expression) => self.linear_scalar_expression(expression),
                RefineBody::Block(statement) => self.linear_scalar_statement(statement),
                RefineBody::Lambda(_) => false,
            }
    }

    fn linear_scalar_parameters(&self) -> bool {
        use lang_frontend::ownership_checking::OwnershipBindingKind;

        let inputs = self.inputs;
        let mut entry_owner = None;
        for (symbol, mode) in inputs.parameters.iter().zip(&inputs.modes) {
            let Some(ty) = self.symbol_type(*symbol) else {
                return false;
            };
            if !matches!(mode, ParameterMode::Value | ParameterMode::Borrow) {
                return false;
            }
            // SPEC-0962：Char 与浮点和整数一样是按 copy 读取的内建标量。
            if self.nullable_scalar_inner(ty) {
                continue;
            }
            // The shared entry-drop emitter retires one unused pure owner
            // before the scalar body. Do not let a reference to an observed
            // resource (including one contained in a class) qualify this.
            if *mode != ParameterMode::Value
                || !(self.string(ty) || self.closed_nonresource_class(ty))
                || inputs.owned.binding_kind(*symbol) != Some(OwnershipBindingKind::Owned)
                || entry_owner.replace(*symbol).is_some()
            {
                return false;
            }
        }
        entry_owner.is_none_or(|owner| {
            inputs.substitutions.is_empty()
                && inputs
                    .function_item
                    .is_some_and(|item| self.unique_owned_entry_drop(item, owner))
        })
    }

    /// An empty ordinary sink needs only the already checked entry drop.
    pub(super) fn empty_owned_class_sink(&self) -> bool {
        use lang_frontend::ownership_checking::OwnershipBindingKind;

        let inputs = self.inputs;
        let (RefineBody::Block(body), Some(item), [parameter]) = (
            &inputs.body,
            inputs.function_item,
            inputs.parameters.as_slice(),
        ) else {
            return false;
        };
        if inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || inputs.modes.as_slice() != [ParameterMode::Value]
            || !self.unit(inputs.return_type)
            || inputs.owned.binding_kind(*parameter) != Some(OwnershipBindingKind::Owned)
            || !inputs.parsed.ast().statements().get(*body).is_ok_and(|node| {
                matches!(node.payload(), Statement::Block { elements } if elements.is_empty())
            })
        {
            return false;
        }
        let Some(ty) = self.symbol_type(*parameter) else {
            return false;
        };
        self.closed_nonresource_class(ty) && self.unique_owned_entry_drop(item, *parameter)
    }

    pub(super) fn closed_nonresource_class(&self, ty: UnitTypeId) -> bool {
        self.class(ty)
            && self.inputs.typed.is_resource_type(ty) == Some(false)
            && matches!(self.inputs.typed.types().get(ty),
                Some(UnitTypeKind::Nominal { arguments, .. }) if arguments.is_empty())
    }

    fn unique_owned_entry_drop(
        &self,
        item: lang_frontend::ast::ItemId,
        parameter: lang_frontend::name_resolution::UnitSymbolId,
    ) -> bool {
        use lang_frontend::{
            ownership_checking::{UnitDropPoint, UnitDropTarget},
            type_checking::UnitItemId,
        };
        let inputs = self.inputs;
        let point = UnitDropPoint::FunctionEntry(UnitItemId::new(inputs.source_unit, item));
        let facts = inputs.owned.drops();
        let (rows, fallback) = match inputs.drop_index {
            Some(index) => (index.emission_rows(point, facts), &[][..]),
            None => (&[][..], facts),
        };
        let mut entry = rows
            .iter()
            .filter_map(|&row| facts.get(row))
            .chain(fallback)
            .filter(|fact| fact.point() == point);
        entry.next().is_some_and(|drop| {
            drop.target() == UnitDropTarget::Named(parameter) && !drop.is_conditional_temporary()
        }) && entry.next().is_none()
    }

    /// Direct owner transfer requires no ambient route trigger. The
    /// ordinary body/signature and drop checks remain authoritative. A concrete
    /// class may also coexist with a distinct, exactly retired entry owner.
    pub(super) fn direct_owned_parameter_identity(&self) -> bool {
        use lang_frontend::{
            ownership_checking::OwnershipBindingKind, type_checking::ExpressionCategory,
        };

        let inputs = self.inputs;
        let RefineBody::Expression(expression) = inputs.body else {
            return false;
        };
        let Some(parameter) = self.reference(expression) else {
            return false;
        };
        let Some(item) = inputs.function_item else {
            return false;
        };
        if inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || inputs.parameters.len() != inputs.modes.len()
            || !inputs
                .parameters
                .iter()
                .zip(&inputs.modes)
                .all(|(&symbol, &mode)| {
                    mode == ParameterMode::Value
                        && inputs.owned.binding_kind(symbol) == Some(OwnershipBindingKind::Owned)
                })
            || inputs.typed.expression_category(self.id(expression))
                != Some(ExpressionCategory::Place)
            || !matches!(
                inputs
                    .parsed
                    .ast()
                    .expressions()
                    .get(expression)
                    .ok()
                    .map(|node| node.payload()),
                Some(Expression::Name)
            )
        {
            return false;
        }
        let Some(original) = inputs.typed.symbol_type(parameter) else {
            return false;
        };
        let concrete = inputs.return_type;
        if inputs.typed.expression_type(self.id(expression)) != Some(original)
            || self.symbol_type(parameter) != Some(concrete)
        {
            return false;
        }
        if inputs.substitutions.is_empty() {
            if original != concrete {
                return false;
            }
            return match inputs.parameters.as_slice() {
                [only] => {
                    *only == parameter
                        && (self.string(concrete) || self.closed_nonresource_class(concrete))
                }
                [first, second] if self.closed_nonresource_class(concrete) => {
                    let retired = match (*first == parameter, *second == parameter) {
                        (true, false) => *second,
                        (false, true) => *first,
                        _ => return false,
                    };
                    self.symbol_type(retired)
                        .is_some_and(|ty| self.closed_nonresource_class(ty))
                        && self.unique_owned_entry_drop(item, retired)
                }
                _ => false,
            };
        }
        let Some(UnitTypeKind::TypeParameter(type_parameter)) = inputs.typed.types().get(original)
        else {
            return false;
        };
        inputs.parameters.as_slice() == [parameter]
            && inputs.substitutions.len() == 1
            && inputs.substitutions.get(type_parameter) == Some(&concrete)
            && (self.string(concrete) || self.closed_nonresource_class(concrete))
    }

    /// Restrict shape, not semantics: typed facts and the normal Checker validate each node.
    pub(super) fn linear_scalar_expression(&self, expression: ExpressionId) -> bool {
        let Ok(node) = self.inputs.parsed.ast().expressions().get(expression) else {
            return false;
        };
        let ty = self.expression_type(expression);
        // The ordinary typed backend already handles these primitive
        // values locally. Keep callable parameter/return admission separate.
        let scalar = ty.is_some_and(|ty| self.nullable_scalar_inner(ty));
        let value_or_exit = scalar || ty.is_some_and(|ty| self.unit(ty) || self.nothing(ty));
        match node.payload() {
            Expression::Literal(_) | Expression::Name => scalar,
            Expression::Group { expression } => self.linear_scalar_expression(*expression),
            Expression::Prefix { operand, .. } => scalar && self.linear_scalar_expression(*operand),
            Expression::Binary { left, right, .. } => {
                scalar
                    && self.linear_scalar_expression(*left)
                    && self.linear_scalar_expression(*right)
            }
            Expression::If {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                value_or_exit
                    && self.linear_scalar_expression(*condition)
                    && self.linear_scalar_statement(*then_branch)
                    && else_branch.is_none_or(|branch| self.linear_scalar_statement(branch))
            }
            Expression::Call { arguments, .. } => {
                value_or_exit
                    && arguments
                        .iter()
                        .all(|argument| self.linear_scalar_expression(argument.value))
            }
            Expression::Assignment {
                target,
                operator: AssignmentOperator::Assign,
                value,
                ..
            } => self.linear_scalar_expression(*target) && self.linear_scalar_expression(*value),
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
                    && self.linear_scalar_expression(*value)
            }
            Expression::Return { value, .. } => {
                value.is_none_or(|value| self.linear_scalar_expression(value))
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
        let Ok(node) = self.inputs.parsed.ast().statements().get(statement) else {
            return false;
        };
        match node.payload() {
            Statement::Block { elements } | Statement::ControlBody { elements } => elements
                .iter()
                .all(|element| self.linear_scalar_statement(*element)),
            Statement::While {
                condition, body, ..
            } => self.linear_scalar_expression(*condition) && self.linear_scalar_statement(*body),
            Statement::Loop { body, .. } => {
                self.inputs.typed.loop_falls_through(
                    lang_frontend::type_checking::UnitStatementId::new(
                        self.inputs.source_unit,
                        statement,
                    ),
                ) == Some(true)
                    && self.linear_scalar_statement(*body)
            }
            Statement::Expression { expression } => {
                self.linear_scalar_expression(*expression)
                    || self.literal_string_abort(*expression)
                    || crate::ssa::refine::nullable_when::static_output(
                        self.inputs,
                        *expression,
                        Some(UnitStatementId::new(self.inputs.source_unit, statement)),
                    )
                    .is_some()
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
                        if self.linear_scalar_expression(*initializer))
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
        if let Some(receiver) = self.inputs.non_completing_projection_receiver(id) {
            return self.expression(receiver);
        }
        let Some(descriptor) = self.inputs.typed.string_operation(id) else {
            return false;
        };
        let Some(effect) = self.inputs.owned.string_effect(id) else {
            return false;
        };
        if descriptor.kind() != StringOperationKind::Clone
            || descriptor.receiver_mode() != ParameterMode::Borrow
            || descriptor.result_mode() != ParameterMode::Value
            || effect.receiver() != descriptor.receiver()
            || effect.receiver_type() != descriptor.receiver_type()
            || effect.result_type() != descriptor.result_type()
            || effect.kind() != descriptor.kind()
            || descriptor.receiver().source_unit() != self.inputs.source_unit
        {
            return false;
        }
        let receiver = descriptor.receiver().expression();
        let receiver_ty = self.c(descriptor.receiver_type());
        let result_ty = self.c(descriptor.result_type());
        if descriptor.is_safe() {
            let Some(UnitTypeKind::Nullable(inner)) = self.kind(result_ty) else {
                return false;
            };
            let inner = self.c(*inner);
            if !self.string(inner) {
                return false;
            }
            let non_null = receiver_ty == inner;
            if !non_null && receiver_ty != result_ty {
                return false;
            }
            self.note_nullable(receiver_ty);
            self.note_nullable(result_ty);
            if non_null {
                return self.string_clone_receiver(expression, receiver, receiver_ty);
            }
            let root = self.ungrouped(receiver);
            if matches!(
                self.inputs
                    .parsed
                    .ast()
                    .expressions()
                    .get(root)
                    .map(|node| node.payload()),
                Ok(Expression::Name)
            ) && let Some(symbol) = self.reference(root)
                && self.parameter_mode(symbol) == Some(ParameterMode::Borrow)
            {
                let ok =
                    self.known.contains(&symbol) && self.inputs.is_nullable_string(receiver_ty);
                self.migrated |= ok;
                return ok;
            }
            let ok = self.expression(receiver);
            self.migrated |= ok;
            return ok;
        }
        if !self.string(receiver_ty) || !self.string(result_ty) {
            return false;
        }
        self.string_clone_receiver(expression, receiver, receiver_ty)
    }

    pub(super) fn string_clone_receiver(
        &mut self,
        expression: ExpressionId,
        receiver: ExpressionId,
        receiver_ty: UnitTypeId,
    ) -> bool {
        if self.borrowed_string_name(receiver)
            || self.borrowed_rc_payload(expression, receiver, receiver_ty)
            || self.borrowed_container_element(expression, receiver, receiver_ty)
        {
            self.migrated = true;
            return true;
        }
        if let Some(ok) = self.string_proof_operand(receiver) {
            self.migrated |= ok;
            return ok;
        }
        let temporary_parent = match self
            .inputs
            .shared_display_receiver(self.id(expression), self.id(receiver))
        {
            Some(lang_frontend::ownership_checking::UnitReceiverOwnershipTarget::Temporary(
                owner,
            )) => Some(*owner),
            _ => None,
        };
        let active_payload = self
            .inputs
            .typed
            .aggregate_projection(self.id(self.ungrouped(receiver)))
            .is_some_and(|field| {
                self.c(field.ty()) == receiver_ty && self.borrowed_enum_payload(field) == Some(true)
            });
        if active_payload
            || self.shared_field_read_type(receiver, temporary_parent) == Some(receiver_ty)
        {
            self.migrated = true;
            return true;
        }
        let ok = self.expression(receiver);
        self.migrated |= ok;
        ok
    }

    pub(super) fn operand(
        &mut self,
        binary: ExpressionId,
        expression: ExpressionId,
        string: bool,
    ) -> bool {
        if string {
            if self.borrowed_string_name(expression) {
                return true;
            }
            if let Some(ok) = self.string_proof_operand(expression) {
                return ok;
            }
            let root = self.id(self.ungrouped(expression));
            if let Some(field) = self.inputs.borrowed_case_field(root) {
                let admitted = self.borrowed_cases.contains(&field.case)
                    && self
                        .inputs
                        .shared_field_operand_target(binary, expression)
                        .is_some();
                self.migrated |= admitted;
                return admitted;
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
                        .is_some_and(|ty| self.string(ty))
                } else {
                    self.shared_field_read_type(expression, None)
                        .is_some_and(|ty| self.string(ty))
                };
                self.migrated |= admitted;
                return admitted;
            }
        }
        self.expression(expression)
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
        if ok && self.inputs.typed.nullable_when_use(id).is_some() {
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
        if let Some(field) = self.inputs.borrowed_case_field(id) {
            let active = self.borrowed_cases.contains(&field.case);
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
        let is_field = self.class_field(parent_ty, projection.field())
            || ((self.value_class(parent_ty) || self.move_value_class(parent_ty))
                && self.value_signature(parent_ty).is_some_and(|(nominal, _)| {
                    nominal
                        .fields()
                        .iter()
                        .any(|candidate| candidate.symbol() == projection.field())
                }));
        is_field.then_some(field_ty)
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

/// SPEC-0883 / SPEC-1314：`c.code`、`c?.code` 或 `Char(code)`。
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
