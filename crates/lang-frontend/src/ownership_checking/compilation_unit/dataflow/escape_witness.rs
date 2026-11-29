//! Diagnostic-only alias provenance. Never a closure holder or loan proof.
use super::{Checker, State};

mod coverage;
mod loop_shadow;
pub(super) use loop_shadow::LoopEscapeShadow;
mod mutable;
use crate::{
    name_resolution::UnitSymbolId, ownership_checking::ClosureCaptureMode,
    type_checking::UnitExpressionId,
};
pub(super) use coverage::Coverage;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct EscapeWitnesses {
    pub(super) bindings: BTreeMap<UnitSymbolId, BTreeSet<UnitExpressionId>>,
    pub(super) known_bindings: BTreeSet<UnitSymbolId>,
    pub(super) coverage: BTreeMap<UnitExpressionId, Coverage>,
    pub(super) mutable_locals: BTreeSet<UnitSymbolId>,
    // Ordinary positive evidence may survive an opaque For. It never gives
    // that frame Known coverage or a mutable shadow publication permit.
    pub(super) opaque_for_positive: BTreeSet<UnitSymbolId>,
    pub(super) results: BTreeMap<UnitExpressionId, BTreeSet<UnitExpressionId>>,
}

static EMPTY_ESCAPE_WITNESSES: EscapeWitnesses = EscapeWitnesses {
    bindings: BTreeMap::new(),
    known_bindings: BTreeSet::new(),
    coverage: BTreeMap::new(),
    mutable_locals: BTreeSet::new(),
    opaque_for_positive: BTreeSet::new(),
    results: BTreeMap::new(),
};

#[derive(Clone, Debug, Default)]
pub(super) struct EscapeWitnessSlot(Option<Box<EscapeWitnesses>>);

impl PartialEq for EscapeWitnessSlot {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl Eq for EscapeWitnessSlot {}

impl std::ops::Deref for EscapeWitnessSlot {
    type Target = EscapeWitnesses;

    fn deref(&self) -> &Self::Target {
        self.0.as_deref().unwrap_or(&EMPTY_ESCAPE_WITNESSES)
    }
}

impl std::ops::DerefMut for EscapeWitnessSlot {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.0.get_or_insert_with(Default::default)
    }
}

impl EscapeWitnessSlot {
    pub(super) fn forget_expression(&mut self, expression: UnitExpressionId) {
        if let Some(facts) = self.0.as_mut() {
            facts.coverage.remove(&expression);
            facts.results.remove(&expression);
        }
    }

    pub(super) fn retain_bindings(&mut self, mut keep: impl FnMut(&UnitSymbolId) -> bool) {
        if let Some(facts) = self.0.as_mut() {
            facts.bindings.retain(|symbol, _| keep(symbol));
            facts.mutable_locals.retain(&mut keep);
            facts.opaque_for_positive.retain(&mut keep);
            facts.known_bindings.retain(&mut keep);
        }
    }

