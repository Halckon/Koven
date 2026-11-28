//! Atomic checked ownership transaction for one named conditional Break body.
use super::drop_planner::finite_selected_loop_plan::{
    Collector, ScopedBreakReceipt, plan_conditional_break,
};
use super::*;
pub(super) mod reader_end;
use crate::{
    ownership_checking::CompilationUnitOwnership,
    type_checking::{UnitExpressionId, UnitItemId},
};
use reader_end::ReaderEnds;

pub(in super::super) struct Pending {
    receipt: ScopedBreakReceipt,
    readers: ReaderEnds,
    obstruction: Diagnostic,
}

/// One source-qualified lexical candidate. Discovery does not hold a diagnostic
/// or authorize the planner; the existing Checker collector must still match.
#[derive(Clone, Copy)]
pub(super) struct Candidate {
    owner: DeclarationId,
    item: UnitItemId,
    jump: UnitExpressionId,
}

impl Candidate {
    pub(super) fn select(
        inputs: &[SourceUnitInput<'_>],
        names: &CompilationUnitNames,
    ) -> Option<Self> {
        let inputs: std::collections::HashMap<_, _> = inputs
            .iter()
            .map(|input| (input.source_id(), input.parsed()))
            .collect();
        let units = names.index().source_units();
        let mut candidates = names
            .index()
            .declarations()
            .iter()
            .filter_map(|declaration| {
                let qualified = declaration.source_unit();
                let source = units.get(qualified.index())?;
                let parsed = inputs.get(&source.source_id())?;
                let jump = lexical_jump(parsed, declaration.root())?;
                Some(Self {
                    owner: declaration.id(),
                    item: UnitItemId::new(qualified, declaration.root()),
                    jump: UnitExpressionId::new(qualified, jump),
                })
            });
        candidates.next().filter(|_| candidates.next().is_none())
    }
}

fn lexical_jump(
    parsed: &crate::parser::ParsedFile,
    item: crate::ast::ItemId,
) -> Option<crate::ast::ExpressionId> {
    use crate::parser::{AssignmentOperator, Expression, FunctionForm, Item, Statement};
    let ast = parsed.ast();
    let expr = |id| ast.expressions().get(id).ok().map(|node| node.payload());
    let stmt = |id| ast.statements().get(id).ok().map(|node| node.payload());
    let Item::Function {
        form: FunctionForm::ImplicitUnitBlock(scope),
        ..
    } = ast.items().get(item).ok()?.payload()
    else {
        return None;
    };
    let Statement::Block { elements } = stmt(*scope)? else {
        return None;
    };
    let [_, provider, _] = elements.as_slice() else {
        return None;
    };
    let Statement::For { body, .. } = stmt(*provider)? else {
        return None;
    };
    let Statement::Block { elements } = stmt(*body)? else {
        return None;
    };
    let [assignment, jump] = elements.as_slice() else {
        return None;
    };
    let Statement::Expression {
        expression: assignment,
    } = stmt(*assignment)?
    else {
        return None;
    };
    let Expression::Assignment {
        operator: AssignmentOperator::Assign,
        value,
        ..
    } = expr(*assignment)?
    else {
        return None;
    };
    if !matches!(
        expr(*value)?,
        Expression::If {
            else_branch: Some(_),
            ..
        }
    ) {
        return None;
    }
    let Statement::Expression { expression: jump } = stmt(*jump)? else {
        return None;
    };
    matches!(expr(*jump)?, Expression::Break { .. }).then_some(*jump)
}

pub(super) fn arm(checker: &mut Checker<'_>, candidate: Option<Candidate>) {
    let Some(candidate) = candidate else { return };
    if candidate.item.source_unit() == checker.source_unit
        && checker.test_state.selected_owned_loop.is_none()
        && !checker.constant_control
        && let Ok(collector) = Collector::begin_break(
            checker,
            candidate.owner,
            candidate.item,
            candidate.jump.expression(),
        )
    {
        checker.test_state.conditional_break_requested = true;
        checker.test_state.selected_owned_loop = Some(Box::new(collector));
    }
}

pub(super) fn plan(
    checker: &mut Checker<'_>,
) -> Result<Option<drop_planner::Analysis>, OwnershipCheckingError> {
    let Some(ready) = checker
        .test_state
        .selected_owned_loop
        .take()
        .and_then(|collector| collector.finish().ok())
    else {
        return Ok(None);
    };
    if !checker.checker_deferred.is_empty()
        || !checker.typed.has_valid_type_facts()
        || !matches!(checker.diagnostics.as_slice(), [only]
            if only.code().to_string() == crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW
                && only.primary_span() == ready.obstruction)
    {
        return Ok(None);
    }
    let obstruction = checker.diagnostics.pop().expect("one actual obstruction");
    let planned = plan_conditional_break(checker, ready);
    match planned {
        Ok(result) => {
            let (receipt, residual) = result.into_partition();
            let provider = receipt.provider();
            if checker
                .iterations
                .get(&provider)
                .is_some_and(|template| receipt.authenticates_template(template))
                && !residual
                    .iterations
                    .iter()
                    .any(|plan| plan.descriptor().statement() == provider)
                && !residual
                    .iteration_required_exits
                    .iter()
                    .any(|(owner, _, _)| *owner == provider)
                && !residual
                    .iteration_owner_scopes
                    .iter()
                    .any(|(owner, _, _)| *owner == provider)
                && residual.deferred.is_empty()
            {
                if let Some(readers) =
                    ReaderEnds::collect(checker, &receipt, &residual.loan_action_observations)
                {
                    checker.iterations.remove(&provider);
                    checker.test_state.conditional_break_pending = Some(Box::new(Pending {
                        receipt,
                        readers,
                        obstruction,
                    }));
                    return Ok(Some(residual));
                }
            }
        }
        Err(_) => {}
    }
    checker.diagnostics.push(obstruction);
    Ok(None)
}

impl Pending {
    pub(super) fn veto_or_keep(
        self: Box<Self>,
        diagnostics: &mut Vec<Diagnostic>,
        healthy: bool,
    ) -> Option<Box<Self>> {
        if diagnostics.is_empty() && healthy {
            Some(self)
        } else {
            diagnostics.push(self.obstruction);
            None
        }
    }

