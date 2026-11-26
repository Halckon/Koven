//! Scoped plans for the exact immutable formation, one take, and terminal named call.
mod nested_choice;
mod owned;
mod previous_pick;
pub(in crate::ownership_checking::compilation_unit) use nested_choice::Receipt as NestedReceipt;
pub(in crate::ownership_checking::compilation_unit) use owned::Receipt as OwnedReceipt;
pub(in crate::ownership_checking::compilation_unit) use previous_pick::Receipt as PreviousPickReceipt;

use super::super::{Checker, conditional_alias::Witness};
use super::{
    DropPlanner, ExpressionId, OwnedValue, PlannerDropFact, PlannerDropPoint, PlannerDropTarget,
    StatementId, UnitSymbolId, ValueState, owner_cleanup::OwnerTeardown,
};
use crate::{
    ownership_checking::{
        UnitClosureCaptureSource, UnitDropFact, UnitDropPoint, UnitDropTarget,
        UnitIterationCleanupAction as Action, UnitLoanFact,
    },
    type_checking::UnitExpressionId,
};
use std::collections::BTreeMap;

pub(super) struct Plans<'a> {
    sites: super::PlannerIndex<BTreeMap<usize, &'a Witness>>,
    current: Option<Box<Current<'a>>>,
    pub(super) nested: nested_choice::Plans<'a>,
    pub(super) owning: owned::Plans<'a>,
    pub(super) previous_pick: previous_pick::Plans<'a>,
    pub(super) complete: BTreeMap<UnitExpressionId, Option<Receipt>>,
}

struct Current<'a> {
    witness: &'a Witness,
    armed: Option<usize>,
    arms: [Option<Formation>; 2],
    first: Option<OwnedValue>,
    taken: bool,
    chosen: Option<OwnedValue>,
    view_end: Option<UnitLoanFact>,
    invalid: bool,
}

struct Formation {
    identity: UnitExpressionId,
    origins: [crate::source::Span; 2],
    rows: Option<[UnitDropFact; 2]>,
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Receipt {
    pub(in crate::ownership_checking::compilation_unit) witness: Witness,
    pub(in crate::ownership_checking::compilation_unit) branch_exits: [[UnitDropFact; 2]; 2],
    pub(in crate::ownership_checking::compilation_unit) view_end: Option<UnitLoanFact>,
    pub(in crate::ownership_checking::compilation_unit) flat_chosen: UnitDropFact,
    pub(in crate::ownership_checking::compilation_unit) arms: [[Action; 3]; 2],
}

impl<'a> Plans<'a> {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn fork_empty(
        &mut self,
    ) -> Self {
        Self {
            sites: self.sites.share(),
            current: None,
            nested: self.nested.fork_empty(),
            owning: self.owning.fork_empty(),
            previous_pick: self.previous_pick.fork_empty(),
            complete: BTreeMap::new(),
        }
    }

    pub(super) fn new(checker: &'a Checker<'_>) -> Self {
        Self {
            sites: checker
                .conditional_alias
                .complete
                .values()
                .flatten()
                .map(|witness| (witness.site.statements[0].index(), witness))
                .collect::<BTreeMap<_, _>>()
                .into(),
            current: None,
            nested: nested_choice::Plans::new(checker),
            owning: owned::Plans::new(checker),
            previous_pick: previous_pick::Plans::new(checker),
            complete: BTreeMap::new(),
        }
    }
}

/// Authenticate the entire newly appended branch exit, in encounter order.
/// The caller supplies live planner values, not reconstructed source names.
fn exact_named_branch_delta(
    facts: &[PlannerDropFact],
    base: usize,
    control: UnitExpressionId,
    branch: usize,
    expected: &[&OwnedValue],
) -> Option<Vec<(usize, UnitDropFact)>> {
    let rows = facts.get(base..)?;
    if rows.len() != expected.len() {
        return None;
    }
    rows.iter()
        .zip(expected)
        .enumerate()
        .map(|(offset, (row, value))| {
            let fact = row.into_unit(control.source_unit());
            (fact.point() == (UnitDropPoint::BranchExit { control, branch })
                && fact.target() == UnitDropTarget::Named(value.symbol)
                && fact.value_origin() == value.origin)
                .then_some((base + offset, fact))
        })
        .collect()
}

impl DropPlanner<'_, '_> {
    pub(in super::super) fn observe_owned_alias_capture(
        &mut self,
        expression: ExpressionId,
        position: usize,
        span: crate::source::Span,
        value: Option<&OwnedValue>,
        state: &ValueState,
    ) {
        self.alias_cleanup.owning.capture(
            self.checker.unit_expression(expression),
            position,
            span,
            value,
            state,
        );
    }

