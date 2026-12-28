//! Scoped plans for the exact immutable formation, one take, and terminal named call.
mod nested_choice;
mod retained;
pub(in crate::ownership_checking::compilation_unit) use retained::RetainedReceipt;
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
    pub(super) retained_complete: BTreeMap<UnitExpressionId, Option<RetainedReceipt>>,
    pub(super) retained_map: super::cb_retained_map_planner::Plans,
}

struct Current<'a> {
    witness: &'a Witness,
    armed: Option<usize>,
    arms: [Option<Formation>; 2],
    preformed: Option<Preformed>,
    first: Option<OwnedValue>,
    taken: bool,
    chosen: Option<OwnedValue>,
    view_end: Option<UnitLoanFact>,
    first_ends: [bool; 2],
    terminal_scalar_end: bool,
    retained_skips: [Option<UnitDropFact>; 2],
    retained_arms: [bool; 2],
    invalid: bool,
}

/// Before the split both concrete closures and both roots must be present.
/// Capture their real planner owners, never derive them from a joined type.
struct Preformed {
    holders: [OwnedValue; 2],
    origins: [crate::source::Span; 2],
    entries: [Option<[UnitDropFact; 2]>; 2],
    consumed: [bool; 2],
}

impl Preformed {
    fn capture(witness: &Witness, state: &ValueState) -> Option<Self> {
        let holders = witness.site.preformed?;
        // Exact bounded frontier: two live backing owners and the two adjacent
        // immutable holders. Extra live owners use the ordinary fallback.
        let [a, b, left, right] = state.values.as_slice() else {
            return None;
        };
        let live_holders = [left, right];
        let origin = |symbol| {
            [a, b]
                .into_iter()
                .find(|root| root.symbol == symbol)
                .map(|root| root.origin)
        };
        let arm = |index: usize| {
            let (_, holder) = holders[index];
            let arm = &witness.site.arms[index];
            if live_holders[index].symbol != holder
                || state.closures.get(&holder) != Some(&arm.formation.expression())
                || state.closure_asap.get(&holder) != Some(&true)
            {
                return None;
            }
            Some((live_holders[index].clone(), origin(arm.source)?))
        };
        let (left, a) = arm(0)?;
        let (right, b) = arm(1)?;
        Some(Self {
            holders: [left, right],
            origins: [a, b],
            entries: [None, None],
            consumed: [false; 2],
        })
    }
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
    pub(in crate::ownership_checking::compilation_unit) skipped_holders: Option<[UnitDropFact; 2]>,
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
            retained_complete: BTreeMap::new(),
            retained_map: Default::default(),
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
            retained_complete: BTreeMap::new(),
            retained_map: super::cb_retained_map_planner::Plans::new(checker),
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

