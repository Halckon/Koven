//! Actual per-call actions for the exact complementary same-owner pair.
use super::super::super::super::same_backing_range_retirement::{
    Chains, Receipt, TerminalSeal as Observed,
};
use super::*;
use crate::{
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitDropTarget, UnitLoanTarget},
};

impl DropPlanner<'_, '_> {
    pub(in super::super) fn trace_same_backing_terminal(
        &mut self,
        point: UnitDropPoint,
        state: &ValueState,
    ) {
        let Some(scope) = self.active_same_backing_scope else {
            return;
        };
        if scope.mixed() {
            return;
        }
        let table = &state.paired_range_associations.0;
        let mut sites = table.keys();
        let (Some((outer, _)), Some((peer, _)), None) = (sites.next(), sites.next(), sites.next())
        else {
            return;
        };
        if outer != peer
            || *outer != scope.consumer()
            || outer.source_unit() != self.checker.source_unit
        {
            return;
        }
        let Some((prefix, control, exit)) =
            self.checker.paired_range_return_site(outer.expression())
        else {
            return;
        };
        if point != UnitDropPoint::ControlTransfer(exit)
            && point != UnitDropPoint::CallReturn(*outer)
        {
            return;
        }
        let carriers = prefix.map(|arg| self.checker.unit_expression(arg.value));
        let chain = |carrier| {
            let member = table.get(&(*outer, carrier))?.as_ref()?;
            let upstream = member.upstream.as_ref()?;
            let source = member.source.as_ref()?;
            let child = member.outer.as_ref()?;
            if child.call() != *outer
                || child.argument() != carrier
                || source.call() != carrier
                || source.argument() != upstream.call()
                || [upstream, source, child].iter().any(|loan| {
                    loan.target() != child.target()
                        || loan.kind() != LoanKind::Shared
                        || loan.call().source_unit() != outer.source_unit()
                        || loan.argument().source_unit() != outer.source_unit()
                })
            {
                return None;
            }
            let mut pending = state.pending_loans.iter().filter_map(|row| match &row.0 {
                Action::EndCallLoan(loan)
                    if loan.call() == *outer && loan.argument() == carrier =>
                {
                    Some(loan)
                }
                _ => None,
            });
            if pending.next()? != child || pending.next().is_some() {
                return None;
            }
            Some([upstream.clone(), source.clone(), child.clone()])
        };
        let [Some(left), Some(right)] = carriers.map(chain) else {
            return;
        };
        let UnitLoanTarget::Place(place) = left[2].target() else {
            return;
        };
        if !place.is_root() || left[2].target() != right[2].target() {
            return;
        }
        let mut ids = std::collections::BTreeSet::new();
        if !left
            .iter()
            .chain(&right)
            .all(|loan| ids.insert((loan.call(), loan.argument())))
        {
            return;
        }
        scope.terminal(Observed {
            point,
            control,
            owner: place.root(),
            chains: Chains::RangePair(Box::new([left, right])),
        });
    }
}

use std::cell::{Cell, RefCell};

/// Explicitly scoped, never a validated product and never a fallback route.
pub(in crate::ownership_checking::compilation_unit::dataflow) struct Scope {
    consumer: UnitExpressionId,
    expected_move: UnitExpressionId,
    mixed: bool,
    item: crate::type_checking::UnitItemId,
    journal: RefCell<Journal>,
    sealed: RefCell<Option<Receipt>>,
    authorized: Cell<bool>,
    deliveries: Cell<u8>,
    actual_mixed_move: RefCell<Option<crate::ownership_checking::UnitValueDeliveryFact>>,
}