    /// Audit the named partition while original qualified execution rows are
    /// still in raw dataflow. On failure return the original obstruction so
    /// the caller can take exactly the ordinary unsuccessful-analysis path.
    pub(in super::super) fn validate_raw(
        self: Box<Self>,
        raw: &super::Analysis,
        typed: &CompilationUnitTypes,
    ) -> Result<Box<Self>, Diagnostic> {
        let provider = self.receipt.provider();
        if !typed.has_valid_type_facts()
            || !self.receipt.owns_typed_identity(typed.analysis_owner())
            || !raw.diagnostics.is_empty()
            || !raw.deferred.is_empty()
            || !self
                .readers
                .calls_were_entered(|call| raw.callable_provenance.entered_calls.contains(&call))
            || !self
                .readers
                .revalidates(&self.receipt, &raw.loan_action_observations)
            || raw
                .iterations
                .iter()
                .chain(&raw.iteration_templates)
                .any(|row| row.descriptor().statement() == provider)
            || raw
                .iteration_required_exits
                .iter()
                .any(|(owner, _, _)| *owner == provider)
            || raw
                .iteration_owner_scopes
                .iter()
                .any(|(owner, _, _)| *owner == provider)
        {
            return Err(self.obstruction);
        }
        Ok(self)
    }

    // The aggregate remains private; validate only its real disjoint residual,
    // never return it as ValidatedCompilationUnitOwnership for the omitted root.
    pub(in super::super) fn audit_residual(
        self: Box<Self>,
        residual: CompilationUnitOwnership,
    ) -> Result<CompilationUnitOwnership, (Diagnostic, Box<CompilationUnitOwnership>)> {
        let provider = self.receipt.provider();
        if !self
            .receipt
            .owns_typed_identity(&residual.provenance.typed_analysis_owner)
            || !residual.diagnostics().is_empty()
            || !residual.has_valid_ownership_model()
            || !self
                .readers
                .revalidates(&self.receipt, residual.loan_action_observations())
            || residual
                .iteration_templates
                .iter()
                .any(|row| row.descriptor().statement() == provider)
            || residual
                .iterations()
                .iter()
                .any(|row| row.descriptor().statement() == provider)
        {
            return Err((self.obstruction, Box::new(residual)));
        }
        let residual = {
            let mut residual = residual;
            let Some(plan) = SealedConditionalBreak::from_checked(&self.receipt, &self.readers)
            else {
                return Err((self.obstruction, Box::new(residual)));
            };
            residual.conditional_break = Some(std::sync::Arc::new(plan));
            residual
        };
        Ok(residual)
    }
}

type Event = (
    crate::ownership_checking::UnitDropPoint,
    crate::ownership_checking::UnitIterationCleanupAction,
);
type Slots = (
    UnitExpressionId,
    UnitSymbolId,
    [UnitSymbolId; 2],
    UnitExpressionId,
    UnitExpressionId,
);

/// Read-only named body payload, copied out only after the complete source,
/// action identity, and residual validations. No analysis or owner facts.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::ownership_checking) struct SealedConditionalBreak {
    item: UnitItemId,
    jump: UnitExpressionId,
    slots: Slots,
    provider: crate::ownership_checking::UnitIterationOwnershipPlan,
    zero: [Event; 5],
    arms: [SealedArm; 2],
}

