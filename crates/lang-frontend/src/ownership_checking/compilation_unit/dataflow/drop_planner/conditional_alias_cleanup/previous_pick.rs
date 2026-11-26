//! Authenticate branch-local old rows without changing ordinary planner state.
use super::super::super::conditional_alias::previous_pick::Site;
use super::*;
use crate::{
    name_resolution::SourceUnitId,
    ownership_checking::{UnitDropPoint, UnitDropTarget},
};

pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) struct Plans<'a> {
    sites: super::super::PlannerIndex<BTreeMap<usize, &'a Site>>,
    active: Option<Box<Current<'a>>>,
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) complete:
        BTreeMap<UnitExpressionId, Option<Receipt>>,
}

struct Current<'a> {
    site: &'a Site,
    initial: Option<OwnedValue>,
    backing: Option<OwnedValue>,
    destination: Option<OwnedValue>,
    active: Option<(usize, usize)>,
    moved: [Option<OwnedValue>; 2],
    rows: [Option<Vec<(usize, UnitDropFact)>>; 2],
    invalid: bool,
    first: Option<FirstArm>,
    first_rows: [Option<FirstRows>; 2],
}

struct FirstArm {
    index: usize,
    base: usize,
    observed: Option<([OwnedValue; 2], bool)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct FirstRows {
    pub(in crate::ownership_checking::compilation_unit) formation: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) selected: (usize, UnitDropFact),
    pub(in crate::ownership_checking::compilation_unit) unselected: (usize, UnitDropFact),
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Receipt {
    pub(in crate::ownership_checking::compilation_unit) site: Site,
    pub(in crate::ownership_checking::compilation_unit) first_rows: Option<[FirstRows; 2]>,
    pub(in crate::ownership_checking::compilation_unit) early: [Vec<(usize, UnitDropFact)>; 2],
    pub(in crate::ownership_checking::compilation_unit) terminal: (usize, UnitDropFact),
}

impl<'a> Plans<'a> {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn fork_empty(
        &mut self,
    ) -> Self {
        Self {
            sites: self.sites.share(),
            active: None,
            complete: BTreeMap::new(),
        }
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn new(
        checker: &'a Checker<'_>,
    ) -> Self {
        Self {
            sites: checker
                .previous_pick_sites()
                .map(|site| (site.initial.index(), site))
                .collect::<BTreeMap<_, _>>()
                .into(),
            active: None,
            complete: BTreeMap::new(),
        }
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn begin(
        &mut self,
        init: StatementId,
    ) {
        let Some(site) = self.sites.get(&init.index()).copied() else {
            return;
        };
        let repeated = self.complete.insert(site.call, None).is_some();
        if let Some(active) = self.active.as_mut() {
            active.invalid = true;
        } else if !repeated {
            self.active = Some(Box::new(Current {
                site,
                initial: None,
                backing: None,
                destination: None,
                active: None,
                moved: [None, None],
                rows: [None, None],
                invalid: false,
                first: None,
                first_rows: [None, None],
            }));
        }
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn insert(
        &mut self,
        at: StatementId,
        symbol: UnitSymbolId,
        state: &ValueState,
    ) {
        let Some(active) = self.active.as_mut() else {
            return;
        };
        let site = active.site;
        let value = || {
            state
                .position(symbol)
                .map(|index| state.values[index].clone())
        };
        if at == site.initial && symbol == site.previous {
            active.initial = value();
            if active.site.first.is_some() {
                active.invalid |= active.initial.is_none()
                    || active.first_rows.iter().any(Option::is_none)
                    || state.closures.contains_key(&symbol);
                return;
            }
            active.invalid |= active.initial.is_none()
                || state.closures.get(&symbol) != Some(&site.prior.formation.expression());
        } else if at == site.joined && symbol == site.destination {
            active.destination = value();
            active.invalid |=
                active.destination.is_none() || active.rows.iter().any(Option::is_none);
        }
    }

    pub(super) fn formation(&mut self, expression: UnitExpressionId, state: &ValueState) {
        let Some(active) = self.active.as_mut() else {
            return;
        };
        let Some(arm) = &mut active.first else { return };
        let Some(first) = &active.site.first else {
            return;
        };
        if first.arms[arm.index].formation != expression || arm.observed.is_some() {
            active.invalid = true;
            return;
        }
        let [Some(left), Some(right)] = first
            .arms
            .each_ref()
            .map(|identity| state.position(identity.source))
        else {
            active.invalid = true;
            return;
        };
        arm.observed = Some((
            [state.values[left].clone(), state.values[right].clone()],
            left > right,
        ));
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn arm(
        &mut self,
        split: UnitExpressionId,
        arm: usize,
        base: usize,
        state: &ValueState,
    ) {
        let Some(active) = self.active.as_mut() else {
            return;
        };
        if let Some(first) = &active.site.first {
            if first.split == split {
                active.invalid |= active
                    .first
                    .replace(FirstArm {
                        index: arm,
                        base,
                        observed: None,
                    })
                    .is_some();
                return;
            }
            if active.site.split == split {
                active.invalid |= active.active.replace((arm, base)).is_some()
                    || state
                        .position(active.site.previous)
                        .map(|index| &state.values[index])
                        != active.initial.as_ref();
                return;
            }
        }
        if active.site.split != split {
            return;
        }
        let site = active.site;
        let root = state
            .position(site.prior.source)
            .map(|index| state.values[index].clone());
        if let Some(backing) = &active.backing {
            active.invalid |= root.as_ref() != Some(backing);
        } else {
            active.backing = root;
        }
        active.invalid |= active.backing.is_none()
            || active.active.replace((arm, base)).is_some()
            || state
                .position(site.previous)
                .map(|index| &state.values[index])
                != active.initial.as_ref();
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn watches(
        &self,
        at: UnitExpressionId,
    ) -> bool {
        self.active
            .as_ref()
            .is_some_and(|active| active.site.tails.contains(&at))
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn take(
        &mut self,
        at: UnitExpressionId,
        literal: Option<ExpressionId>,
        value: Option<&OwnedValue>,
    ) {
        let Some(active) = self.active.as_mut() else {
            return;
        };
        let Some(index) = active.site.tails.iter().position(|&tail| tail == at) else {
            return;
        };
        let site = active.site;
        if active.active.map(|(arm, _)| arm) != Some(index) {
            active.invalid = true;
            return;
        }
        let expected = if index == 0 {
            literal == Some(site.next.formation.expression())
                && value.is_some_and(|owner| owner.symbol == site.wrapper)
        } else {
            let selected = site.first.is_some();
            ((!selected && literal == Some(site.prior.formation.expression()))
                || (selected && literal.is_none()))
                && value.is_some()
                && value == active.initial.as_ref()
        };
        if !expected
            || active.moved[index]
                .replace(value.unwrap().clone())
                .is_some()
        {
            active.invalid = true;
        }
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn edge(
        &mut self,
        split: UnitExpressionId,
        index: usize,
        facts: &[PlannerDropFact],
        state: &ValueState,
    ) {
        let Some(active) = self.active.as_mut() else {
            return;
        };
        if let Some(first) = &active.site.first
            && first.split == split
        {
            let Some(FirstArm {
                index: matched,
                base,
                observed: Some((members, left_first)),
            }) = active.first.take()
            else {
                active.invalid = true;
                return;
            };
            let expected = if left_first {
                [&members[0], &members[1]]
            } else {
                [&members[1], &members[0]]
            };
            let Some(rows) = super::exact_named_branch_delta(facts, base, split, index, &expected)
            else {
                active.invalid = true;
                return;
            };
            if matched != index
                || members
                    .iter()
                    .any(|owner| state.position(owner.symbol).is_some())
            {
                active.invalid = true;
                return;
            }
            let taken = usize::from(expected[0].symbol != members[index].symbol);
            active.invalid |= active.first_rows[index]
                .replace(FirstRows {
                    formation: first.arms[index].formation,
                    selected: rows[taken],
                    unselected: rows[1 - taken],
                })
                .is_some();
            return;
        }
        if active.site.split != split {
            return;
        }
        let Some((arm, base)) = active.active.take() else {
            active.invalid = true;
            return;
        };
        let Some(initial) = &active.initial else {
            active.invalid = true;
            return;
        };
        if active.site.first.is_some() {
            let expected: &[&OwnedValue] = if index == 0 { &[initial] } else { &[] };
            let Some(rows) = super::exact_named_branch_delta(facts, base, split, index, expected)
            else {
                active.invalid = true;
                return;
            };
            active.invalid |= arm != index
                || active.moved[index].is_none()
                || state.position(active.site.previous).is_some()
                || active.rows[index].replace(rows).is_some();
            return;
        }
        let Some(backing) = &active.backing else {
            active.invalid = true;
            return;
        };
        let expected = [initial, backing];
        let expected = if index == 0 {
            &expected[..]
        } else {
            &expected[1..]
        };
        if arm != index
            || active.moved[index].is_none()
            || state.position(active.site.previous).is_some()
            || state.position(active.site.prior.source).is_some()
        {
            active.invalid = true;
            return;
        }
        let Some(rows) = super::exact_named_branch_delta(facts, base, split, index, expected)
        else {
            active.invalid = true;
            return;
        };
        active.invalid |= active.rows[index].replace(rows).is_some();
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn terminal(
        &mut self,
        source: SourceUnitId,
        point: PlannerDropPoint,
        value: &OwnedValue,
        base: usize,
        facts: &[PlannerDropFact],
    ) {
        let Some(active) = self.active.as_ref() else {
            return;
        };
        let site = active.site;
        if point != PlannerDropPoint::CallReturn(site.call.expression())
            || value.symbol != site.destination
        {
            return;
        }
        let active = self.active.take().unwrap();
        let [Some(then), Some(other)] = active.rows else {
            return;
        };
        let [row] = &facts[base..] else { return };
        let fact = row.into_unit(source);
        if active.invalid
            || active.active.is_some()
            || active.destination.as_ref() != Some(value)
            || fact.point() != UnitDropPoint::CallReturn(site.call)
            || fact.target() != UnitDropTarget::Named(value.symbol)
            || fact.value_origin() != value.origin
        {
            return;
        }
        let first_rows = if site.first.is_some() {
            let [Some(left), Some(right)] = active.first_rows else {
                return;
            };
            if left.selected.1.target() != right.unselected.1.target()
                || right.selected.1.target() != left.unselected.1.target()
                || left.selected.1.value_origin() != right.unselected.1.value_origin()
                || right.selected.1.value_origin() != left.unselected.1.value_origin()
                || then.len() != 1
                || !other.is_empty()
            {
                return;
            }
            Some([left, right])
        } else {
            None
        };
        self.complete.insert(
            site.call,
            Some(Receipt {
                site: site.clone(),
                first_rows,
                early: [then, other],
                terminal: (base, fact),
            }),
        );
    }
}