    pub(super) fn merge(&mut self, other: Self) {
        match (&mut self.0, other.0) {
            (Some(left), Some(right)) => left.merge(*right),
            (Some(left), None) => left.merge(EscapeWitnesses::default()),
            (left @ None, Some(right)) => {
                let mut merged = EscapeWitnesses::default();
                merged.merge(*right);
                if merged != EMPTY_ESCAPE_WITNESSES {
                    *left = Some(Box::new(merged));
                }
            }
            (None, None) => {}
        }
    }
}
impl EscapeWitnesses {
    pub(super) fn merge(&mut self, other: Self) {
        self.known_bindings
            .retain(|symbol| other.known_bindings.contains(symbol));
        for (expression, coverage) in other.coverage {
            self.coverage
                .entry(expression)
                .and_modify(|current| {
                    if coverage == Coverage::Unknown {
                        *current = Coverage::Unknown;
                    }
                })
                .or_insert(coverage);
        }
        let mutable_symbols: BTreeSet<_> = self
            .mutable_locals
            .union(&other.mutable_locals)
            .copied()
            .collect();
        self.mutable_locals
            .retain(|symbol| other.mutable_locals.contains(symbol));
        for (expression, witnesses) in other.results {
            self.results
                .entry(expression)
                .or_default()
                .extend(witnesses);
        }
        for (symbol, witnesses) in other.bindings {
            self.bindings.entry(symbol).or_default().extend(witnesses);
        }
        self.opaque_for_positive.extend(other.opaque_for_positive);
        for symbol in mutable_symbols.difference(&self.mutable_locals) {
            if !self.opaque_for_positive.contains(symbol) {
                self.bindings.remove(symbol);
            }
        }
    }
}
impl Checker<'_> {
    /// Freeze actual borrowed leaves while the formed environment graph still exists.
    /// Later source rebinding or cleanup must not change this diagnostic evidence.
    pub(super) fn freeze_escape_witnesses(
        &self,
        roots: impl IntoIterator<Item = UnitExpressionId>,
        state: &State,
    ) -> BTreeSet<UnitExpressionId> {
        state
            .closure_tree(roots)
            .into_iter()
            .filter(|lambda| {
                self.capture_index
                    .for_lambda(*lambda)
                    .any(|(_, capture)| capture.mode() == ClosureCaptureMode::Shared)
            })
            .collect()
    }
}

impl Checker<'_> {
    /// Check a successfully evaluated transfer, after the ordinary
    /// availability / ownership checks. A frozen witness need not still have
    /// a holder and never serves as a runtime ownership fact.
    pub(super) fn reject_result_escape_witness(
        &mut self,
        expression: crate::ast::ExpressionId,
        state: &State,
    ) -> Result<(), super::OwnershipCheckingError> {
        if let Some(witnesses) = state
            .escape_witnesses
            .results
            .get(&self.unit_expression(expression))
            && !witnesses.is_empty()
        {
            self.reject_borrowed_closure_roots(expression, state, witnesses.clone())?;
        }
        Ok(())
    }

    pub(super) fn escape_result_witnesses(
        &self,
        expression: crate::ast::ExpressionId,
        state: &State,
    ) -> Result<BTreeSet<UnitExpressionId>, super::OwnershipCheckingError> {
        use crate::parser::Expression;
        let result = |id| {
            state
                .escape_witnesses
                .results
                .get(&self.unit_expression(id))
                .cloned()
                .unwrap_or_default()
        };
        Ok(
            match self.parsed.ast().expressions().get(expression)?.payload() {
                Expression::Lambda { .. } => result(expression),
                Expression::Group { expression } => result(*expression),
                Expression::NonNullAssert { operand, .. } => result(*operand),
                Expression::Binary {
                    left,
                    operator: crate::parser::BinaryOperator::Elvis,
                    right,
                    ..
                } => {
                    let mut witnesses = result(*left);
                    witnesses.extend(result(*right));
                    witnesses
                }
                Expression::If {
                    then_branch,
                    else_branch,
                    ..
                } => {
                    let mut witnesses = self.escape_tail_witnesses(*then_branch, state)?;
                    if let Some(branch) = else_branch {
                        witnesses.extend(self.escape_tail_witnesses(*branch, state)?);
                    }
                    witnesses
                }
                Expression::When { entries, .. } => {
                    let mut witnesses = BTreeSet::new();
                    for entry in entries {
                        witnesses.extend(self.escape_tail_witnesses(entry.body, state)?);
                    }
                    witnesses
                }
                _ => BTreeSet::new(),
            },
        )
    }
    fn escape_tail_witnesses(
        &self,
        statement: crate::ast::StatementId,
        state: &State,
    ) -> Result<BTreeSet<UnitExpressionId>, super::OwnershipCheckingError> {
        use crate::parser::Statement;
        Ok(
            match self.parsed.ast().statements().get(statement)?.payload() {
                Statement::Expression { expression } => state
                    .escape_witnesses
                    .results
                    .get(&self.unit_expression(*expression))
                    .cloned()
                    .unwrap_or_default(),
                Statement::ControlBody { elements } | Statement::LambdaBody { elements } => {
                    match elements.last() {
                        Some(tail) => self.escape_tail_witnesses(*tail, state)?,
                        None => BTreeSet::new(),
                    }
                }
                _ => BTreeSet::new(),
            },
        )
    }
    pub(super) fn seed_capture_body_witness(
        &self,
        lambda: crate::ast::ExpressionId,
        capture: &crate::ownership_checking::UnitClosureCaptureDescriptor,
        entry_state: &State,
        body_state: &mut State,
    ) -> Result<(), super::OwnershipCheckingError> {
        use crate::{
            name_resolution::SymbolKind, ownership_checking::UnitClosureCaptureSource,
            parser::VariableKind,
        };
        if let UnitClosureCaptureSource::Symbol(symbol) = capture.source()
            && capture.mode() == ClosureCaptureMode::Owned
            && self.variable_kinds.get(&symbol) == Some(&VariableKind::Val)
            && self.symbol_kind(symbol) == Some(SymbolKind::Variable)
            && !self.loop_spans.contains(
                self.parsed,
                self.parsed.ast().expressions().get(lambda)?.span(),
            )
            && let Some(witnesses) = entry_state.escape_witnesses.bindings.get(&symbol)
            && !witnesses.is_empty()
        {
            body_state
                .escape_witnesses
                .bindings
                .insert(symbol, witnesses.clone());
        }
        Ok(())
    }

    pub(super) fn bind_escape_witness(
        &self,
        symbol: UnitSymbolId,
        initializer: crate::ast::ExpressionId,
        state: &mut State,
    ) -> Result<(), super::OwnershipCheckingError> {
        let expression = self.unit_expression(initializer);
        let span = self.parsed.ast().expressions().get(initializer)?.span();
        if !self.loop_spans.contains(self.parsed, span) {
            let witnesses = state
                .escape_witnesses
                .results
                .get(&expression)
                .cloned()
                .unwrap_or_default();
            if !witnesses.is_empty() {
                state.escape_witnesses.bindings.insert(symbol, witnesses);
            }
        }
        Ok(())
    }
}

