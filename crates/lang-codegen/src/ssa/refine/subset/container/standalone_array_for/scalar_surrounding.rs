//! Route anchor for a scalar local initialized before, and replaced after,
//! one literal Array provider. The ordinary checker still validates all body
//! expressions, and the existing exact provider exit proof closes its owner.
use super::Checker;
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::SymbolKind,
    parser::{AssignmentOperator, Expression, Item, NameMarker, Statement, VariableKind},
    type_checking::Copyability,
};

impl Checker<'_, '_> {
    pub(super) fn scalar_slot_around_array(
        &self,
        prefix: StatementId,
        replacement: StatementId,
        returned: StatementId,
    ) -> bool {
        let checked = || -> Option<()> {
            let ast = self.inputs.parsed.ast();
            let Statement::LocalVariable { declaration } =
                ast.statements().get(prefix).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable {
                kind: VariableKind::Var,
                name: NameMarker::Present(name_span),
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            let Statement::Expression { expression } =
                ast.statements().get(replacement).ok()?.payload()
            else {
                return None;
            };
            let Expression::Assignment {
                target,
                operator: AssignmentOperator::Assign,
                value,
                ..
            } = ast.expressions().get(*expression).ok()?.payload()
            else {
                return None;
            };
            let Statement::Expression {
                expression: return_expression,
            } = ast.statements().get(returned).ok()?.payload()
            else {
                return None;
            };
            let Expression::Return {
                value: Some(return_value),
                ..
            } = ast.expressions().get(*return_expression).ok()?.payload()
            else {
                return None;
            };
            let symbol = self.reference(*target)?;
            let ty = self.symbol_type(symbol)?;
            let declared = self
                .inputs
                .names
                .names()
                .source_units()
                .get(symbol.source_unit().index())?
                .resolution()
                .symbols()
                .get(symbol.symbol().index())?;
            // Symbol IDs and actual declaration span, never source name spelling.
            // An identically named block local cannot qualify the outer slot.
            if symbol.source_unit() != self.inputs.source_unit
                || declared.kind() != SymbolKind::Variable
                || declared.span() != *name_span
                || !self.known.contains(&symbol)
                || self.parameter_mode(symbol).is_some()
                || !self.scalar(ty)
                || self.copyability_of(ty) != Copyability::Copyable
                || self.c(self.inputs.return_type) != ty
                || !matches!(
                    ast.expressions().get(*target).ok()?.payload(),
                    Expression::Name
                )
                || !matches!(
                    ast.expressions().get(*return_value).ok()?.payload(),
                    Expression::Name
                )
                || self.reference(*return_value) != Some(symbol)
                || ![*initializer, *target, *value, *return_value]
                    .iter()
                    .all(|&part| {
                        self.expression_type(part) == Some(ty) && self.plain_scalar_value(part)
                    })
                || self
                    .inputs
                    .typed
                    .expression_falls_through(self.id(*return_expression))
                    != Some(false)
            {
                return None;
            }
            let assignment = self.inputs.typed.assignment(self.id(*expression))?;
            (assignment.expression() == self.id(*expression)
                && assignment.target() == self.id(*target)
                && assignment.value() == self.id(*value)
                && assignment.operator() == AssignmentOperator::Assign
                && self.c(assignment.target_type()) == ty
                && assignment.falls_through())
            .then_some(())
        };
        checked().is_some()
    }

    /// An independently formed literal String crosses the ordinary provider.
    /// The old single suffix print is unchanged. The one bounded in-loop
    /// print must independently end its child loan without retiring the owner.
    /// Exact provider edges and all ordinary subset gates remain mandatory.
    pub(super) fn independent_held_string(
        &self,
        local: StatementId,
        observer: StatementId,
        statement: StatementId,
        plan: &lang_frontend::ownership_checking::UnitIterationOwnershipPlan,
    ) -> bool {
        use lang_frontend::{
            name_resolution::UnitReferenceTarget, ownership_checking::UnitDropTarget,
            parser::StringPart, type_checking::ExpressionCategory,
        };
        let checked = || -> Option<()> {
            let inputs = self.inputs;
            if inputs.function_item.is_none()
                || inputs.receiver.is_some()
                || inputs.static_self.is_some()
                || inputs.borrow_return.is_some()
                || inputs.carrier_return.is_some()
                || !inputs.substitutions.is_empty()
            {
                return None;
            }
            let ast = inputs.parsed.ast();
            let Statement::LocalVariable { declaration } =
                ast.statements().get(local).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable {
                kind: VariableKind::Val,
                name: NameMarker::Present(name),
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            let Expression::String { parts, .. } =
                ast.expressions().get(*initializer).ok()?.payload()
            else {
                return None;
            };
            let id = self.id(*initializer);
            let ty = self.expression_type(*initializer)?;
            if !self.string(ty)
                || self.copyability_of(ty) != Copyability::MoveOnly
                || !parts.iter().all(|part| matches!(part, StringPart::Text(_)))
                || inputs.typed.expression_category(id) != Some(ExpressionCategory::Temporary)
                || inputs.typed.expression_falls_through(id) != Some(true)
            {
                return None;
            }
            let (symbol, argument) = self.closed_string_print_receipt(observer, *name, ty)?;
            if !self.known.contains(&symbol) || self.parameter_mode(symbol).is_some() {
                return None;
            }
            let scope = inputs.scope_span()?;
            let names = inputs.names.names();
            let units = names.index().source_units();
            let unit = units.get(inputs.source_unit.index())?;
            let refs = names.references();
            // Range only this function in the canonical source-qualified
            // reference order, not every declaration in the compilation unit.
            let start = refs.partition_point(|reference| {
                let r = &units[reference.source_unit().index()];
                (r.key(), reference.span().start(), reference.span().end())
                    < (unit.key(), scope.start(), scope.start())
            });
            let end = refs[start..].partition_point(|reference| {
                let r = &units[reference.source_unit().index()];
                (r.key(), reference.span().start(), reference.span().end())
                    <= (unit.key(), scope.end(), scope.end())
            });
            let expected = ast.expressions().get(argument.expression()).ok()?.span();
            let mut uses = refs[start..start + end]
                .iter()
                .filter(|reference| reference.target() == &UnitReferenceTarget::Symbol(symbol));
            let first = uses.next()?;
            let matches = |source_unit, actual, span: lang_frontend::source::Span| {
                source_unit == inputs.source_unit
                    && actual == span
                    && span.source_id() == scope.source_id()
            };
            match uses.next() {
                None if matches(first.source_unit(), first.span(), expected) => (),
                Some(last)
                    if uses.next().is_none()
                        && matches(last.source_unit(), last.span(), expected) =>
                {
                    let inner = self.held_child_print(statement, plan, *name, ty, symbol)?;
                    let inner_span = ast.expressions().get(inner.expression()).ok()?.span();
                    if !matches(first.source_unit(), first.span(), inner_span)
                        || inner_span.end() >= expected.start()
                    {
                        return None;
                    }
                }
                _ => return None,
            }
            // The shared print receipt checks its own exact CallReturn row.
            // Reject any competing owner drop somewhere else in this scope.
            let drops = inputs.owned.drops();
            let rows =
                inputs
                    .drop_index?
                    .candidates(inputs.names, inputs.source_unit, scope, drops)?;
            (rows
                .into_iter()
                .filter(|&ordinal| {
                    drops
                        .get(ordinal)
                        .is_some_and(|drop| drop.target() == UnitDropTarget::Named(symbol))
                })
                .count()
                == 1)
                .then_some(())
        };
        checked().is_some()
    }

    /// Authenticate exactly one actual held print in the two-print literal Array
    /// loop, independently of its position; the other prints the provider binding.
    fn held_child_print(
        &self,
        statement: StatementId,
        plan: &lang_frontend::ownership_checking::UnitIterationOwnershipPlan,
        name: lang_frontend::source::Span,
        ty: lang_frontend::type_checking::UnitTypeId,
        held: lang_frontend::name_resolution::UnitSymbolId,
    ) -> Option<lang_frontend::type_checking::UnitExpressionId> {
        use lang_frontend::{
            ownership_checking::{UnitDropPoint, UnitIterationSourceAccess, UnitLoanTarget},
            parser::StringPart,
            type_checking::{
                BuiltinType, ContainerConstructionKind, IterationProvider, ParameterMode,
                SequentialContainerKind, UnitSequentialIterationBinding, UnitStatementId,
            },
        };
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let Statement::For { source, body, .. } = ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        let desc = plan.descriptor();
        let UnitSequentialIterationBinding::Name(element) = desc.binding() else {
            return None;
        };
        if desc.statement() != UnitStatementId::new(inputs.source_unit, statement)
            || desc.source() != self.id(*source)
            || desc.provider() != IterationProvider::Sequential(SequentialContainerKind::Array)
            || self.c(desc.element_type()) != ty
            || plan.source_access() != UnitIterationSourceAccess::Temporary
            || plan.source() != Some(&UnitLoanTarget::Temporary(desc.source()))
            || *element == held
        {
            return None;
        }
        let Expression::Call { arguments, .. } = ast.expressions().get(*source).ok()?.payload()
        else {
            return None;
        };
        let [literal] = arguments.as_slice() else {
            return None;
        };
        let constructor = inputs.typed.container_construction(desc.source())?;
        if constructor.kind() != ContainerConstructionKind::ListForm
            || constructor.container() != SequentialContainerKind::Array
            || constructor.parameter_modes() != [ParameterMode::Value]
            || !matches!(ast.expressions().get(literal.value).ok()?.payload(),
                Expression::String { parts } if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
        {
            return None;
        }
        let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let [prefix, guard] = elements.as_slice() else {
            return None;
        };
        if !matches!(
            ast.statements().get(*prefix).ok()?.payload(),
            Statement::LocalVariable { .. }
        ) {
            return None;
        }
        let stmt_expr = |stmt| match ast.statements().get(stmt).ok()?.payload() {
            Statement::Expression { expression } => Some(*expression),
            _ => None,
        };
        let Expression::If {
            condition,
            then_branch,
            else_branch: None,
            ..
        } = ast.expressions().get(stmt_expr(*guard)?).ok()?.payload()
        else {
            return None;
        };
        if !matches!(
            self.expression_type(*condition)
                .and_then(|ty| self.kind(ty)),
            Some(lang_frontend::type_checking::UnitTypeKind::Builtin(
                BuiltinType::Boolean
            ))
        ) {
            return None;
        }
        let Statement::ControlBody { elements } =
            ast.statements().get(*then_branch).ok()?.payload()
        else {
            return None;
        };
        let [first, second] = elements.as_slice() else {
            return None;
        };
        let (provider_print, held_print, receipt) = match (
            self.authenticated_string_print_loan(*first, name, ty),
            self.authenticated_string_print_loan(*second, name, ty),
        ) {
            (Some(receipt), None) => (*second, *first, receipt),
            (None, Some(receipt)) => (*first, *second, receipt),
            _ => return None,
        };
        let provider = stmt_expr(provider_print)?;
        let Expression::Call { arguments, .. } = ast.expressions().get(provider).ok()?.payload()
        else {
            return None;
        };
        let [arg] = arguments.as_slice() else {
            return None;
        };
        if !matches!(
            ast.expressions().get(arg.value).ok()?.payload(),
            Expression::Name
        ) || self.reference(arg.value) != Some(*element)
            || !inputs
                .typed
                .call(self.id(provider))
                .is_some_and(|call| call.prints_line() && !call.aborts())
        {
            return None;
        }
        let (symbol, argument, call) = receipt;
        let index = inputs.drop_index?;
        if symbol != held
            || call != self.id(stmt_expr(held_print)?)
            || !index
                .emission_rows(UnitDropPoint::CallReturn(call), inputs.owned.drops())
                .is_empty()
        {
            return None;
        }
        Some(argument)
    }

    /// Shape only: exclude calls, owners and nested control flow from the
    /// surrounding expressions. The ordinary checker authenticates operators.
    fn plain_scalar_value(&self, expression: ExpressionId) -> bool {
        if self
            .inputs
            .typed
            .expression_falls_through(self.id(expression))
            != Some(true)
            || !self
                .expression_type(expression)
                .is_some_and(|ty| self.scalar(ty))
        {
            return false;
        }
        let Ok(node) = self.inputs.parsed.ast().expressions().get(expression) else {
            return false;
        };
        match node.payload() {
            Expression::Literal(_) => true,
            Expression::Name => self.reference(expression).is_some(),
            Expression::Group { expression } => self.plain_scalar_value(*expression),
            Expression::Prefix { operand, .. } => self.plain_scalar_value(*operand),
            Expression::Binary { left, right, .. } => {
                self.plain_scalar_value(*left) && self.plain_scalar_value(*right)
            }
            _ => false,
        }
    }
}
