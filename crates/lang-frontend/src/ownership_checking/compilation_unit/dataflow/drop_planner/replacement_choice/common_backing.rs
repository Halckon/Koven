//! A checked conditional may preserve one named backing without joining closure layouts.
use super::*;
use crate::ownership_checking::UnitDropPoint;

pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) struct CommonPlans<'a> {
    sites: super::super::PlannerIndex<BTreeMap<UnitExpressionId, &'a Witness>>,
    active: Option<Hold<'a>>,
    failed: Option<UnitExpressionId>,
    complete: Vec<Receipt>,
}

struct Hold<'a> {
    proof: &'a Witness,
    former: OwnedValue,
    former_drop: Option<Row>,
    assignment: UnitExpressionId,
    rhs: UnitExpressionId,
    call: UnitExpressionId,
    selected: OwnedValue,
    backing: OwnedValue,
}

pub(in crate::ownership_checking::compilation_unit) type Row = (usize, UnitDropFact);

#[derive(Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Receipt {
    pub(in crate::ownership_checking::compilation_unit) proof: Witness,
    pub(in crate::ownership_checking::compilation_unit) rows: [Row; 3],
}

pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) struct Terminal<'a> {
    hold: Hold<'a>,
    final_holder_drop: Row,
}

impl Terminal<'_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) const fn assignment(
        &self,
    ) -> UnitExpressionId {
        self.hold.assignment
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn backing(
        &self,
    ) -> &OwnedValue {
        &self.hold.backing
    }

    fn actual_rows(&self, backing: Row) -> Option<[Row; 3]> {
        let proof = self.hold.proof;
        let old = self.hold.former_drop?;
        let end = UnitDropPoint::CallReturn(proof.site.final_call);
        let actual = [old, self.final_holder_drop, backing];
        let expected = [
            (
                UnitDropPoint::AfterExpression(proof.site.rhs),
                UnitDropTarget::Named(proof.site.root),
            ),
            (end, UnitDropTarget::Named(proof.site.root)),
            (end, UnitDropTarget::Named(proof.common_backing()?)),
        ];
        (actual[0].0 < actual[1].0
            && actual[1].0 < actual[2].0
            && actual
                .iter()
                .zip(expected)
                .all(|((_, row), (point, target))| row.point() == point && row.target() == target))
        .then_some(actual)
    }
}

impl<'a> CommonPlans<'a> {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn fork_empty(
        &mut self,
    ) -> Self {
        Self {
            sites: self.sites.share(),
            active: None,
            failed: None,
            complete: Vec::new(),
        }
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn new(
        checker: &'a Checker<'_>,
    ) -> Self {
        Self {
            sites: checker
                .replacement_choice
                .complete
                .values()
                .flatten()
                .filter(|proof| proof.is_passive_backing())
                .map(|proof| (proof.site.assignment, proof))
                .collect::<BTreeMap<_, _>>()
                .into(),
            active: None,
            failed: None,
            complete: Vec::new(),
        }
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn begin(
        &mut self,
        assignment: UnitExpressionId,
        rhs: UnitExpressionId,
        binder: UnitSymbolId,
        former: Option<&OwnedValue>,
        formation: Option<ExpressionId>,
        state: &ValueState,
    ) {
        let Some(proof) = self.sites.get(&assignment) else {
            return;
        };
        let Some(source) = proof.common_backing() else {
            return;
        };
        let entry = |symbol| state.position(symbol).map(|i| state.values[i].clone());
        if self.active.is_some()
            || rhs != proof.site.rhs
            || binder != proof.site.root
            || formation != Some(proof.site.old.formation.expression())
            || former.is_none_or(|old| old.symbol != binder)
            || state.closures.contains_key(&binder)
        {
            self.fail(assignment);
            return;
        }
        let (Some(selected), Some(backing)) = (entry(binder), entry(source)) else {
            self.fail(assignment);
            return;
        };
        if former.is_some_and(|old| old == &selected) {
            self.fail(assignment);
            return;
        }
        let Some(former) = former else {
            return;
        };
        self.active = Some(Hold {
            proof,
            former: former.clone(),
            former_drop: None,
            assignment,
            rhs,
            call: proof.site.final_call,
            selected,
            backing,
        });
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn protects(
        &mut self,
        symbol: UnitSymbolId,
        point: UnitDropPoint,
    ) -> bool {
        let Some(hold) = self
            .active
            .as_ref()
            .filter(|hold| hold.backing.symbol == symbol)
        else {
            return false;
        };
        if point == UnitDropPoint::AfterExpression(hold.rhs) {
            return true;
        }
        self.fail(hold.assignment);
        false
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn tracks_holder(
        &self,
        symbol: UnitSymbolId,
    ) -> bool {
        self.active
            .as_ref()
            .is_some_and(|hold| hold.selected.symbol == symbol)
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn finish(
        &mut self,
        value: &OwnedValue,
        point: UnitDropPoint,
        actual_drop: Option<Row>,
        state: &ValueState,
    ) -> Option<Terminal<'a>> {
        let hold = self.active.as_mut()?;
        if value.symbol != hold.selected.symbol {
            return None;
        }
        let assignment = hold.assignment;
        if point == UnitDropPoint::AfterExpression(hold.rhs) {
            if value != &hold.former || actual_drop.is_none() || hold.former_drop.is_some() {
                self.fail(assignment);
            } else {
                hold.former_drop = actual_drop;
            }
            return None;
        }
        let Some(final_holder_drop) = actual_drop else {
            self.fail(assignment);
            return None;
        };
        if point != UnitDropPoint::CallReturn(hold.call)
            || value != &hold.selected
            || hold.former_drop.is_none()
            || !state
                .position(hold.backing.symbol)
                .is_some_and(|i| state.values[i] == hold.backing)
        {
            self.fail(assignment);
            return None;
        }
        Some(Terminal {
            hold: self.active.take()?,
            final_holder_drop,
        })
    }

    /// Narrow pre-projection check. Only actual action rows enter here; no
    /// global unqualified End or fabricated second concrete environment is emitted.
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn finish_backing(
        &mut self,
        terminal: Terminal<'a>,
        backing: Option<Row>,
    ) {
        let Some(rows) = backing.and_then(|drop| terminal.actual_rows(drop)) else {
            self.fail(terminal.hold.assignment);
            return;
        };
        self.complete.push(Receipt {
            proof: terminal.hold.proof.clone(),
            rows,
        });
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn into_receipts(
        self,
    ) -> Vec<Receipt> {
        self.complete
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn fail(
        &mut self,
        assignment: UnitExpressionId,
    ) {
        self.failed.get_or_insert(assignment);
        self.active = None;
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn failure(
        &self,
    ) -> Option<UnitExpressionId> {
        self.failed
            .or_else(|| self.active.as_ref().map(|hold| hold.assignment))
    }
}
