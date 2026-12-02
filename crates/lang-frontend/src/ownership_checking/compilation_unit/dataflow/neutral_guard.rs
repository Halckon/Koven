//! Bounded ordinary Boolean guard evidence. Admission is not evidence of evaluation.
use super::{Checker, ExpressionUse, Flows, OwnershipCheckingError, State};
use crate::{
    ast::ExpressionId,
    name_resolution::{SymbolKind, UnitSymbolId},
    parser::{BinaryOperator, Expression, LiteralKind},
    type_checking::{BuiltinType, UnitExpressionId, UnitTypeKind},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct GuardCandidate {
    pub(super) guard: UnitExpressionId,
    pub(super) read: UnitExpressionId,
    pub(super) selector: UnitSymbolId,
}

/// The comparison was evaluated with both successors available and did not
/// change the ownership state shared by those successors.
pub(super) struct NeutralGuard(GuardCandidate);

pub(super) struct GuardEvaluation {
    pub(super) flows: Flows,
    pub(super) entry: Option<State>,
    pub(super) exact: Option<NeutralGuard>,
    legacy_prefix_unchanged: bool,
}

impl GuardEvaluation {
    // Legacy no-carry checks keep their existing broader input policy. A
    // speculative custody consumer must use the exact token, never this fallback.
    pub(super) fn preserves_legacy_prefix(&self, guard: UnitExpressionId) -> bool {
        self.exact.as_ref().is_some_and(|proof| proof.proves(guard)) || self.legacy_prefix_unchanged
    }
}

impl NeutralGuard {
    pub(super) fn proves(&self, guard: UnitExpressionId) -> bool {
        self.0.guard == guard
    }

    #[cfg(test)]
    pub(super) fn matches(&self, candidate: GuardCandidate) -> bool {
        self.0 == candidate
    }
}

/// Track at most one observation at the authored If in a bounded scope.
pub(super) struct ExactGuardScope {
    control: UnitExpressionId,
    guard: UnitExpressionId,
    seen: bool,
    proof: Option<NeutralGuard>,
}

impl Checker<'_> {
    /// Expose only the exact scoped result, not arbitrary guard facts. The caller
    /// can stage custody separately and commit only on a returned token.
    pub(super) fn with_exact_guard<T>(
        &mut self,
        control: UnitExpressionId,
        guard: UnitExpressionId,
        run: impl FnOnce(&mut Self) -> Result<T, OwnershipCheckingError>,
    ) -> Result<(T, Option<NeutralGuard>), OwnershipCheckingError> {
        let scoped = (control.source_unit() == self.source_unit
            && guard.source_unit() == self.source_unit)
            .then_some(ExactGuardScope {
                control,
                guard,
                seen: false,
                proof: None,
            });
        let previous = std::mem::replace(&mut self.exact_guard_scope, scoped);
        let result = run(self);
        let scoped = std::mem::replace(&mut self.exact_guard_scope, previous);
        result.map(|value| (value, scoped.and_then(|scope| scope.proof)))
    }

    pub(super) fn observes_exact_guard(
        &self,
        control: ExpressionId,
        condition: ExpressionId,
    ) -> bool {
        self.exact_guard_scope.as_ref().is_some_and(|scope| {
            scope.control == self.unit_expression(control)
                && scope.guard == self.unit_expression(condition)
        })
    }

    pub(super) fn record_exact_guard(
        &mut self,
        control: ExpressionId,
        condition: ExpressionId,
        proof: Option<NeutralGuard>,
    ) {
        if !self.observes_exact_guard(control, condition) {
            return;
        }
        let guard = self.unit_expression(condition);
        #[cfg(test)]
        let proof = proof.filter(|_| !REJECT_EXACT_GUARD.with(|flag| flag.replace(false)));
        let scope = self
            .exact_guard_scope
            .as_mut()
            .expect("matching guard scope");
        // A replay is ambiguous even when its result matches the first evaluation.
        scope.proof = if scope.seen {
            None
        } else {
            proof.filter(|proof| proof.proves(guard))
        };
        scope.seen = true;
    }
}

