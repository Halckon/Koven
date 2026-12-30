//! Admission for subjectless when and its continuing branches.
use std::collections::{BTreeMap, BTreeSet};

use lang_frontend::{
    name_resolution::UnitSymbolId,
    parser::{WhenCondition, WhenEntry},
    source::Span,
    type_checking::{ParameterMode, UnitTypeId},
};

use super::Checker;

type ProofOrigins = BTreeMap<UnitSymbolId, Option<(usize, usize)>>;

impl Checker<'_, '_> {
    fn intersect_when_views(&self, intersection: &mut Option<ProofOrigins>, views: &ProofOrigins) {
        if let Some(intersection) = intersection {
            intersection.retain(|symbol, origin| match views.get(symbol) {
                Some(other) if origin == other => true,
                // Borrowed proofs from distinct edges are coalesced at the join.
                Some(_) if !self.owned_proof(*symbol) => {
                    *origin = None;
                    true
                }
                _ => false,
            });
        } else {
            *intersection = Some(views.clone());
        }
    }

    pub(in crate::ssa::refine::subset) fn subjectless_when(
        &mut self,
        ty: UnitTypeId,
        entries: &[WhenEntry],
        span: Span,
    ) -> bool {
        self.migrated = true;
        if !self.unit(ty) && !entries.iter().any(|entry| entry.else_span.is_some()) {
            return false;
        }
        self.note_owner_tails(ty, entries.iter().map(|entry| entry.body));
        let outer_views = self.view_symbols.clone();
        let mut unmatched_origins: ProofOrigins = outer_views
            .iter()
            .copied()
            .map(|symbol| (symbol, None))
            .collect();
        let mut continuing = None;
        let mut can_reach_entry = true;
        for (entry_index, entry) in entries.iter().enumerate() {
            if !can_reach_entry {
                break;
            }
            let is_else = entry.else_span.is_some();
            if is_else != entry.conditions.is_empty() {
                return false;
            }
            let mut matched = is_else.then(|| unmatched_origins.clone());
            for (alt_index, condition) in entry.conditions.iter().enumerate() {
                if !can_reach_entry {
                    break;
                }
                let WhenCondition::Expression(condition) = condition else {
                    return false;
                };
                let (yes, no) = self.condition_outcomes(*condition);
                can_reach_entry = no;
                let Some(mut proofs) = self.condition_proofs(*condition, [true, true]) else {
                    return false;
                };
                if let Some((symbol, edge)) = self.inputs.negated_rc_null_test(*condition)
                    && matches!(
                        self.parameter_mode(symbol),
                        None | Some(ParameterMode::Value)
                    )
                {
                    proofs[usize::from(edge)].insert(symbol);
                }
                let [when_false, when_true] = proofs;
                // Keep origins synced with views added or invalidated while evaluating the condition.
                unmatched_origins.retain(|symbol, _| self.view_symbols.contains(symbol));
                for &symbol in &self.view_symbols {
                    unmatched_origins
                        .entry(symbol)
                        .or_insert(Some((entry_index, alt_index)));
                }
                if yes {
                    let mut edge_origins = unmatched_origins.clone();
                    for symbol in when_true {
                        edge_origins
                            .entry(symbol)
                            .or_insert(Some((entry_index, alt_index)));
                    }
                    self.intersect_when_views(&mut matched, &edge_origins);
                }
                if no {
                    for symbol in when_false {
                        self.view_symbols.insert(symbol);
                        unmatched_origins
                            .entry(symbol)
                            .or_insert(Some((entry_index, alt_index)));
                    }
                }
            }
            if let Some(matched) = matched {
                if ty == self.inputs.return_type
                    && self.copyability_of(ty)
                        == lang_frontend::type_checking::Copyability::MoveOnly
                {
                    let tail = self.callable_branch_tail(entry.body);
                    self.owner_tails
                        .extend(tail.map(|tail| self.id(self.ungrouped(tail))));
                }
                let case_mark = self.borrowed_cases.len();
                if entry.conditions.len() == 1
                    && let WhenCondition::Expression(cond) = entry.conditions[0]
                {
                    self.borrowed_cases.extend(
                        self.inputs
                            .borrowed_if_cases(cond)
                            .into_iter()
                            .map(|(_, case)| case),
                    );
                }
                let matched_symbols: BTreeSet<UnitSymbolId> = matched.keys().copied().collect();
                let unmatched_views = std::mem::replace(&mut self.view_symbols, matched_symbols);
                let body_ok = self.statement(entry.body);
                self.borrowed_cases.truncate(case_mark);
                if !body_ok {
                    return false;
                }
                if self.statement_may_continue(entry.body) {
                    let mut body_origins = matched;
                    body_origins.retain(|symbol, _| self.view_symbols.contains(symbol));
                    for &symbol in &self.view_symbols {
                        body_origins.entry(symbol).or_insert(None);
                    }
                    self.intersect_when_views(&mut continuing, &body_origins);
                }
                self.view_symbols = unmatched_views;
            }
            can_reach_entry &= !is_else;
        }
        if can_reach_entry {
            unmatched_origins.retain(|symbol, _| self.view_symbols.contains(symbol));
            self.intersect_when_views(&mut continuing, &unmatched_origins);
        }
        self.view_symbols = continuing
            .map(|origins| origins.into_keys().collect::<BTreeSet<_>>())
            .unwrap_or_else(|| outer_views.clone())
            .into_iter()
            .filter(|symbol| {
                outer_views.contains(symbol)
                    || match self.parameter_mode(*symbol) {
                        Some(ParameterMode::Borrow | ParameterMode::Inout) => self
                            .inputs
                            .nullable_handle_narrowing_used_after(*symbol, span),
                        None | Some(ParameterMode::Value) => {
                            self.inputs.owned_narrowing_used_after(*symbol, span)
                        }
                    }
            })
            .collect();
        true
    }
}