impl Scope {
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn new(
        consumer: UnitExpressionId,
        expected_move: UnitExpressionId,
        item: crate::type_checking::UnitItemId,
        mixed: bool,
    ) -> Self {
        Self {
            consumer,
            expected_move,
            item,
            mixed,
            journal: RefCell::new(Journal::default()),
            sealed: RefCell::new(None),
            authorized: Cell::new(false),
            deliveries: Cell::new(0),
            actual_mixed_move: RefCell::new(None),
        }
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn consumer(
        &self,
    ) -> UnitExpressionId {
        self.consumer
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn item(
        &self,
    ) -> crate::type_checking::UnitItemId {
        self.item
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn mixed(&self) -> bool {
        self.mixed
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn take_sealed(
        &self,
    ) -> Option<Receipt> {
        self.authorized
            .get()
            .then(|| self.sealed.borrow_mut().take())
            .flatten()
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn matches_seal(
        &self,
        outer: UnitExpressionId,
        check: impl FnOnce(&Receipt) -> bool,
    ) -> bool {
        let passed = outer == self.consumer && self.sealed.borrow().as_ref().is_some_and(check);
        self.authorized.set(self.authorized.get() || passed);
        passed
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn bind_owner(
        &self,
        owner: UnitSymbolId,
    ) -> bool {
        let mut journal = self.journal.borrow_mut();
        let bound = *journal.owner.get_or_insert(owner);
        journal.failed |= bound != owner || owner.source_unit() != self.consumer.source_unit();
        !journal.failed
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn checked_delivery(
        &self,
        fact: &crate::ownership_checking::UnitValueDeliveryFact,
    ) {
        use crate::ownership_checking::{UnitValueDeliveryKind, UnitValueDeliverySource};
        if fact.argument() != self.expected_move {
            return;
        }
        let genuine = fact.kind() == UnitValueDeliveryKind::Move
            && matches!(fact.source(), UnitValueDeliverySource::Place(place)
                if place.is_root() && self.journal.borrow().owner == Some(place.root()));
        let count = self.deliveries.get();
        if self.mixed && genuine && count == 0 {
            *self.actual_mixed_move.borrow_mut() = Some(fact.clone());
        }
        self.deliveries
            .set(if genuine && count == 0 { 1 } else { 2 });
    }

    pub(in super::super) fn terminal(&self, evidence: Observed) {
        self.journal
            .borrow_mut()
            .record(Actual::Terminal(Box::new(evidence)));
    }

    pub(in super::super) fn end(&self, point: UnitDropPoint, loan: &UnitLoanFact) {
        if loan.call() == self.consumer {
            self.journal
                .borrow_mut()
                .record(Actual::End(point, loan.clone()));
        }
    }

    pub(in super::super) fn drop_owner(&self, drop: crate::ownership_checking::UnitDropFact) {
        let mut journal = self.journal.borrow_mut();
        if journal
            .owner
            .is_some_and(|owner| drop.target() == UnitDropTarget::Named(owner))
        {
            journal.record(Actual::Drop(drop));
        }
    }

    pub(in super::super) fn move_owner(&self, expression: UnitExpressionId, owner: UnitSymbolId) {
        let mut journal = self.journal.borrow_mut();
        if journal.owner == Some(owner) {
            journal.record(Actual::Move(expression));
        }
    }

    // Called once after the original planner walk, before the ordinary
    // mismatch diagnostic cancels this still-inaccessible scoped result.
    pub(in super::super) fn seal(&self, guard: Option<UnitExpressionId>) {
        let journal = self.journal.borrow();
        if journal.failed || self.deliveries.get() != 1 {
            return;
        }
        *self.sealed.borrow_mut() = self.checked(&journal.rows, journal.owner, guard);
    }

    fn checked(
        &self,
        rows: &[Actual],
        owner: Option<UnitSymbolId>,
        guard: Option<UnitExpressionId>,
    ) -> Option<Receipt> {
        use Actual::*;
        let [
            Terminal(early),
            End(early_r_at, early_r),
            End(early_l_at, early_l),
            Drop(dropped),
            Terminal(normal),
            End(normal_l_at, normal_l),
            End(normal_r_at, normal_r),
            Move(moved),
        ] = rows
        else {
            return None;
        };
        let UnitDropPoint::ControlTransfer(exit) = early.point else {
            return None;
        };
        let unit = self.consumer.source_unit();
        if exit.source_unit() != unit
            || guard.is_some_and(|guard| guard.source_unit() != unit)
            || moved.source_unit() != unit
            || early.control.source_unit() != unit
            || Some(early.owner) != owner
            || early.owner != normal.owner
            || early.control != normal.control
            || early.chains != normal.chains
            || normal.point != UnitDropPoint::CallReturn(self.consumer)
            || *moved != self.expected_move
            || [*early_r_at, *early_l_at, dropped.point()] != [early.point; 3]
            || dropped.target() != UnitDropTarget::Named(early.owner)
            || [*normal_l_at, *normal_r_at] != [normal.point; 2]
        {
            return None;
        }
        let [left, right] = early.chains.children();
        (left.call() == self.consumer
            && right.call() == self.consumer
            && [early_l, early_r] == [left, right]
            && [normal_l, normal_r] == [left, right])
        .then(|| Receipt {
            consumer: self.consumer,
            item: self.item,
            early: (**early).clone(),
            normal: (**normal).clone(),
            owner_drop: *dropped,
            owner_move: *moved,
            typed_mixed_move: self.actual_mixed_move.borrow().clone(),
            guard,
        })
    }
}

#[derive(Clone)]
enum Actual {
    Terminal(Box<Observed>),
    End(UnitDropPoint, UnitLoanFact),
    Drop(crate::ownership_checking::UnitDropFact),
    Move(UnitExpressionId),
}

#[derive(Default)]
struct Journal {
    owner: Option<UnitSymbolId>,
    rows: Vec<Actual>,
    failed: bool,
}

impl Journal {
    fn record(&mut self, row: Actual) {
        if self.rows.len() == 8 {
            self.failed = true;
        } else if !self.failed {
            self.rows.push(row);
        }
    }
}