#[derive(Debug, PartialEq, Eq)]
struct SealedArm {
    capture: crate::ownership_checking::UnitClosureCaptureDescriptor,
    body: crate::type_checking::UnitStatementId,
    callable_type: crate::type_checking::UnitTypeId,
    target: DeclarationId,
    loan: crate::ownership_checking::UnitLoanFact,
    branch: crate::ownership_checking::UnitDropFact,
    prior: crate::ownership_checking::UnitDropFact,
    jump: [Event; 4],
    terminal: [Event; 3],
}

impl SealedConditionalBreak {
    fn from_checked(receipt: &ScopedBreakReceipt, readers: &ReaderEnds) -> Option<Self> {
        let arm = |side| {
            let (branch, prior, jump, terminal) = receipt.refine_taken(side)?;
            let (capture, body, callable_type, target, loan) = readers.refine_reader(side)?;
            Some(SealedArm {
                capture,
                body,
                callable_type,
                target,
                loan: loan.clone(),
                branch,
                prior,
                jump: jump.clone(),
                terminal: terminal.clone(),
            })
        };
        Some(Self {
            item: receipt.reader_formations().0,
            jump: receipt.refine_jump(),
            slots: receipt.refine_slots(),
            provider: receipt.refine_template().clone(),
            zero: receipt.refine_zero().clone(),
            arms: [arm(0)?, arm(1)?],
        })
    }

    pub(in crate::ownership_checking) fn item(&self) -> UnitItemId {
        self.item
    }

    pub(in crate::ownership_checking) fn inputs<'a>(
        &'a self,
        owned: &'a CompilationUnitOwnership,
        typed: &CompilationUnitTypes,
        item: UnitItemId,
    ) -> Option<ConditionalBreakInputs<'a>> {
        (self.item == item
            && std::sync::Arc::ptr_eq(
                typed.analysis_owner(),
                &owned.provenance.typed_analysis_owner,
            )
            && owned.diagnostics().is_empty()
            && owned.deferred().is_empty())
        .then_some(ConditionalBreakInputs { plan: self })
    }
}

/// Borrowed authenticated inputs for the exact conditional Break named route.
#[doc(hidden)]
pub struct ConditionalBreakInputs<'a> {
    plan: &'a SealedConditionalBreak,
}

