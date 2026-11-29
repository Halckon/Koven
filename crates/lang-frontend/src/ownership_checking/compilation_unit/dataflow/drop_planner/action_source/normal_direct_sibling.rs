//! One-way, same-frame transfer after a witnessed normal lexical close.
use super::super::{DropPlanner, OwnedValue};
use super::*;
use crate::ast::{ExpressionId, StatementId};
use crate::parser::{Expression, Statement};
use crate::type_checking::{
    BuiltinType, CallableResultSource, ParameterMode, UnitCallTarget, UnitExpressionId,
    UnitStatementId, UnitTypeKind,
};
// Owns one continuation; the surrounding statement traversal, not source-span
// ordering, supplies its actual next sibling and records normal completion.
pub(super) struct NormalDirectSibling {
    parent: UnitStatementId,
    depth: usize,
    backing: OwnedValue,
    parent_end: ActionHandle,
    delivery: Option<(UnitStatementId, UnitExpressionId, UnitExpressionId)>,
    taken: bool,
}

pub(super) fn expression(planner: &DropPlanner<'_, '_>, stmt: StatementId) -> Option<ExpressionId> {
    match planner
        .checker
        .parsed
        .ast()
        .statements()
        .get(stmt)
        .ok()?
        .payload()
    {
        Statement::Expression { expression } => Some(*expression),
        _ => None,
    }
}

pub(super) fn name(
    planner: &DropPlanner<'_, '_>,
    expression: ExpressionId,
) -> Option<UnitSymbolId> {
    let node = planner
        .checker
        .parsed
        .ast()
        .expressions()
        .get(expression)
        .ok()?;
    matches!(node.payload(), Expression::Name)
        .then(|| planner.checker.reference_symbol(node.span()))
        .flatten()
}

impl NormalDirectSibling {
    pub(super) fn new(
        parent: UnitStatementId,
        depth: usize,
        backing: OwnedValue,
        parent_end: ActionHandle,
    ) -> Self {
        Self {
            parent,
            depth,
            backing,
            parent_end,
            delivery: None,
            taken: false,
        }
    }
    /// Only the surrounding sequence's next real child may arm the witness.
    pub(super) fn offer(
        &mut self,
        planner: &DropPlanner<'_, '_>,
        parent: UnitStatementId,
        stmt: StatementId,
    ) -> bool {
        if self.delivery.is_some()
            || parent != self.parent
            || planner.scope_depth != self.depth
            || planner.owner_branch_depth != 0
        {
            return false;
        }
        self.delivery = self.resolve_delivery(planner, stmt);
        self.delivery.is_some()
    }

    fn resolve_delivery(
        &self,
        planner: &DropPlanner<'_, '_>,
        stmt: StatementId,
    ) -> Option<(UnitStatementId, UnitExpressionId, UnitExpressionId)> {
        let checker = planner.checker;
        let call = expression(planner, stmt)?;
        let Expression::Call { arguments, .. } =
            checker.parsed.ast().expressions().get(call).ok()?.payload()
        else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let call = checker.unit_expression(call);
        let typed = checker.typed.call(call)?;
        let [formal] = typed.arguments() else {
            return None;
        };
        (name(planner, argument.value)? == self.backing.symbol
            && argument.named_prefix.is_none()
            && argument.mode_marker.is_none()
            && formal.argument_index() == 0
            && formal.parameter_index() == 0
            && formal.mode() == ParameterMode::Value
            && !formal.crosses_thread()
            && matches!(typed.target(), UnitCallTarget::Declaration(_))
            && typed.receiver().is_none()
            && !typed.aborts()
            && typed.result_source() == CallableResultSource::Owned
            && checker.typed.types().get(typed.return_type())
                == Some(&UnitTypeKind::Builtin(BuiltinType::Unit)))
        .then_some((
            UnitStatementId::new(call.source_unit(), stmt),
            call,
            checker.unit_expression(argument.value),
        ))
    }

    pub(super) fn observe_take(
        &mut self,
        operand: UnitExpressionId,
        value: &OwnedValue,
        actions: &ActionSource,
    ) -> bool {
        let Some((_, _, expected)) = self.delivery else {
            return true;
        };
        if operand != expected && value.symbol != self.backing.symbol {
            return true;
        }
        if operand != expected
            || value != &self.backing
            || self.taken
            || !self
                .parent_end
                .precedes(&actions.finite_cleanup_checkpoint())
        {
            return false;
        }
        self.taken = true;
        true
    }

    pub(super) fn running(&self, stmt: UnitStatementId) -> bool {
        self.delivery
            .is_some_and(|(expected, _, _)| expected == stmt)
    }

    pub(super) fn finish(
        self,
        continues: bool,
    ) -> Option<(UnitSymbolId, UnitExpressionId, UnitExpressionId)> {
        let (_, call, operand) = self.delivery?;
        (continues && self.taken).then_some((self.backing.symbol, call, operand))
    }
}