impl Checker<'_> {
    pub(super) fn neutral_guard_candidate(&self, guard: ExpressionId) -> Option<GuardCandidate> {
        // Keep constant capability and actual flow effects separate.
        if self.constant_control || self.ordinary_condition_outcomes(guard) != (true, true) {
            return None;
        }
        let ast = self.parsed.ast().expressions();
        let typed_boolean = |expr| {
            let id = self.unit_expression(expr);
            self.typed.expression_falls_through(id) == Some(true)
                && self
                    .typed
                    .expression_type(id)
                    .and_then(|ty| self.typed.types().get(ty))
                    == Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
        };
        let ungroup = |mut expr| {
            loop {
                if !typed_boolean(expr) {
                    return None;
                }
                match ast.get(expr).ok()?.payload() {
                    Expression::Group { expression } => expr = *expression,
                    _ => return Some(expr),
                }
            }
        };
        let root = ungroup(guard)?;
        let read = match ast.get(root).ok()?.payload() {
            Expression::Name => root,
            Expression::Binary {
                left,
                operator: BinaryOperator::Equal | BinaryOperator::NotEqual,
                right,
                ..
            } => {
                let left = ungroup(*left)?;
                let right = ungroup(*right)?;
                let literal = |expr| {
                    matches!(
                        ast.get(expr).ok().map(|node| node.payload()),
                        Some(Expression::Literal(LiteralKind::Boolean(_)))
                    )
                };
                match (literal(left), literal(right)) {
                    (true, false) => right,
                    (false, true) => left,
                    _ => return None,
                }
            }
            _ => return None,
        };
        let node = ast.get(read).ok()?;
        if !matches!(node.payload(), Expression::Name) {
            return None;
        }
        let selector = self.reference_symbol(node.span())?;
        if selector.source_unit() != self.source_unit
            || self.symbol_kind(selector) != Some(SymbolKind::ValueParameter)
        {
            return None;
        }
        Some(GuardCandidate {
            guard: self.unit_expression(guard),
            read: self.unit_expression(read),
            selector,
        })
    }

    /// The first computed guard used by bounded custody continuations:
    /// resolved ungrouped Boolean parameter on the left, literal true on the right.
    pub(super) fn exact_true_comparison_guard(
        &self,
        expression: ExpressionId,
    ) -> Option<GuardCandidate> {
        let candidate = self.neutral_guard_candidate(expression)?;
        let ast = self.parsed.ast().expressions();
        let Expression::Binary {
            left,
            operator: BinaryOperator::Equal,
            right,
            ..
        } = ast.get(expression).ok()?.payload()
        else {
            return None;
        };
        (candidate.read == self.unit_expression(*left)
            && matches!(
                ast.get(*right).ok()?.payload(),
                Expression::Literal(LiteralKind::Boolean(true))
            ))
        .then_some(candidate)
    }

    /// Evaluate this exact authored guard once. The candidate, diagnostics
    /// checkpoint and pre/post state all belong to this single evaluation;
    /// callers cannot confirm a reservation with arbitrary or replayed flows.
    pub(super) fn evaluate_guard_once(
        &mut self,
        guard: ExpressionId,
        state: State,
        observe: bool,
    ) -> Result<GuardEvaluation, OwnershipCheckingError> {
        let entry = observe.then(|| self.resource_snapshot(&state));
        let candidate = observe
            .then(|| self.neutral_guard_candidate(guard))
            .flatten();
        let diagnostics = self.diagnostics.len();
        let flows = self.check_expression(guard, state, ExpressionUse::Read)?;
        let unchanged = entry
            .as_ref()
            .is_some_and(|entry| self.prefix_unchanged(entry, &flows));
        let exact = candidate
            .filter(|_| unchanged && self.diagnostics.len() == diagnostics)
            .map(NeutralGuard);
        Ok(GuardEvaluation {
            flows,
            entry,
            exact,
            legacy_prefix_unchanged: candidate.is_none() && unchanged,
        })
    }
}

#[cfg(test)]
thread_local! {
    static REJECT_EXACT_GUARD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(super) fn reject_actual_guard_for_test<T>(run: impl FnOnce() -> T) -> T {
    assert!(!REJECT_EXACT_GUARD.with(|flag| flag.replace(true)));
    let result = run();
    assert!(
        !REJECT_EXACT_GUARD.with(|flag| flag.replace(false)),
        "the actual authenticated guard must be reached"
    );
    result
}
