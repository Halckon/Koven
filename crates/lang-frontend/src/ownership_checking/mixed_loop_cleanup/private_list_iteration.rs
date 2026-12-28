//! One original completed sequence, not a template or ordinary Unit authority.
use super::*;
use crate::{
    name_resolution::SourceUnitId,
    ownership_checking::{
        UnitIterationCleanupAction as Action, UnitIterationExitKind as Exit,
        UnitIterationOwnershipPlan, UnitIterationSourceAccess,
    },
    type_checking::{UnitCallTarget, UnitSequentialIterationBinding},
};

#[derive(Debug)]
pub(in crate::ownership_checking) struct CheckedPrivateListIteration {
    owner: UnitItemId,
    helper: DeclarationId,
    forward: UnitExpressionId,
    body: UnitStatementId,
    plan: UnitIterationOwnershipPlan,
}

impl CheckedPrivateListIteration {
    pub(super) fn helper_declaration(&self) -> DeclarationId {
        self.helper
    }

    pub(in crate::ownership_checking) fn new(
        owner: UnitItemId,
        helper: DeclarationId,
        forward: UnitExpressionId,
        body: UnitStatementId,
        plan: &UnitIterationOwnershipPlan,
        original_drops: &[UnitDropFact],
    ) -> Option<Self> {
        let row = Self {
            owner,
            helper,
            forward,
            body,
            plan: plan.clone(),
        };
        row.checked_actions(original_drops).then_some(row)
    }

    fn checked_actions(&self, original_drops: &[UnitDropFact]) -> bool {
        let source = self.owner.source_unit();
        let descriptor = self.plan.descriptor();
        let statement = descriptor.statement();
        let UnitSequentialIterationBinding::Name(symbol) = descriptor.binding() else {
            return false;
        };
        let [fallthrough, exhaustion] = self.plan.exits() else {
            return false;
        };
        let at_fallthrough = UnitDropPoint::AfterStatement(self.body);
        let at_exhaustion = UnitDropPoint::LoopExit(statement);
        self.body.source_unit() == source
            && self.forward.source_unit() == source
            && statement.source_unit() == source
            && descriptor.source().source_unit() == source
            && symbol.source_unit() == source
            && self.plan.source_access() == UnitIterationSourceAccess::Shared
            && self
                .plan
                .bindings()
                .iter()
                .map(|binding| binding.symbol())
                .eq([*symbol])
            && fallthrough.kind() == Exit::Fallthrough
            && fallthrough.point() == at_fallthrough
            && fallthrough.actions()
                == [
                    Action::EndBinding {
                        statement,
                        symbol: *symbol,
                    },
                    Action::EndElement(statement),
                ]
            && exhaustion.kind() == Exit::Exhaustion
            && exhaustion.point() == at_exhaustion
            && exhaustion.actions()
                == [
                    Action::FinishProvider(statement),
                    Action::EndSource(statement),
                ]
            && !original_drops
                .iter()
                .any(|row| row.point() == at_fallthrough || row.point() == at_exhaustion)
    }

    pub(super) fn at_hop(
        &self,
        owner: UnitItemId,
        helper: DeclarationId,
        forward: UnitExpressionId,
        statement: UnitStatementId,
    ) -> Option<&UnitIterationOwnershipPlan> {
        (self.owner == owner
            && self.helper == helper
            && self.forward == forward
            && self.plan.descriptor().statement() == statement)
            .then_some(&self.plan)
    }

    pub(super) fn matches(
        &self,
        typed: &CompilationUnitTypes,
        rejected: SourceUnitId,
        ordinary_drops: &[UnitDropFact],
    ) -> bool {
        let statement = self.plan.descriptor().statement();
        self.owner.source_unit() != rejected
            && self.checked_actions(ordinary_drops)
            && typed.sequential_iteration(statement) == Some(self.plan.descriptor())
            && typed.call(self.forward).is_some_and(|call| {
                call.instance().target() == UnitCallTarget::Declaration(self.helper)
            })
    }
}