    pub(super) fn begin_alias_binding(&mut self, statement: StatementId) {
        if !self.loop_boundaries.is_empty() {
            return;
        }
        self.replacement_choice.begin(statement);
        self.alias_cleanup.nested.begin(statement);
        self.alias_cleanup.owning.begin(statement);
        self.alias_cleanup.previous_pick.begin(statement);
        let Some(witness) = self.alias_cleanup.sites.get(&statement.index()).copied() else {
            return;
        };
        let duplicate = self
            .alias_cleanup
            .complete
            .insert(witness.site.call, None)
            .is_some();
        if let Some(current) = self.alias_cleanup.current.as_mut() {
            current.invalid = true;
        } else if !duplicate {
            self.alias_cleanup.current = Some(Box::new(Current {
                witness,
                armed: None,
                arms: [None, None],
                first: None,
                taken: false,
                chosen: None,
                view_end: None,
                invalid: false,
            }));
        }
    }

    pub(super) fn start_nested_choice_arm(&mut self, split: ExpressionId, index: usize) {
        self.alias_cleanup.nested.arm_begin(
            self.checker.unit_expression(split),
            index,
            self.facts.len(),
        );
    }

    pub(super) fn start_alias_arm(&mut self, split: ExpressionId, index: usize) -> Option<usize> {
        let id = self.checker.unit_expression(split);
        self.replacement_choice
            .start_arm(id, index, self.facts.len());
        self.alias_cleanup
            .owning
            .begin_arm(id, index, self.facts.len());
        let current = self
            .alias_cleanup
            .current
            .as_mut()
            .filter(|current| current.witness.site.split == id)?;
        if current.armed.replace(index).is_some() {
            current.invalid = true;
            return None;
        }
        Some(self.facts.len())
    }

    pub(super) fn observe_alias_formation(&mut self, expression: ExpressionId, state: &ValueState) {
        self.alias_cleanup
            .previous_pick
            .formation(self.checker.unit_expression(expression), state);
        self.alias_cleanup
            .nested
            .formation(self.checker.unit_expression(expression), state);
        let Some(current) = self.alias_cleanup.current.as_mut() else {
            return;
        };
        let Some(index) = current.armed else { return };
        let ids = &current.witness.site.arms;
        let formation = self.checker.unit_expression(expression);
        if ids[index].formation != formation {
            return;
        }
        let origins = ids.each_ref().map(|arm| {
            state
                .position(arm.source)
                .map(|slot| state.values[slot].origin)
        });
        let [Some(left), Some(right)] = origins else {
            return;
        };
        current.invalid |= current.arms[index]
            .replace(Formation {
                identity: formation,
                origins: [left, right],
                rows: None,
            })
            .is_some();
    }

    pub(super) fn finish_alias_arm(
        &mut self,
        split: ExpressionId,
        index: usize,
        base: Option<usize>,
    ) {
        self.alias_cleanup.nested.arm_finish(
            self.checker.unit_expression(split),
            index,
            &self.facts,
        );
        self.alias_cleanup
            .owning
            .end_arm(self.checker.unit_expression(split), index, &self.facts);
        self.replacement_choice
            .finish_arm(self.checker.unit_expression(split), index, &self.facts);
        let Some(base) = base else { return };
        let Some(current) = self.alias_cleanup.current.as_mut() else {
            return;
        };
        if current.armed.take() != Some(index) {
            current.invalid = true;
            return;
        }
        let Some(arm) = current.arms[index].as_mut() else {
            current.invalid = true;
            return;
        };
        let point = PlannerDropPoint::BranchExit {
            control: split,
            branch: index,
        };
        let mut rows = self.facts[base..]
            .iter()
            .filter(|row| row.point() == point)
            .map(|row| row.into_unit(self.checker.source_unit));
        let (Some(a), Some(b), None) = (rows.next(), rows.next(), rows.next()) else {
            return;
        };
        let sources = current.witness.site.arms.each_ref().map(|arm| arm.source);
        let expected = |index| {
            (
                crate::ownership_checking::UnitDropTarget::Named(sources[index]),
                arm.origins[index],
            )
        };
        let actual = |row: UnitDropFact| (row.target(), row.value_origin());
        if [actual(a), actual(b)] == [expected(0), expected(1)]
            || [actual(a), actual(b)] == [expected(1), expected(0)]
        {
            arm.rows = Some([a, b]);
        }
    }