mod conditional_for;
mod conditional_while;
pub(super) use conditional_for::ConditionalForExit;
mod for_exit;
pub(super) use for_exit::IterationWitness;

impl Checker<'_> {
    /// Classify only a direct, typed canonical List form and an ordinary
    /// positional 0/1 argument shape. No lookup or proof by callee spelling.
    pub(super) fn nullable_witness_list_count(
        &self,
        source: crate::ast::ExpressionId,
    ) -> Option<usize> {
        use crate::{
            parser::Expression,
            type_checking::{BuiltinType, UnitTypeKind},
        };
        let Expression::Call { arguments, .. } =
            self.parsed.ast().expressions().get(source).ok()?.payload()
        else {
            return None;
        };
        if arguments.len() > 1
            || arguments
                .iter()
                .any(|arg| arg.mode_marker.is_some() || arg.named_prefix.is_some())
        {
            return None;
        }
        let (_, element) = self
            .indexed_list_forms()?
            .get(&self.unit_expression(source))?
            .as_ref()?;
        if self.typed.types().get(*element) != Some(&UnitTypeKind::Builtin(BuiltinType::Int)) {
            return None;
        }
        if let [arg] = arguments.as_slice()
            && !matches!(
                self.parsed
                    .ast()
                    .expressions()
                    .get(arg.value)
                    .ok()?
                    .payload(),
                Expression::Literal(_)
            )
        {
            return None;
        }
        Some(arguments.len())
    }
}

#[cfg(test)]
mod tests;
