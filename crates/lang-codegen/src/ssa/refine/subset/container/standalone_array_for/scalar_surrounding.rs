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
