//! Diagnostic-only correlation of an adjacent nullable initializer and while.
use super::{Checker, State};
use crate::{
    ast::StatementId,
    name_resolution::UnitSymbolId,
    parser::{Expression, Item, LiteralKind, Statement, VariableKind},
    type_checking::UnitStatementId,
};

impl Checker<'_> {
    pub(in super::super) fn recognize_conditional_while(
        &self,
        previous: StatementId,
        current: StatementId,
        state: &State,
    ) -> Option<(UnitStatementId, UnitSymbolId)> {
        if !state.has_loop_escape_shadow() || state.inside_loop_escape_shadow() {
            return None;
        }
        let ast = self.parsed.ast();
        let Statement::While { condition, .. } = ast.statements().get(current).ok()?.payload()
        else {
            return None;
        };
        let Statement::LocalVariable { declaration } =
            ast.statements().get(previous).ok()?.payload()
        else {
            return None;
        };
        let Item::Variable {
            kind: VariableKind::Var,
            name,
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        let slot = *self.marker_symbol(*name)?;
        if !state.loop_escape_shadow.has_borrowed_seed(slot) {
            return None;
        }
        let Expression::If {
            condition: initial,
            else_branch: Some(other),
            ..
        } = ast.expressions().get(*initializer).ok()?.payload()
        else {
            return None;
        };
        let Statement::Expression { expression: empty } =
            ast.statements().get(*other).ok()?.payload()
        else {
            return None;
        };
        if !matches!(
            ast.expressions().get(*empty).ok()?.payload(),
            Expression::Literal(LiteralKind::Null)
        ) || self.stable_boolean_parameter(*condition)?
            != self.stable_boolean_parameter(*initial)?
        {
            return None;
        }
        Some((UnitStatementId::new(self.source_unit, current), slot))
    }
}
