//! Source-qualified selection and atomic planner boundary for one finite cohort.
use super::{
    Checker, CompilationUnitNames, DeclarationId, Diagnostic, OwnershipCheckingError,
    SourceUnitInput,
    drop_planner::{
        self,
        finite_selected_loop_plan::{Collector, Plan, Ready},
    },
};
use crate::{
    parser::{Expression, FunctionForm, Item, ParsedFile, Statement},
    type_checking::UnitItemId,
};
use std::cell::RefCell;

#[derive(Default)]
pub(super) struct CheckerMode {
    ready: RefCell<Option<Ready>>,
    obstruction: Option<Diagnostic>,
}

#[derive(Clone, Copy)]
pub(super) struct Candidate {
    declaration: DeclarationId,
    item: UnitItemId,
    jump: Option<crate::type_checking::UnitExpressionId>,
}

pub(super) struct Completed {
    plan: Plan,
    obstruction: Diagnostic,
}

impl Completed {
    // All other checked sources retain their ordinary coverage and can veto
    // the same transaction. Restore its own exact diagnostic before the
    // normal global clearing gates if any unrelated source already declined.
    pub(super) fn publish(
        self,
        diagnostics: &mut Vec<Diagnostic>,
        no_deferred: bool,
    ) -> Option<Plan> {
        if diagnostics.is_empty() && no_deferred {
            Some(self.plan)
        } else {
            diagnostics.push(self.obstruction);
            None
        }
    }
}