    pub(super) fn observe_alias_insert(
        &mut self,
        statement: StatementId,
        symbol: UnitSymbolId,
        state: &ValueState,
    ) {
        self.replacement_choice.insert(statement, symbol, state);
        self.alias_cleanup.nested.insert(statement, symbol, state);
        self.alias_cleanup.owning.insert(statement, symbol, state);
        let Some(current) = self.alias_cleanup.current.as_mut() else {
            return;
        };
        let site = &current.witness.site;
        if statement == site.statements[0] && symbol == site.initial {
            let value = state
                .position(symbol)
                .map(|slot| state.values[slot].clone());
            if site.alias.is_none() {
                current.chosen = value.clone();
            }
            current.first = value;
        } else if site.alias.is_some_and(|(alias, _)| statement == alias)
            && symbol == site.chosen
            && current.taken
            && state.position(site.initial).is_none()
        {
            current.chosen = state
                .position(symbol)
                .map(|slot| state.values[slot].clone());
        }
    }

    pub(super) fn observe_alias_take(
        &mut self,
        expression: ExpressionId,
        value: Option<&OwnedValue>,
    ) {
        if self.alias_cleanup.owning.active() {
            let span = self
                .checker
                .parsed
                .ast()
                .expressions()
                .get(expression)
                .ok()
                .map(|node| node.span());
            self.alias_cleanup.owning.take(span, value);
        }
        let Some(current) = self.alias_cleanup.current.as_mut() else {
            return;
        };
        let Some(value) = value else { return };
        let Some(original) = &current.first else {
            return;
        };
        if value.symbol == original.symbol {
            let exact = self
                .checker
                .parsed
                .ast()
                .expressions()
                .get(expression)
                .is_ok_and(|node| {
                    current
                        .witness
                        .site
                        .alias
                        .is_some_and(|(_, span)| node.span() == span)
                });
            current.invalid |=
                !exact || value != original || std::mem::replace(&mut current.taken, true);
        }
    }

    pub(super) fn observe_alias_view_end(&mut self, point: PlannerDropPoint, loan: &UnitLoanFact) {
        let Some(current) = self.alias_cleanup.current.as_mut() else {
            return;
        };
        let witness = current.witness;
        if witness.site.call != loan.call() {
            return;
        }
        if let Some(expected) = &witness.view {
            if loan.argument() != expected.argument() {
                return;
            }
            if expected != loan
                || point != PlannerDropPoint::CallReturn(witness.site.call.expression())
                || current.chosen.is_none()
            {
                current.invalid = true;
                return;
            }
            current.invalid |= current.view_end.replace(loan.clone()).is_some();
        }
    }

    pub(super) fn observe_alias_call_drop(
        &mut self,
        point: PlannerDropPoint,
        value: &OwnedValue,
        before: usize,
    ) {
        self.replacement_choice
            .terminal(point, value, &self.facts[before..]);
        self.alias_cleanup
            .owning
            .call_drop(point, value, &self.facts[before..]);
        self.alias_cleanup
            .nested
            .call_drop(point, value, &self.facts[before..]);
        let Some(current) = self.alias_cleanup.current.as_ref() else {
            return;
        };
        let witness = current.witness;
        if point != PlannerDropPoint::CallReturn(witness.site.call.expression())
            || value.symbol != witness.site.chosen
        {
            return;
        }
        let Some(current) = self.alias_cleanup.current.take() else {
            return;
        };
        if current.invalid
            || current.armed.is_some()
            || current.taken != witness.site.alias.is_some()
            || current.chosen.as_ref() != Some(value)
            || current.view_end.as_ref() != witness.view.as_ref()
        {
            return;
        }
        let [row] = &self.facts[before..] else { return };
        let flat = row.into_unit(self.checker.source_unit);
        if row.point() != point
            || row.target() != PlannerDropTarget::Named(value.symbol)
            || flat.value_origin() != value.origin
        {
            return;
        }
        let [Some(left), Some(right)] = current.arms else {
            return;
        };
        let build = |index: usize, plan: Formation| {
            let site = &witness.site.arms[index];
            if plan.identity != site.formation {
                return None;
            }
            let source = site.source;
            let row = OwnerTeardown::Named {
                symbol: value.symbol,
                _closure: Some(plan.identity.expression()),
            }
            .fact(point, value.origin)
            .into_unit(self.checker.source_unit);
            let backing =
                PlannerDropFact::new(point, PlannerDropTarget::Named(source), plan.origins[index])
                    .into_unit(self.checker.source_unit);
            Some((
                plan.rows?,
                [
                    super::owner_transport::capture::shared_capture_end_action(
                        plan.identity,
                        UnitClosureCaptureSource::Symbol(source),
                    ),
                    Action::Drop(row),
                    Action::Drop(backing),
                ],
            ))
        };
        let (Some((left_rows, left)), Some((right_rows, right))) =
            (build(0, left), build(1, right))
        else {
            return;
        };
        self.alias_cleanup.complete.insert(
            witness.site.call,
            Some(Receipt {
                witness: witness.clone(),
                branch_exits: [left_rows, right_rows],
                view_end: current.view_end,
                flat_chosen: flat,
                arms: [left, right],
            }),
        );
    }
}