impl ConditionalBreakInputs<'_> {
    /// Source-qualified original Break, not an exhaustion or generic jump.
    pub fn jump(&self) -> UnitExpressionId {
        self.plan.jump
    }

    /// Exact evaluated provider template; alternate exit streams are separate.
    pub fn provider(&self) -> &crate::ownership_checking::UnitIterationOwnershipPlan {
        &self.plan.provider
    }

    /// Original thin formation, holder, selected roots, exact RHS and final call.
    pub fn source_slots(
        &self,
    ) -> (
        UnitExpressionId,
        UnitSymbolId,
        [UnitSymbolId; 2],
        UnitExpressionId,
        UnitExpressionId,
    ) {
        self.plan.slots
    }

    /// The independent no-element exhaustion plus original thin terminal.
    pub fn zero(
        &self,
    ) -> &[(
        crate::ownership_checking::UnitDropPoint,
        crate::ownership_checking::UnitIterationCleanupAction,
    ); 5] {
        &self.plan.zero
    }

    /// One real selected branch's immutable reader and exact Break/terminal actions.
    pub fn taken(&self, side: usize) -> Option<ConditionalBreakArm<'_>> {
        let row = self.plan.arms.get(side)?;
        Some(ConditionalBreakArm {
            capture: row.capture,
            body: row.body,
            callable_type: row.callable_type,
            target: row.target,
            loan: &row.loan,
            branch: row.branch,
            prior: row.prior,
            jump: &row.jump,
            terminal: &row.terminal,
        })
    }
}

/// Same-analysis checked facts for one concrete callable and one real Break edge.
#[doc(hidden)]
pub struct ConditionalBreakArm<'a> {
    /// Source-qualified value captured by this concrete lambda.
    capture: crate::ownership_checking::UnitClosureCaptureDescriptor,
    /// Original visited reader thunk body.
    body: crate::type_checking::UnitStatementId,
    /// Source callable type, before concrete ABI representation.
    callable_type: crate::type_checking::UnitTypeId,
    /// Actual reader declaration verified by normal argument contracts.
    target: DeclarationId,
    /// Actual Shared loan whose Begin and own CallReturn End were checked.
    loan: &'a crate::ownership_checking::UnitLoanFact,
    /// Actual unselected backing retirement at branch exit.
    branch: crate::ownership_checking::UnitDropFact,
    /// Actual thin holder retirement after RHS.
    prior: crate::ownership_checking::UnitDropFact,
    /// Exact original Break cleanup records.
    jump: &'a [(
        crate::ownership_checking::UnitDropPoint,
        crate::ownership_checking::UnitIterationCleanupAction,
    ); 4],
    /// Exact selected lexical terminal cleanup records.
    terminal: &'a [(
        crate::ownership_checking::UnitDropPoint,
        crate::ownership_checking::UnitIterationCleanupAction,
    ); 3],
}

impl ConditionalBreakArm<'_> {
    /// Exact visited callable declaration and its capture layout.
    pub fn callable(
        &self,
    ) -> (
        crate::ownership_checking::UnitClosureCaptureDescriptor,
        crate::type_checking::UnitStatementId,
        crate::type_checking::UnitTypeId,
    ) {
        (self.capture, self.body, self.callable_type)
    }

    /// Direct reader and same-analysis acquired then ended Shared loan.
    pub fn reader(&self) -> (DeclarationId, &crate::ownership_checking::UnitLoanFact) {
        (self.target, self.loan)
    }

    /// Actual opposite-root and original thin holder drops on this arm.
    pub fn drops(
        &self,
    ) -> (
        crate::ownership_checking::UnitDropFact,
        crate::ownership_checking::UnitDropFact,
    ) {
        (self.branch, self.prior)
    }

    /// Exact taken Break event sequence and original lexical CallReturn.
    pub fn events(
        &self,
    ) -> (
        &[(
            crate::ownership_checking::UnitDropPoint,
            crate::ownership_checking::UnitIterationCleanupAction,
        ); 4],
        &[(
            crate::ownership_checking::UnitDropPoint,
            crate::ownership_checking::UnitIterationCleanupAction,
        ); 3],
    ) {
        (self.jump, self.terminal)
    }
}
