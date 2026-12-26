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

    /// An independently formed literal String crosses the ordinary provider
    /// without being touched until one authenticated synchronous Shared print
    /// retires it. This proof only supplements the scalar surrounding shape;
    /// the exact provider edges and all ordinary subset gates remain mandatory.
    pub(super) fn independent_held_string(
        &self,
        local: StatementId,
        observer: StatementId,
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
            let only = uses.next()?;
            if uses.next().is_some()
                || only.source_unit() != inputs.source_unit
                || only.span() != expected
                || expected.source_id() != scope.source_id()
            {
                return None;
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
