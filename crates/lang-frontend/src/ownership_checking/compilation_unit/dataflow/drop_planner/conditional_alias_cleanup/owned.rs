//! Bind an actual source handoff into a concrete lambda position and its cleanup.
use super::*;
use crate::ownership_checking::{
    UnitDropTarget, compilation_unit::dataflow::conditional_alias::OwnedWitness,
};
use crate::source::Span;

#[derive(Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Handoff {
    pub(in crate::ownership_checking::compilation_unit) formation: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) field: usize,
    pub(in crate::ownership_checking::compilation_unit) source: UnitSymbolId,
    pub(in crate::ownership_checking::compilation_unit) origin: Span,
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Receipt {
    pub(in crate::ownership_checking::compilation_unit) witness: OwnedWitness,
    pub(in crate::ownership_checking::compilation_unit) captures: [Handoff; 2],
    pub(in crate::ownership_checking::compilation_unit) skipped: Option<[UnitDropFact; 2]>,
    pub(in crate::ownership_checking::compilation_unit) terminal: UnitDropFact,
}

pub(in super::super) struct Plans<'a> {
    sites: super::super::PlannerIndex<BTreeMap<usize, &'a OwnedWitness>>,
    current: Option<Box<Current<'a>>>,
    pub(in super::super) complete: BTreeMap<UnitExpressionId, Option<Receipt>>,
}

struct Current<'a> {
    witness: &'a OwnedWitness,
    arm: Option<(usize, usize)>,
    captures: [Option<Handoff>; 2],
    skipped: [Option<UnitDropFact>; 2],
    opposite_original: [Option<Span>; 2],
    initial: Option<OwnedValue>,
    transferred: bool,
    chosen: Option<OwnedValue>,
    invalid: bool,
}

impl<'a> Plans<'a> {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn fork_empty(
        &mut self,
    ) -> Self {
        Self {
            sites: self.sites.share(),
            current: None,
            complete: BTreeMap::new(),
        }
    }

