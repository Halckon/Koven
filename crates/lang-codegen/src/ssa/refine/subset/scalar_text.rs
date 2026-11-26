//! Subset rules for integer intrinsics (`inv`, checked conversions), prefix `+`/`-`,
//! `IntRange`/`LongRange` value operations, and `String.clone()` (SPEC-0371).
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    parser::{
        AssignmentOperator, BinaryOperator, Expression, Item, LiteralKind, PrefixOperator,
        Statement, StringPart, VariableKind,
    },
    type_checking::{
        BuiltinType, IntegerOperationKind, ParameterMode, StringOperationKind, UnitExpressionId,
        UnitTypeId, UnitTypeKind,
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
            && self
                .inputs
                .parameters
                .iter()
                .zip(&self.inputs.modes)
                .all(|(symbol, mode)| {
                    matches!(mode, ParameterMode::Value | ParameterMode::Borrow)
                        && self.symbol_type(*symbol).is_some_and(|ty| self.scalar(ty))
                })
            && (self.scalar(self.inputs.return_type) || self.unit(self.inputs.return_type))
            && match self.inputs.body {
                RefineBody::Expression(expression) => self.linear_scalar_expression(expression),
                RefineBody::Block(statement) => self.linear_scalar_statement(statement),
                RefineBody::Lambda(_) => false,
            }
    }

    /// An empty ordinary sink needs only the already checked entry drop.
    pub(super) fn empty_owned_class_sink(&self) -> bool {
        use lang_frontend::{
            ownership_checking::{OwnershipBindingKind, UnitDropPoint, UnitDropTarget},
            type_checking::UnitItemId,
        };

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
        if !self.class(ty)
            || inputs.typed.is_resource_type(ty) != Some(false)
            || !matches!(self.kind(ty), Some(UnitTypeKind::Nominal { arguments, .. }) if arguments.is_empty())
        {
            return false;
        }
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
            drop.target() == UnitDropTarget::Named(*parameter) && !drop.is_conditional_temporary()
        }) && entry.next().is_none()
    }

    /// Direct owner transfer requires no ambient route trigger. The
    /// ordinary body/signature and drop checks remain authoritative.
    pub(super) fn direct_owned_parameter_identity(&self) -> bool {
        use lang_frontend::{
            ownership_checking::OwnershipBindingKind, type_checking::ExpressionCategory,
        };

        let inputs = self.inputs;
        let RefineBody::Expression(expression) = inputs.body else {
            return false;
        };
        let [parameter] = inputs.parameters.as_slice() else {
            return false;
        };
        if inputs.function_item.is_none()
            || inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || inputs.modes.as_slice() != [ParameterMode::Value]
            || inputs.owned.binding_kind(*parameter) != Some(OwnershipBindingKind::Owned)
            || self.reference(expression) != Some(*parameter)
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
        let Some(original) = inputs.typed.symbol_type(*parameter) else {
            return false;
        };
        let concrete = inputs.return_type;
        if inputs.typed.expression_type(self.id(expression)) != Some(original)
            || self.symbol_type(*parameter) != Some(concrete)
        {
            return false;
        }
        if inputs.substitutions.is_empty() {
            return original == concrete && self.string(concrete);
        }
        let Some(UnitTypeKind::TypeParameter(type_parameter)) = inputs.typed.types().get(original)
        else {
            return false;
        };
        inputs.substitutions.len() == 1
            && inputs.substitutions.get(type_parameter) == Some(&concrete)
            && self.class(concrete)
            && inputs.typed.is_resource_type(concrete) == Some(false)
            && matches!(inputs.typed.types().get(concrete),
                Some(UnitTypeKind::Nominal { arguments, .. }) if arguments.is_empty()
            )
    }

    /// Use the ordinary String binary emitter without an unrelated route trigger.
    /// Imported operands are only shared reads, and each declared input participates.
    pub(super) fn closed_string_binary_return(&self) -> bool {
        use lang_frontend::ownership_checking::OwnershipBindingKind;

        let inputs = self.inputs;
        let RefineBody::Expression(expression) = inputs.body else {
            return false;
        };
        if inputs.function_item.is_none()
            || inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || inputs.parameters.len() > 2
            || inputs.parameters.len() != inputs.modes.len()
            || !inputs
                .modes
                .iter()
                .all(|mode| *mode == ParameterMode::Borrow)
            || !inputs.parameters.iter().all(|symbol| {
                self.symbol_type(*symbol).is_some_and(|ty| self.string(ty))
                    && inputs.owned.binding_kind(*symbol) == Some(OwnershipBindingKind::Shared)
            })
            || self.expression_type(expression) != Some(inputs.return_type)
        {
            return false;
        }
        let expressions = inputs.parsed.ast().expressions();
        let Ok(node) = expressions.get(expression) else {
            return false;
        };
        let Expression::Binary {
            left,
            operator,
            right,
            ..
        } = node.payload()
        else {
            return false;
        };
        let borrowed = !inputs.parameters.is_empty();
        let result_ok = match operator {
            BinaryOperator::Add => self.string(inputs.return_type),
            BinaryOperator::Equal | BinaryOperator::NotEqual if borrowed => matches!(
                self.kind(inputs.return_type),
                Some(UnitTypeKind::Builtin(BuiltinType::Boolean))
            ),
            _ => false,
        };
        let mut used = [None, None];
        result_ok
            && [*left, *right]
                .into_iter()
                .enumerate()
                .all(|(index, operand)| {
                    if self
                        .expression_type(operand)
                        .is_none_or(|ty| !self.string(ty))
                    {
                        return false;
                    }
                    let source = if borrowed {
                        self.ungrouped(operand)
                    } else {
                        operand
                    };
                    expressions
                        .get(source)
                        .is_ok_and(|node| match node.payload() {
                            Expression::String { parts, .. } => {
                                parts.iter().all(|part| matches!(part, StringPart::Text(_)))
                            }
                            Expression::Name if borrowed => {
                                used[index] = self.reference(source);
                                used[index]
                                    .is_some_and(|symbol| inputs.parameters.contains(&symbol))
                            }
                            _ => false,
                        })
                })
            && inputs
                .parameters
                .iter()
                .all(|symbol| used.contains(&Some(*symbol)))
    }

    /// Restrict shape, not semantics: typed facts and the normal Checker validate each node.
    fn linear_scalar_expression(&self, expression: ExpressionId) -> bool {
        let Ok(node) = self.inputs.parsed.ast().expressions().get(expression) else {
            return false;
        };
        let ty = self.expression_type(expression);
        let scalar = ty.is_some_and(|ty| self.scalar(ty));
        let value_or_exit =
            ty.is_some_and(|ty| self.scalar(ty) || self.unit(ty) || self.nothing(ty));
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

    fn linear_scalar_statement(&self, statement: StatementId) -> bool {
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
            Statement::Expression { expression } => self.linear_scalar_expression(*expression),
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
        let kind_ok = match descriptor.kind() {
            IntegerOperationKind::Invert => receiver_ty == result_ty,
            IntegerOperationKind::CheckedConvert => true,
        };
        let ok = descriptor.expression() == id
            && descriptor.receiver().source_unit() == self.inputs.source_unit
            && self.integer_type(receiver_ty)
            && self.integer_type(result_ty)
            && kind_ok
            && self.expression_type_of(descriptor.receiver()) == Some(receiver_ty)
            && self.expression_type(expression) == Some(result_ty)
            && crate::ssa::integer::intrinsic_receiver_matches(
                self.inputs.parsed,
                expression,
                descriptor.receiver().expression(),
            )
            && self.expression(descriptor.receiver().expression());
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
            || !self.string(self.c(descriptor.receiver_type()))
            || !self.string(self.c(descriptor.result_type()))
        {
            return false;
        }
        let receiver = descriptor.receiver().expression();
        let receiver_ty = self.c(descriptor.receiver_type());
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
        if self.shared_field_read_type(receiver, None) == Some(receiver_ty) {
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

    pub(super) fn string_equality_operand(
        &mut self,
        binary: ExpressionId,
        expression: ExpressionId,
    ) -> bool {
        let Some(ty) = self.expression_type(expression) else {
            return false;
        };
        if !self.inputs.is_nullable_string(ty) {
            return self.operand(binary, expression, true);
        }
        self.note_nullable(ty);
        let root = self.ungrouped(expression);
        if let Some(symbol) = self.direct_place_symbol(root)
            && self.symbol_type(symbol) == Some(ty)
            && self.borrowed_nullable_presence(symbol, ty) == Some(true)
        {
            return self.known.contains(&symbol);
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
            self.string_when_reads.insert(id);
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
                } else if temporary_parent == Some(self.id(self.ungrouped(receiver_expr))) {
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
        };
        if supported {
            self.migrated = true;
        }
        supported
    }
}

pub(in crate::ssa::refine) mod control;