// One bounded, conservative lexical pass over all actual checked sources.
// Coarse collisions refuse both; the selected checker still authenticates the
// entire typed lexical/capture proof before collecting any action.
pub(super) fn select_if_needed(
    inputs: &[SourceUnitInput<'_>],
    names: &CompilationUnitNames,
    has_captures: bool,
) -> Option<Candidate> {
    if !has_captures {
        return None;
    }
    let inputs = inputs
        .iter()
        .map(|input| (input.source_id(), input.parsed()))
        .collect::<std::collections::HashMap<_, _>>();
    let source_roots = names
        .index()
        .source_units()
        .iter()
        .filter_map(|source| {
            let parsed = *inputs.get(&source.source_id())?;
            Some((
                source.id(),
                (
                    parsed,
                    parsed
                        .roots()
                        .iter()
                        .map(|root| root.index())
                        .collect::<std::collections::BTreeSet<_>>(),
                ),
            ))
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut natural = None;
    let mut explicit = None;
    let mut explicit_collision = false;
    for declaration in names.index().declarations() {
        let Some((parsed, roots)) = source_roots.get(&declaration.source_unit()) else {
            continue;
        };
        if !roots.contains(&declaration.root().index()) {
            continue;
        }
        let Some(jump) = potential_site(parsed, declaration.root()) else {
            continue;
        };
        let item = UnitItemId::new(declaration.source_unit(), declaration.root());
        let jump =
            jump.map(|id| crate::type_checking::UnitExpressionId::new(item.source_unit(), id));
        let candidate = Candidate {
            declaration: declaration.id(),
            item,
            jump,
        };
        if jump.is_some() {
            explicit_collision |= explicit.replace(candidate).is_some();
        } else if natural.replace(candidate).is_some() {
            return None;
        }
    }
    // Don't let a new lexical lookalike disqualify an existing natural route.
    // Only one distinct explicit candidate may arm when no natural route was selected.
    natural.or(if explicit_collision { None } else { explicit })
}

fn potential_site(
    parsed: &ParsedFile,
    root: crate::ast::ItemId,
) -> Option<Option<crate::ast::ExpressionId>> {
    (|| {
        let ast = parsed.ast();
        let Item::Function {
            form: FunctionForm::ImplicitUnitBlock(scope),
            parameters,
            extension_receiver: None,
            type_parameters,
            ..
        } = ast.items().get(root).ok()?.payload()
        else {
            return None;
        };
        if parameters.len() != 3 || !type_parameters.is_empty() {
            return None;
        }
        let Statement::Block { elements } = ast.statements().get(*scope).ok()?.payload() else {
            return None;
        };
        let [first, provider, tail] = elements.as_slice() else {
            return None;
        };
        if !matches!(
            ast.statements().get(*first).ok()?.payload(),
            Statement::LocalVariable { .. }
        ) || !matches!(
            ast.statements().get(*tail).ok()?.payload(),
            Statement::LocalVariable { .. }
        ) {
            return None;
        }
        let Statement::For { body, .. } = ast.statements().get(*provider).ok()?.payload() else {
            return None;
        };
        let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let (inner, jump) = match elements.as_slice() {
            [inner] => (inner, None),
            [inner, end] => {
                let Statement::Expression { expression } =
                    ast.statements().get(*end).ok()?.payload()
                else {
                    return None;
                };
                if !matches!(
                    ast.expressions().get(*expression).ok()?.payload(),
                    Expression::Continue { .. }
                ) {
                    return None;
                }
                (inner, Some(*expression))
            }
            _ => return None,
        };
        let Statement::Expression { expression } = ast.statements().get(*inner).ok()?.payload()
        else {
            return None;
        };
        let Expression::Assignment { value, .. } =
            ast.expressions().get(*expression).ok()?.payload()
        else {
            return None;
        };
        matches!(
            ast.expressions().get(*value).ok()?.payload(),
            Expression::If {
                else_branch: Some(_),
                ..
            }
        )
        .then_some(jump)
    })()
}

// End the candidate setup frame before recursive ordinary checking.
#[inline(never)]
pub(super) fn arm(
    checker: &mut Checker<'_>,
    candidate: Option<Candidate>,
    #[cfg(test)] policy: super::super::finite_route::TestPolicy,
) {
    #[cfg(test)]
    let candidate = candidate.filter(|_| {
        !matches!(
            policy,
            super::super::finite_route::TestPolicy::DisableCandidate
        )
    });
    let Some(candidate) =
        candidate.filter(|candidate| candidate.item.source_unit() == checker.source_unit)
    else {
        return;
    };
    let collector = if let Some(jump) = candidate.jump {
        Collector::begin_continue(
            checker,
            candidate.declaration,
            candidate.item,
            jump.expression(),
        )
    } else {
        Collector::begin(checker, candidate.declaration, candidate.item)
    };
    if let Ok(collector) = collector {
        checker.test_state.finite_mode = Some(CheckerMode::default());
        checker.test_state.selected_owned_loop = Some(Box::new(collector));
    }
}

// Settle before any candidate effect leaves its ordinary checker/planner.
// On failure restore the exact original diagnostic and return the same
// diagnosed DropPlanner baseline as Checker::run, with no partial publication.
#[inline(never)]
pub(super) fn settle(
    checker: &mut Checker<'_>,
    drops: &mut drop_planner::Analysis,
    #[cfg(test)] policy: super::super::finite_route::TestPolicy,
) -> Result<Option<Completed>, OwnershipCheckingError> {
    let Some(plan) = drops.finite_loop.take() else {
        return Ok(None);
    };
    let obstruction = checker
        .test_state
        .finite_mode
        .as_mut()
        .and_then(|mode| mode.obstruction.take())
        .ok_or(OwnershipCheckingError::MismatchedCompilationUnitTypes)?;
    let provider = plan.provider();
    #[cfg(test)]
    if matches!(
        policy,
        super::super::finite_route::TestPolicy::RemoveMirrorDrop
    ) {
        let ord = drops
            .drops
            .iter()
            .position(|row| *row == plan.retire_first())
            .expect("actual prior retirement before corrupting mirror");
        drops.drops.remove(ord);
    }
    // The generic residual validators have no other iteration/map or
    // primitive obligations in this first scoped route. Anything else keeps
    // the normal diagnostic rather than skipping other coverage.
    let eligible = checker.diagnostics.is_empty()
        && checker.checker_deferred.is_empty()
        && drops.deferred.is_empty()
        && checker.typed.has_valid_type_facts()
        && !checker.constant_control
        && checker.ownership_primitives.is_empty()
        && checker.field_replacements.is_empty()
        && checker.map_iterations.is_empty()
        && drops.map_iterations.is_empty()
        && !checker
            .typed
            .map_iterations()
            .iter()
            .any(|row| row.statement().source_unit() == checker.source_unit)
        && checker.iterations.len() == 1
        && checker.iterations.get(&provider) == plan.provider_template();
    let mut projection = super::super::finite_route::Projection {
        iterations: &mut drops.iterations,
        iteration_required_exits: &mut drops.iteration_required_exits,
        iteration_owner_scopes: &mut drops.iteration_owner_scopes,
        iteration_loan_ends: &drops.iteration_loan_ends,
        iteration_conditional_scopes: &drops.iteration_conditional_scopes,
        conditional_receiver_drops: &drops.conditional_receiver_drops,
        drops: &mut drops.drops,
    };
    if eligible && projection.partition(&plan) {
        checker.iterations.remove(&provider);
        return Ok(Some(Completed { plan, obstruction }));
    }
    checker.diagnostics.push(obstruction);
    *drops = drop_planner::Analysis::default();
    Ok(None)
}

pub(super) fn finish_obstruction(checker: &mut Checker<'_>, obstruction: Diagnostic, valid: bool) {
    if valid && let Some(mode) = checker.test_state.finite_mode.as_mut() {
        mode.obstruction = Some(obstruction);
    } else {
        checker.diagnostics.push(obstruction);
    }
}

// The original obstruction is held, never recoded. No pending authority
// exists for ordinary inputs, and any additional diagnostic/deferral denies.
pub(super) fn hold_obstruction(checker: &mut Checker<'_>) -> Option<Diagnostic> {
    let mode = checker.test_state.finite_mode.as_mut()?;
    let ready = checker
        .test_state
        .selected_owned_loop
        .take()?
        .finish()
        .ok()?;
    if !checker.checker_deferred.is_empty()
        || !checker.typed.has_valid_type_facts()
        || !std::sync::Arc::ptr_eq(checker.typed.analysis_owner(), &ready.owner)
        || !matches!(checker.diagnostics.as_slice(), [only]
            if only.code().to_string() == crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW
                && only.primary_span() == ready.obstruction)
    {
        return None;
    }
    *mode.ready.get_mut() = Some(ready);
    checker.diagnostics.pop()
}

pub(super) fn take_ready(checker: &Checker<'_>) -> Option<Ready> {
    checker
        .test_state
        .finite_mode
        .as_ref()?
        .ready
        .borrow_mut()
        .take()
}