    pub(super) fn new(checker: &'a Checker<'_>) -> Self {
        Self {
            sites: checker
                .conditional_alias
                .owned_complete
                .values()
                .flatten()
                .map(|proof| (proof.site.statements[0].index(), proof))
                .collect::<BTreeMap<_, _>>()
                .into(),
            current: None,
            complete: BTreeMap::new(),
        }
    }
    pub(super) fn active(&self) -> bool {
        self.current.is_some()
    }
    pub(super) fn begin(&mut self, statement: StatementId) {
        let Some(witness) = self.sites.get(&statement.index()).copied() else {
            return;
        };
        let duplicate = self.complete.insert(witness.site.call, None).is_some();
        if let Some(current) = self.current.as_mut() {
            current.invalid = true;
        } else if !duplicate {
            self.current = Some(Box::new(Current {
                witness,
                arm: None,
                captures: [None, None],
                skipped: [None, None],
                opposite_original: [None, None],
                initial: None,
                transferred: false,
                chosen: None,
                invalid: false,
            }));
        }
    }
    pub(super) fn begin_arm(&mut self, id: UnitExpressionId, index: usize, facts: usize) {
        let Some(current) = self
            .current
            .as_mut()
            .filter(|current| current.witness.site.split == id && index < 2)
        else {
            return;
        };
        current.invalid |= current.arm.replace((index, facts)).is_some();
    }
    pub(super) fn capture(
        &mut self,
        id: UnitExpressionId,
        field: usize,
        span: Span,
        value: Option<&OwnedValue>,
        state: &ValueState,
    ) {
        let Some(current) = self.current.as_mut() else {
            return;
        };
        let witness = current.witness;
        let Some((index, _)) = current.arm else {
            return;
        };
        if witness.site.arms[index].formation != id {
            return;
        }
        let selected = witness.site.arms[index].source;
        let other = witness.site.arms[1 - index].source;
        let Some(value) = value else {
            current.invalid = true;
            return;
        };
        if field != 0
            || span != witness.moves[index]
            || value.symbol != selected
            || state.position(selected).is_some()
        {
            current.invalid = true;
            return;
        }
        current.invalid |= current.captures[index]
            .replace(Handoff {
                formation: id,
                field,
                source: selected,
                origin: value.origin,
            })
            .is_some();
        if !witness.site.same_owned_source() {
            current.opposite_original[index] =
                state.position(other).map(|slot| state.values[slot].origin);
            current.invalid |= current.opposite_original[index].is_none();
        }
    }
    pub(super) fn end_arm(
        &mut self,
        id: UnitExpressionId,
        index: usize,
        facts: &[PlannerDropFact],
    ) {
        let Some(current) = self
            .current
            .as_mut()
            .filter(|current| current.witness.site.split == id && index < 2)
        else {
            return;
        };
        let Some((arm, base)) = current.arm.take() else {
            current.invalid = true;
            return;
        };
        if current.witness.site.same_owned_source() {
            // Each formation took the original root in its own continuing arm.
            // There is no second named root or unrelated drop to claim here.
            current.invalid |=
                arm != index || current.captures[index].is_none() || !facts[base..].is_empty();
            return;
        }
        let [row] = &facts[base..] else {
            current.invalid = true;
            return;
        };
        let edge = PlannerDropPoint::BranchExit {
            control: id.expression(),
            branch: index,
        };
        let other = current.witness.site.arms[1 - index].source;
        let actual = row.into_unit(id.source_unit());
        if arm != index
            || current.captures[index].is_none()
            || row.point() != edge
            || actual.target() != UnitDropTarget::Named(other)
            || current.opposite_original[index] != Some(actual.value_origin())
        {
            current.invalid = true;
            return;
        }
        current.invalid |= current.skipped[index].replace(actual).is_some();
    }
    pub(super) fn insert(
        &mut self,
        statement: StatementId,
        symbol: UnitSymbolId,
        state: &ValueState,
    ) {
        let Some(current) = self.current.as_mut() else {
            return;
        };
        let site = &current.witness.site;
        if statement == site.statements[0] && symbol == site.initial {
            let value = state
                .position(symbol)
                .map(|slot| state.values[slot].clone());
            if site.idle_provider.is_some() {
                current.chosen = value.clone();
            }
            current.initial = value;
        } else if site.alias.is_some_and(|(alias, _)| statement == alias) && symbol == site.chosen {
            if !current.transferred || state.position(site.initial).is_some() {
                current.invalid = true;
            }
            current.chosen = state
                .position(symbol)
                .map(|slot| state.values[slot].clone());
        }
    }
    pub(super) fn take(&mut self, span: Option<Span>, value: Option<&OwnedValue>) {
        let Some(current) = self.current.as_mut() else {
            return;
        };
        if value.is_some_and(|value| value.symbol == current.witness.site.initial) {
            current.invalid |= current.initial.as_ref() != value
                || span != current.witness.site.alias.map(|(_, span)| span)
                || std::mem::replace(&mut current.transferred, true);
        }
    }
    pub(super) fn call_drop(
        &mut self,
        point: PlannerDropPoint,
        value: &OwnedValue,
        facts: &[PlannerDropFact],
    ) {
        let Some(current) = self.current.as_ref() else {
            return;
        };
        let site = &current.witness.site;
        if point != PlannerDropPoint::CallReturn(site.call.expression())
            || value.symbol != site.chosen
        {
            return;
        }
        let Some(current) = self.current.take() else {
            return;
        };
        if current.invalid
            || current.arm.is_some()
            || current.transferred != site.alias.is_some()
            || current.chosen.as_ref() != Some(value)
        {
            return;
        }
        let [Some(left), Some(right)] = current.captures else {
            return;
        };
        let skipped = match (site.same_owned_source(), current.skipped) {
            (true, [None, None]) if left.source == right.source && left.origin == right.origin => {
                None
            }
            (false, [Some(skip_left), Some(skip_right)])
                if left.origin == skip_right.value_origin()
                    && right.origin == skip_left.value_origin() =>
            {
                Some([skip_left, skip_right])
            }
            _ => return,
        };
        let [row] = facts else {
            return;
        };
        let terminal = row.into_unit(site.call.source_unit());
        if row.point() != point
            || terminal.target() != UnitDropTarget::Named(value.symbol)
            || terminal.value_origin() != value.origin
        {
            return;
        }
        // No synthetic Captured/drop or BorrowEnd: destroying this selected environment
        // consumes the owned field. The consumer must bind that same concrete field.
        self.complete.insert(
            site.call,
            Some(Receipt {
                witness: current.witness.clone(),
                captures: [left, right],
                skipped,
                terminal,
            }),
        );
    }
}