    pub(super) fn begin_alias_binding(&mut self, statement: StatementId, state: &ValueState) {
        #[cfg(test)]
        super::cb_retained_map_raw::before_split(self, statement, state);
        self.retained_map_before_split(statement, state);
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
        let duplicate = if witness.site.retained.is_some() {
            self.alias_cleanup
                .retained_complete
                .insert(witness.site.call, None)
                .is_some()
        } else {
            self.alias_cleanup
                .complete
                .insert(witness.site.call, None)
                .is_some()
        };
        if let Some(current) = self.alias_cleanup.current.as_mut() {
            current.invalid = true;
        } else if !duplicate {
            let preformed = Preformed::capture(witness, state);
            if witness.site.preformed.is_some() && preformed.is_none() {
                return;
            }
            self.alias_cleanup.current = Some(Box::new(Current {
                preformed,
                witness,
                armed: None,
                arms: [None, None],
                first: None,
                taken: false,
                chosen: None,
                view_end: None,
                first_ends: [false; 2],
                terminal_scalar_end: false,
                retained_skips: [None; 2],
                retained_arms: [false; 2],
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
        #[cfg(test)]
        super::cb_retained_map_raw::arm_start(self, split, index);
        self.retained_map_arm_start(split, index);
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

    /// Read only this edge's just-published two facts, not the earlier arm
    /// or the containing function's drop table.
    pub(super) fn observe_preformed_alias_entry(
        &mut self,
        control: ExpressionId,
        branch: usize,
        first_fact: usize,
    ) {
        #[cfg(test)]
        super::cb_retained_map_raw::branch_entry(self, control, branch, first_fact);
        self.retained_map_branch_entry(control, branch, first_fact);
        let split = self.checker.unit_expression(control);
        let Some(current) = self
            .alias_cleanup
            .current
            .as_mut()
            .filter(|c| c.witness.site.split == split)
        else {
            return;
        };
        let Some(pair) = current.preformed.as_mut() else {
            return;
        };
        let opposite = 1 - branch;
        let point =
            PlannerDropPoint::BranchEntry { control, branch }.into_unit(self.checker.source_unit);
        if current.witness.site.retained.is_some() {
            current.observe_retained_entry(branch, point, &self.facts[first_fact..]);
            return;
        }
        let [holder, backing] = &self.facts[first_fact..] else {
            current.invalid = true;
            return;
        };
        let holder = holder.into_unit(self.checker.source_unit);
        let backing = backing.into_unit(self.checker.source_unit);
        if holder.point() != point
            || holder.target() != UnitDropTarget::Named(pair.holders[opposite].symbol)
            || holder.value_origin() != pair.holders[opposite].origin
            || backing.point() != point
            || backing.target() != UnitDropTarget::Named(current.witness.site.arms[opposite].source)
            || backing.value_origin() != pair.origins[opposite]
        {
            current.invalid = true;
            return;
        }
        current.invalid |= pair.entries[branch].replace([holder, backing]).is_some();
    }

    pub(super) fn finish_alias_arm(
        &mut self,
        split: ExpressionId,
        index: usize,
        base: Option<usize>,
    ) {
        #[cfg(test)]
        super::cb_retained_map_raw::arm_end(self, split, index);
        self.retained_map_arm_end(split, index);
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
        if current.witness.site.retained.is_some() {
            current.finish_retained_arm(index, &self.facts[base..]);
            return;
        }
        if let Some(pair) = &current.preformed {
            let site = &current.witness.site;
            let leave = PlannerDropPoint::BranchExit {
                control: split,
                branch: index,
            };
            let (Some([_, skipped]), [selected]) = (pair.entries[index], &self.facts[base..])
            else {
                current.invalid = true;
                return;
            };
            let unit = self.checker.source_unit;
            let selected = selected.into_unit(unit);
            if !pair.consumed[index]
                || current.arms[index].is_some()
                || selected.point() != leave.into_unit(unit)
                || selected.target() != UnitDropTarget::Named(site.arms[index].source)
                || selected.value_origin() != pair.origins[index]
            {
                current.invalid = true;
                return;
            }
            current.arms[index] = Some(Formation {
                identity: site.arms[index].formation,
                origins: pair.origins,
                rows: Some([skipped, selected]),
            });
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
        #[cfg(test)]
        super::cb_retained_map_raw::selected_inserted(self, statement, symbol, state);
        self.retained_map_insert(statement, symbol, state);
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
        #[cfg(test)]
        super::cb_retained_map_raw::take(self, expression, value);
        self.retained_map_take(expression, value);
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
        if let Some(pair) = &mut current.preformed
            && let Some(index) = current.armed
        {
            current.invalid |=
                value != &pair.holders[index] || std::mem::replace(&mut pair.consumed[index], true);
            return;
        }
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
        if let Some(first) = &witness.retained_first {
            if first.view.call() == loan.call() {
                let index = if first.view.argument() == loan.argument() {
                    0
                } else if first.scalar.argument() == loan.argument() {
                    1
                } else {
                    current.invalid = true;
                    return;
                };
                let expected = [&first.view, &first.scalar][index];
                current.invalid |= expected != loan
                    || current.chosen.is_none()
                    || point != PlannerDropPoint::CallReturn(loan.call().expression())
                    || current.first_ends[index]
                    || (index == 1 && !current.first_ends[0]);
                current.first_ends[index] = true;
                return;
            }
            if witness.site.call == loan.call()
                && witness
                    .retained_scalar
                    .as_ref()
                    .is_some_and(|expected| expected.argument() == loan.argument())
            {
                current.invalid |= witness.retained_scalar.as_ref() != Some(loan)
                    || current.chosen.is_none()
                    || point != PlannerDropPoint::CallReturn(loan.call().expression())
                    || current.terminal_scalar_end
                    || current.view_end.is_none()
                    || current.first_ends != [true; 2];
                current.terminal_scalar_end = true;
                return;
            }
        }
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
        state: &ValueState,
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
            || (witness.retained_first.is_some()
                && (current.first_ends != [true; 2] || !current.terminal_scalar_end))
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
        if witness.site.retained.is_some() {
            if let Some(receipt) = current.retained_receipt(flat, state) {
                self.alias_cleanup
                    .retained_complete
                    .insert(witness.site.call, Some(receipt));
            }
            return;
        }
        let skipped_holders = match current.preformed {
            Some(pair) => {
                let [Some([left, _]), Some([right, _])] = pair.entries else {
                    return;
                };
                Some([left, right])
            }
            None => None,
        };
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
                skipped_holders,
                view_end: current.view_end,
                flat_chosen: flat,
                arms: [left, right],
            }),
        );
    }
}

#[cfg(test)]
mod preformed_roster_tests {
    use super::*;
    use crate::ownership_checking::compilation_unit::formed_tests::Fixture;

    #[test]
    fn preformed_roster_rejects_a_fifth_actual_live_owner() {
        // The ordinary top-level source produces a real preformed witness:
        // unused extra is normally retired at function entry.
        let fixture = Fixture::standard_source(
            "preformed-roster.ko",
            r#"
fun read(xs: List<Int>) {}
fun invoke(f: () -> Unit) { val used = f() }
fun run(own xs: List<Int>, own ys: List<Int>, own extra: List<Int>, flag: Boolean) {
    val one: () -> Unit = { read(xs) }
    val two: () -> Unit = { read(ys) }
    val selected = if (flag) one else two
    val used = invoke(selected)
}
"#,
            false,
        );
        let shared = fixture.shared();
        let raw = fixture.dataflow(&fixture.parts(&shared));
        let [receipt] = raw.conditional_aliases.as_slice() else {
            panic!("original top-level preformed witness");
        };
        let witness = &receipt.witness;
        let roots = witness.site.arms.each_ref().map(|arm| arm.source);
        let holders = witness.site.preformed.unwrap().map(|(_, holder)| holder);
        let extra = fixture.symbol(0, "extra");
        let slot = |symbol, scope_depth| {
            let origin = raw
                .drops
                .iter()
                .find(|drop| drop.target() == UnitDropTarget::Named(symbol))
                .expect("real owner identity and origin from the ordinary planner")
                .value_origin();
            OwnedValue {
                indexed_generation: None,
                owner: None,
                symbol,
                origin,
                declaration: origin,
                scope_depth,
            }
        };
        let mut state = ValueState::default();
        for root in roots {
            state.insert(slot(root, 0));
        }
        for (holder, arm) in holders.into_iter().zip(&witness.site.arms) {
            state.insert(slot(holder, 1));
            state.closures.insert(holder, arm.formation.expression());
            state.closure_asap.insert(holder, true);
        }
        // Directly exercise the unchanged production predicate. Inject the
        // fifth live slot instead of relying on a different, unsupported AST.
        let captured = Preformed::capture(witness, &state).expect("exact four live slots");
        assert_eq!(captured.holders.each_ref().map(|slot| slot.symbol), holders);
        assert_eq!(captured.origins, roots.map(|root| slot(root, 0).origin));
        state.insert(slot(extra, 0));
        assert_eq!(state.values.len(), 5);
        assert!(state.position(extra).is_some());
        assert!(Preformed::capture(witness, &state).is_none());
        state
            .remove_value(extra)
            .expect("remove only the additional live owner");
        assert!(Preformed::capture(witness, &state).is_some());
    }
}
