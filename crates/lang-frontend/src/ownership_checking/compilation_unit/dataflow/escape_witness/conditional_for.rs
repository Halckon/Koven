//! Retain the actual zero-iteration arm of an adjacent, correlated List loop.
use super::{Checker, State, for_exit::MutableForExit};
use crate::{
    ast::{ExpressionId, StatementId},
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::OwnershipBindingKind,
    parser::{Expression, Statement},
    type_checking::{BuiltinType, UnitExpressionId, UnitStatementId, UnitTypeKind},
};

pub(in super::super) struct ConditionalForExit {
    statement: UnitStatementId,
    split: UnitExpressionId,
    loop_site: UnitStatementId,
    skip_arm: usize,
    skipped: Option<MutableForExit>,
}

impl ConditionalForExit {
    pub(in super::super) fn awaits_loop(&self, after: UnitStatementId) -> bool {
        self.statement == after && self.skipped.is_some()
    }
}

impl Checker<'_> {
    pub(in super::super) fn recognize_conditional_for(
        &self,
        statement: StatementId,
        following: Option<StatementId>,
        state: &State,
    ) -> Option<Box<ConditionalForExit>> {
        let loop_site = following?;
        let ast = self.parsed.ast();
        let Statement::For { source, .. } = ast.statements().get(loop_site).ok()?.payload() else {
            return None;
        };
        let Statement::Expression { expression: split } =
            ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        let Expression::If {
            condition: prior, ..
        } = ast.expressions().get(*split).ok()?.payload()
        else {
            return None;
        };
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = ast.expressions().get(*source).ok()?.payload()
        else {
            return None;
        };
        if state.inside_loop_escape_shadow()
            || !state.has_positive_mutable_escape()
            || self.stable_boolean_parameter(*condition)?
                != self.stable_boolean_parameter(*prior)?
        {
            return None;
        }
        let count = |arm| {
            let Statement::Expression { expression } = ast.statements().get(arm).ok()?.payload()
            else {
                return None;
            };
            self.nullable_witness_list_count(*expression)
        };
        let skip_arm = match (count(*then_branch)?, count(*other)?) {
            (0, 1) => 0,
            (1, 0) => 1,
            _ => return None,
        };
        Some(Box::new(ConditionalForExit {
            statement: UnitStatementId::new(self.source_unit, statement),
            split: self.unit_expression(*split),
            loop_site: UnitStatementId::new(self.source_unit, loop_site),
            skip_arm,
            skipped: None,
        }))
    }

    pub(super) fn stable_boolean_parameter(&self, id: ExpressionId) -> Option<UnitSymbolId> {
        let node = self.parsed.ast().expressions().get(id).ok()?;
        if !matches!(node.payload(), Expression::Name)
            || self.ordinary_condition_outcomes(id) != (true, true)
            || self
                .typed
                .expression_type(self.unit_expression(id))
                .and_then(|ty| self.typed.types().get(ty))
                != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
        {
            return None;
        }
        let symbol = self.reference_symbol(node.span())?;
        (self.symbol_kind(symbol) == Some(SymbolKind::ValueParameter)
            && self.bindings.get(&symbol)?.kind() == OwnershipBindingKind::Shared)
            .then_some(symbol)
    }

    pub(in super::super) fn observe_conditional_for_arm(
        &mut self,
        split: ExpressionId,
        arm: usize,
        state: Option<&State>,
    ) {
        let split = self.unit_expression(split);
        if let Some(site) = &mut self.conditional_for_escape
            && site.split == split
            && site.skip_arm == arm
        {
            site.skipped = state.map(State::mutable_for_exit);
        }
    }

    pub(in super::super) fn take_conditional_for_skip(
        &mut self,
        statement: StatementId,
    ) -> Option<Box<MutableForExit>> {
        let site = self.conditional_for_escape.as_mut()?;
        (site.loop_site == UnitStatementId::new(self.source_unit, statement))
            .then(|| site.skipped.take())
            .flatten()
            .map(Box::new)
    }
}
