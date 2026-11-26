//! Authenticate branch-local old rows without changing ordinary planner state.
use super::super::super::conditional_alias::previous_pick::Site;
use super::*;
use crate::{
    name_resolution::SourceUnitId,
    ownership_checking::{UnitDropPoint, UnitDropTarget},
};

pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) struct Plans<'a> {
    sites: BTreeMap<usize, &'a Site>,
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
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Receipt {
    pub(in crate::ownership_checking::compilation_unit) site: Site,
    pub(in crate::ownership_checking::compilation_unit) early: [Vec<(usize, UnitDropFact)>; 2],
    pub(in crate::ownership_checking::compilation_unit) terminal: (usize, UnitDropFact),
}

impl<'a> Plans<'a> {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn new(
        checker: &'a Checker<'_>,
    ) -> Self {
        Self {
            sites: checker
                .previous_pick_sites()
                .map(|site| (site.initial.index(), site))
                .collect(),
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
            active.invalid |= active.initial.is_none()
                || state.closures.get(&symbol) != Some(&site.prior.formation.expression());
        } else if at == site.joined && symbol == site.destination {
            active.destination = value();
            active.invalid |=
                active.destination.is_none() || active.rows.iter().any(Option::is_none);
        }
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn arm(
        &mut self,
        split: UnitExpressionId,
        arm: usize,
        base: usize,
        state: &ValueState,
    ) {
        let Some(active) = self
            .active
            .as_mut()
            .filter(|active| active.site.split == split)
        else {
            return;
        };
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
            literal == Some(site.prior.formation.expression())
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
        let Some(active) = self
            .active
            .as_mut()
            .filter(|active| active.site.split == split)
        else {
            return;
        };
        let Some((arm, base)) = active.active.take() else {
            active.invalid = true;
            return;
        };
        let Some(initial) = &active.initial else {
            active.invalid = true;
            return;
        };
        let Some(backing) = &active.backing else {
            active.invalid = true;
            return;
        };
        let mut expected = vec![backing];
        if index == 0 {
            expected.insert(0, initial);
        }
        let rows = &facts[base..];
        if arm != index
            || active.moved[index].is_none()
            || state.position(active.site.previous).is_some()
            || state.position(active.site.prior.source).is_some()
            || rows.len() != expected.len()
            || !rows.iter().zip(expected).all(|(row, value)| {
                let row = row.into_unit(split.source_unit());
                row.point()
                    == (UnitDropPoint::BranchExit {
                        control: split,
                        branch: index,
                    })
                    && row.target() == UnitDropTarget::Named(value.symbol)
                    && row.value_origin() == value.origin
            })
        {
            active.invalid = true;
            return;
        }
        active.invalid |= active.rows[index]
            .replace(
                rows.iter()
                    .enumerate()
                    .map(|(offset, row)| (base + offset, row.into_unit(split.source_unit())))
                    .collect(),
            )
            .is_some();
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
        self.complete.insert(
            site.call,
            Some(Receipt {
                site: site.clone(),
                early: [then, other],
                terminal: (base, fact),
            }),
        );
    }
}
