//! Observe only a completed direct List provider owned by an actual private body.
use super::*;
use crate::{
    name_resolution::{DeclarationId, DeclarationVisibility},
    ownership_checking::{
        UnitDropFact, UnitIterationOwnershipPlan, UnitLoanTarget,
        mixed_loop_cleanup::CheckedPrivateListIteration,
    },
    type_checking::{IterationProvider, SequentialContainerKind, UnitCallTarget, UnitItemId},
};

#[derive(Default)]
pub(super) enum Site {
    #[default]
    Empty,
    One {
        owner: UnitItemId,
        provider: UnitStatementId,
        body: UnitStatementId,
    },
    Ambiguous,
}

impl DropPlanner<'_, '_> {
    pub(super) fn observe_private_list_iteration(&mut self, item: ItemId, body: StatementId) {
        let Some(capture) = self.checker.mixed_loop else {
            return;
        };
        if !self
            .checker
            .names
            .index()
            .source_units()
            .get(self.checker.source_unit.index())
            .is_some_and(|source| capture.permits_private_list_source(source.source_id()))
        {
            return;
        }
        let ast = self.checker.parsed.ast();
        let Ok(block) = ast.statements().get(body) else {
            return;
        };
        let Statement::Block { elements } = block.payload() else {
            return;
        };
        let [_, provider, _] = elements.as_slice() else {
            return;
        };
        let Ok(statement) = ast.statements().get(*provider) else {
            return;
        };
        let Statement::For { body, .. } = statement.payload() else {
            return;
        };
        let source = self.checker.source_unit;
        let provider = UnitStatementId::new(source, *provider);
        let owner = UnitItemId::new(source, item);
        if !self.planned_iterations.contains(&provider)
            || !self.checker.iterations.get(&provider).is_some_and(|plan| {
                plan.descriptor().provider()
                    == IterationProvider::Sequential(SequentialContainerKind::List)
            })
            || self.checker.private_list_forward(owner).is_none()
        {
            return;
        }
        self.private_list_iteration = if matches!(self.private_list_iteration, Site::Empty) {
            Site::One {
                owner,
                provider,
                body: UnitStatementId::new(source, *body),
            }
        } else {
            Site::Ambiguous
        };
    }
}

impl Site {
    pub(super) fn complete(
        &self,
        checker: &Checker<'_>,
        iterations: &[UnitIterationOwnershipPlan],
        original_drops: &[UnitDropFact],
    ) -> Option<CheckedPrivateListIteration> {
        let &Self::One {
            owner,
            provider,
            body,
        } = self
        else {
            return None;
        };
        let (helper, forward, formal) = checker.private_list_forward(owner)?;
        let mut rows = iterations
            .iter()
            .filter(|row| row.descriptor().statement() == provider);
        let plan = rows.next()?;
        let template = checker.iterations.get(&provider)?;
        if rows.next().is_some()
            || plan.descriptor() != template.descriptor()
            || plan.source_kind() != template.source_kind()
            || plan.source_access() != template.source_access()
            || plan.bindings() != template.bindings()
            || !matches!(plan.source(), Some(UnitLoanTarget::Place(place))
                if place.is_root() && place.root() == formal)
        {
            return None;
        }
        CheckedPrivateListIteration::new(owner, helper, forward, body, plan, original_drops)
    }
}

impl Checker<'_> {
    // Identify the real private target and the typed direct edge from a trusted
    // extension body. Names and source paths do not confer authority.
    fn private_list_forward(
        &self,
        owner: UnitItemId,
    ) -> Option<(DeclarationId, UnitExpressionId, UnitSymbolId)> {
        let ast = self.parsed.ast();
        let unmodified = |mut item| -> Option<ItemId> {
            while let Item::Modified { declaration, .. } = ast.items().get(item).ok()?.payload() {
                item = *declaration;
            }
            Some(item)
        };
        let declarations = self.names.index().declarations();
        let mut helper = declarations.iter().filter(|row| {
            row.source_unit() == owner.source_unit()
                && row.visibility() == DeclarationVisibility::Private
                && unmodified(row.root()) == Some(owner.item())
        });
        let declaration = helper.next()?.id();
        if helper.next().is_some() {
            return None;
        }
        let signature = self
            .typed
            .signatures()
            .declaration(declaration)?
            .callable()?;
        let [source, initial, operation] = signature.parameters() else {
            return None;
        };
        if signature.receiver().is_some()
            || source.mode() != ParameterMode::Borrow
            || initial.mode() != ParameterMode::Value
            || operation.mode() != ParameterMode::Borrow
        {
            return None;
        }
        let mut forwards = declarations.iter().filter_map(|outer| {
            if outer.source_unit() != owner.source_unit() {
                return None;
            }
            let signature = self
                .typed
                .signatures()
                .declaration(outer.id())?
                .callable()?;
            signature.trusted_extension()?;
            let Item::Function {
                form:
                    FunctionForm::Explicit {
                        body: FunctionBody::Expression { expression, .. },
                        ..
                    },
                ..
            } = ast.items().get(unmodified(outer.root())?).ok()?.payload()
            else {
                return None;
            };
            let forward = UnitExpressionId::new(owner.source_unit(), *expression);
            (self.typed.call(forward)?.instance().target()
                == UnitCallTarget::Declaration(declaration))
            .then_some(forward)
        });
        let forward = forwards.next()?;
        (forwards.next().is_none()).then_some((declaration, forward, source.symbol()?))
    }
}
