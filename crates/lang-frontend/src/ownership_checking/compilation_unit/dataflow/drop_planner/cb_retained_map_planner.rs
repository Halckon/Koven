//! Planner-owned, bounded retained Map observation; cannot choose a lowering route.
//! The existing independent thread-local oracle is not used. A proof exists
//! only after the actual root traversal, exact branch takes and call drains.
use super::super::conditional_alias::retained_map_source::{Candidate, Site};
use super::*;
use crate::{
    ownership_checking::{
        LoanKind, UnitDropFact, UnitDropPoint, UnitDropTarget,
        UnitIterationCleanupAction as Action, UnitLoanFact, UnitLoanTarget,
        UnitReceiverOwnershipFact, UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
    },
    type_checking::{UnitCallReceiverOrigin, UnitExpressionId},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CallEvidence {
    pub(super) receiver_loan: UnitLoanFact,
    pub(super) receiver: UnitReceiverOwnershipFact,
    pub(super) key: UnitLoanFact,
    pub(super) callback: UnitLoanFact,
}

impl CallEvidence {
    fn actions(&self) -> [Action; 3] {
        [
            Action::EndReceiverLoan(self.receiver.clone()),
            Action::EndCallLoan(self.key.clone()),
            Action::EndCallLoan(self.callback.clone()),
        ]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CallRetirement {
    pub(super) checked: CallEvidence,
    pub(super) registered: [Action; 3],
    pub(super) removed: [Action; 3],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit::dataflow) struct Proof {
    pub(super) source: Candidate,
    pub(super) roots: [OwnedValue; 2],
    pub(super) holders: [OwnedValue; 2],
    pub(super) taken: [OwnedValue; 2],
    pub(super) skipped: [UnitDropFact; 2],
    pub(super) selected: OwnedValue,
    pub(super) calls: [CallRetirement; 3],
    pub(super) selected_drop: UnitDropFact,
    pub(super) root_drops: [UnitDropFact; 2],
}

#[derive(Clone)]
struct Checked {
    source: Candidate,
    calls: [CallEvidence; 3],
}

#[derive(Default)]
pub(super) struct Plans {
    // Root-local source nominations, checked actual loan rows indexed once.
    sites: BTreeMap<usize, Checked>,
    nominations: usize,
    active: Option<Box<Current>>,
    pub(super) complete: Vec<Proof>,
}

fn unique_place(loan: &UnitLoanFact, symbol: UnitSymbolId) -> bool {
    matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == symbol)
}

fn checked_call(
    checker: &Checker<'_>,
    source: &Candidate,
    site: &Site,
    loans: &[&UnitLoanFact],
    receivers: &[&UnitReceiverOwnershipFact],
) -> Option<CallEvidence> {
    let [_, _, _] = loans else { return None };
    let [receiver] = receivers else { return None };
    let call = site.call;
    if !checker.entered_calls.contains(&call)
        || checker.call_dispatch.get(&call) != Some(&true)
        || !checker.completed_arguments.contains(&site.key)
        || !checker.completed_arguments.contains(&site.action)
        || receiver.call() != call
        || receiver.kind() != UnitReceiverOwnershipKind::SharedLoan
        || receiver.source() != UnitCallReceiverOrigin::Expression(site.receiver)
        || !matches!(receiver.target(), UnitReceiverOwnershipTarget::Place(p)
            if p.is_root() && p.root() == source.receiver)
        || receiver.is_receiver_reservation()
        || receiver.activation_point().is_some()
    {
        return None;
    }
    let checked = |operand| {
        let mut matches = loans
            .iter()
            .copied()
            .filter(|loan| loan.argument() == operand);
        let loan = matches.next()?;
        (matches.next().is_none() && loan.call() == call && loan.kind() == LoanKind::Shared)
            .then(|| loan.clone())
    };
    let receiver_loan = checked(site.receiver)?;
    let key = checked(site.key)?;
    let callback = checked(site.action)?;
    if !unique_place(&receiver_loan, source.receiver)
        || !matches!(key.target(), UnitLoanTarget::Temporary(id) if *id == site.key)
        || !unique_place(&callback, source.split.2)
    {
        return None;
    }
    Some(CallEvidence {
        receiver_loan,
        receiver: (**receiver).clone(),
        key,
        callback,
    })
}

impl Plans {
    pub(super) fn new(checker: &Checker<'_>) -> Self {
        let roots: BTreeSet<_> = checker
            .parsed
            .roots()
            .iter()
            .map(|root| root.index())
            .collect();
        let declarations = checker.names.index().declarations();
        let start =
            declarations.partition_point(|d| d.source_unit().index() < checker.source_unit.index());
        let mut candidates = BTreeMap::new();
        let mut nominations = 0;
        for d in declarations[start..]
            .iter()
            .take_while(|d| d.source_unit() == checker.source_unit)
        {
            if roots.contains(&d.root().index()) {
                let candidate = checker.retained_map_source_root(d.id(), d.root());
                nominations += usize::from(candidate.is_some());
                if let std::collections::btree_map::Entry::Vacant(entry) =
                    candidates.entry(d.root().index())
                {
                    entry.insert(candidate);
                } else {
                    candidates.insert(d.root().index(), None);
                }
            }
        }
        if candidates.values().all(Option::is_none) {
            return Self {
                nominations,
                ..Self::default()
            };
        }
        // These are the stable source suffixes, not all earlier source units.
        let mut loans = BTreeMap::<_, Vec<_>>::new();
        for loan in &checker.loans[checker.source_loan_base..] {
            if loan.call().source_unit() == checker.source_unit {
                loans.entry(loan.call()).or_default().push(loan);
            }
        }
        let mut receivers = BTreeMap::<_, Vec<_>>::new();
        for receiver in &checker.receiver_facts[checker.source_receiver_base..] {
            if receiver.call().source_unit() == checker.source_unit {
                receivers.entry(receiver.call()).or_default().push(receiver);
            }
        }
        let sites = candidates
            .into_iter()
            .filter_map(|(item, source)| {
                let source = source?;
                let call = |site: &Site| {
                    checked_call(
                        checker,
                        &source,
                        site,
                        loans.get(&site.call)?.as_slice(),
                        receivers.get(&site.call)?.as_slice(),
                    )
                };
                let [first, second, third] = &source.sites;
                let calls = [call(first)?, call(second)?, call(third)?];
                Some((item, Checked { source, calls }))
            })
            .collect();
        Self {
            sites,
            nominations,
            ..Self::default()
        }
    }
}

fn present(state: &ValueState, symbol: UnitSymbolId) -> Option<&OwnedValue> {
    state.position(symbol).map(|i| &state.values[i])
}

fn exact_drop(row: UnitDropFact, owner: &OwnedValue, point: UnitDropPoint) -> bool {
    row.point() == point
        && row.target() == UnitDropTarget::Named(owner.symbol)
        && row.value_origin() == owner.origin
        && !row.is_conditional_temporary()
}

struct Current {
    root: ItemId,
    checked: Checked,
    first_fact: usize,
    pre: Option<([OwnedValue; 2], [OwnedValue; 2])>,
    skipped: [Option<UnitDropFact>; 2],
    taken: [Option<OwnedValue>; 2],
    arm: Option<usize>,
    completed_arms: usize,
    selected: Option<OwnedValue>,
    completed_calls: usize,
    draining: Option<usize>,
    registered: [Option<[Action; 3]>; 3],
    removed: [Vec<Action>; 3],
    invalid: bool,
}

impl Current {
    fn source(&self) -> &Candidate {
        &self.checked.source
    }

    fn before_split(&mut self, state: &ValueState, checker: &Checker<'_>) -> Option<()> {
        if self.pre.is_some() || state.values.len() != 4 {
            return None;
        }
        let source = self.source();
        let [a, b] = &source.roots;
        let [x, y] = &source.holders;
        let roots = [
            present(state, a.root)?.clone(),
            present(state, b.root)?.clone(),
        ];
        let holders = [
            present(state, x.symbol)?.clone(),
            present(state, y.symbol)?.clone(),
        ];
        let owners = [&roots[0], &roots[1], &holders[0], &holders[1]];
        for (i, owner) in owners.iter().enumerate() {
            if owner.owner.is_none()
                || owner.origin.source_id() != checker.parsed.source_id()
                || owners[..i].iter().any(|old| old.owner == owner.owner)
            {
                return None;
            }
        }
        for h in &source.holders {
            if state.closures.get(&h.symbol) != Some(&h.capture.formation.expression())
                || state.closure_asap.get(&h.symbol) != Some(&true)
            {
                return None;
            }
        }
        if present(state, source.split.2).is_some() {
            return None;
        }
        self.pre = Some((roots, holders));
        Some(())
    }

    fn entry(&mut self, branch: usize, rows: &[PlannerDropFact]) -> Option<()> {
        let (_, holders) = self.pre.as_ref()?;
        let [row] = rows else { return None };
        if branch != self.completed_arms || branch >= 2 || self.arm.is_some() {
            return None;
        }
        let split = self.source().split.1;
        let row = row.into_unit(split.source_unit());
        if !exact_drop(
            row,
            &holders[1 - branch],
            UnitDropPoint::BranchEntry {
                control: split,
                branch,
            },
        ) {
            return None;
        }
        if self.skipped[branch].replace(row).is_some() {
            return None;
        }
        Some(())
    }

    fn take(&mut self, expression: UnitExpressionId, value: Option<&OwnedValue>) -> Option<()> {
        let i = self.arm?;
        let (_, holders) = self.pre.as_ref()?;
        if expression != self.source().arm_reads[i] || value != Some(&holders[i]) {
            return None;
        }
        if self.taken[i].replace(value?.clone()).is_some() {
            return None;
        }
        Some(())
    }

    fn preserves_roots(&self, state: &ValueState) -> bool {
        self.pre.as_ref().is_some_and(|(roots, holders)| {
            roots
                .iter()
                .all(|root| present(state, root.symbol) == Some(root))
                && holders
                    .iter()
                    .all(|holder| present(state, holder.symbol).is_none())
        })
    }

    fn insert(&mut self, symbol: UnitSymbolId, state: &ValueState) -> Option<()> {
        if self.completed_arms != 2
            || self.arm.is_some()
            || symbol != self.source().split.2
            || self.selected.is_some()
            || !self.preserves_roots(state)
            || state.values.len() != 3
        {
            return None;
        }
        // The actual merged binding has no concrete owner ID. Do not synthesize one.
        let actual = present(state, symbol)?;
        if actual.owner.is_some() {
            return None;
        }
        self.selected = Some(actual.clone());
        Some(())
    }

    fn before_return(&mut self, call: UnitExpressionId, state: &ValueState) -> Option<()> {
        let i = self.completed_calls;
        if i >= 3
            || self.source().sites[i].call != call
            || self.draining.is_some()
            || !self.preserves_roots(state)
            || present(state, self.source().split.2) != self.selected.as_ref()
            || self.selected.is_none()
        {
            return None;
        }
        let expected = self.checked.calls[i].actions();
        let mut actual = state
            .pending_loans
            .iter()
            .map(|p| &p.0)
            .filter(|action| belongs(action, call));
        let actual_rows = [
            actual.next()?.clone(),
            actual.next()?.clone(),
            actual.next()?.clone(),
        ];
        if expected != actual_rows
            || actual.next().is_some()
            || self.registered[i].replace(actual_rows).is_some()
        {
            return None;
        }
        self.draining = Some(0);
        Some(())
    }

    fn drain(&mut self, call: UnitExpressionId, action: &Action) -> Option<()> {
        let i = self.completed_calls;
        let step = self.draining?;
        if i >= 3
            || self.source().sites[i].call != call
            || self.checked.calls[i].actions().get(step) != Some(action)
        {
            return None;
        }
        self.removed[i].push(action.clone());
        self.draining = Some(step + 1);
        Some(())
    }

    fn after_return(&mut self, call: UnitExpressionId, state: &ValueState) -> Option<()> {
        let i = self.completed_calls;
        if i >= 3
            || self.source().sites[i].call != call
            || self.draining != Some(3)
            || !self.preserves_roots(state)
            || state.pending_loans.iter().any(|p| belongs(&p.0, call))
        {
            return None;
        }
        let selected = present(state, self.source().split.2);
        if if i == 2 {
            selected.is_some()
        } else {
            selected != self.selected.as_ref()
        } {
            return None;
        }
        self.completed_calls += 1;
        self.draining = None;
        Some(())
    }

    fn finish(self, facts: &[PlannerDropFact]) -> Option<Proof> {
        if self.invalid
            || self.completed_arms != 2
            || self.completed_calls != 3
            || self.draining.is_some()
        {
            return None;
        }
        let (roots, holders) = self.pre?;
        let selected = self.selected?;
        let [Some(t0), Some(t1)] = self.taken else {
            return None;
        };
        let [Some(s0), Some(s1)] = self.skipped else {
            return None;
        };
        let source = self.checked.source;
        let watched = [
            roots[0].symbol,
            roots[1].symbol,
            holders[0].symbol,
            holders[1].symbol,
            selected.symbol,
            source.receiver,
        ];
        let mut drops = facts.get(self.first_fact..)?.iter().map(|row|row.into_unit(source.scope.source_unit()))
            .filter(|row| matches!(row.target(),UnitDropTarget::Named(symbol) if watched.contains(&symbol)));
        if drops.next() != Some(s0) || drops.next() != Some(s1) {
            return None;
        }
        let selected_drop = drops.next()?;
        let root_drops = [drops.next()?, drops.next()?];
        if !exact_drop(
            selected_drop,
            &selected,
            UnitDropPoint::CallReturn(source.sites[2].call),
        ) || !exact_drop(
            root_drops[0],
            &roots[0],
            UnitDropPoint::CallReturn(source.roots[0].call),
        ) || !exact_drop(
            root_drops[1],
            &roots[1],
            UnitDropPoint::CallReturn(source.roots[1].call),
        ) || drops.next().is_some()
        {
            return None;
        }
        let [Some(r0), Some(r1), Some(r2)] = self.registered else {
            return None;
        };
        let [d0, d1, d2] = self.removed;
        let [c0, c1, c2] = self.checked.calls;
        let retirement = |checked: CallEvidence, registered: [Action; 3], removed: Vec<Action>| {
            let removed: [Action; 3] = removed.try_into().ok()?;
            (registered == checked.actions() && removed == registered).then_some(CallRetirement {
                checked,
                registered,
                removed,
            })
        };
        let calls = [
            retirement(c0, r0, d0)?,
            retirement(c1, r1, d1)?,
            retirement(c2, r2, d2)?,
        ];
        Some(Proof {
            source,
            roots,
            holders,
            taken: [t0, t1],
            skipped: [s0, s1],
            selected,
            calls,
            selected_drop,
            root_drops,
        })
    }
}

fn belongs(action: &Action, call: UnitExpressionId) -> bool {
    match action {
        Action::EndCallLoan(loan) => loan.call() == call,
        Action::EndReceiverLoan(loan) => loan.call() == call,
        _ => false,
    }
}

// Failed proof is sticky. No event is manufactured and no ordinary planner
// action changes; all calls are no-ops if this root was not nominated.
impl DropPlanner<'_, '_> {
    pub(super) fn retained_map_begin_root(&mut self, root: ItemId) {
        let plans = &mut self.alias_cleanup.retained_map;
        if let Some(checked) = plans.sites.get(&root.index()).cloned() {
            plans.active = Some(Box::new(Current {
                root,
                checked,
                first_fact: self.facts.len(),
                pre: None,
                skipped: [None, None],
                taken: [None, None],
                arm: None,
                completed_arms: 0,
                selected: None,
                completed_calls: 0,
                draining: None,
                registered: [None, None, None],
                removed: [Vec::new(), Vec::new(), Vec::new()],
                invalid: false,
            }));
        } else {
            plans.active = None;
        }
    }
    pub(super) fn retained_map_finish_root(&mut self, root: ItemId, succeeded: bool) {
        let plans = &mut self.alias_cleanup.retained_map;
        if let Some(current) = plans.active.take()
            && current.root == root
            && succeeded
            && let Some(proof) = current.finish(&self.facts)
        {
            plans.complete.push(proof);
        }
    }
    pub(super) fn retained_map_before_split(&mut self, statement: StatementId, state: &ValueState) {
        if let Some(c) = self.alias_cleanup.retained_map.active.as_mut()
            && c.source().split.0.statement() == statement
        {
            c.invalid |= c.before_split(state, self.checker).is_none();
        }
    }
    pub(super) fn retained_map_branch_entry(
        &mut self,
        split: ExpressionId,
        branch: usize,
        first: usize,
    ) {
        if let Some(c) = self.alias_cleanup.retained_map.active.as_mut()
            && c.source().split.1.expression() == split
        {
            c.invalid |= self
                .facts
                .get(first..)
                .is_none_or(|facts| c.entry(branch, facts).is_none());
        }
    }
    pub(super) fn retained_map_arm_start(&mut self, split: ExpressionId, branch: usize) {
        if let Some(c) = self.alias_cleanup.retained_map.active.as_mut()
            && c.source().split.1.expression() == split
        {
            if branch >= 2
                || branch != c.completed_arms
                || c.skipped[branch].is_none()
                || c.arm.replace(branch).is_some()
            {
                c.invalid = true;
            }
        }
    }
    pub(super) fn retained_map_arm_end(&mut self, split: ExpressionId, branch: usize) {
        if let Some(c) = self.alias_cleanup.retained_map.active.as_mut()
            && c.source().split.1.expression() == split
        {
            if branch >= 2
                || c.arm.take() != Some(branch)
                || c.taken[branch].is_none()
                || c.completed_arms != branch
            {
                c.invalid = true;
            } else {
                c.completed_arms += 1;
            }
        }
    }
    pub(super) fn retained_map_take(
        &mut self,
        expression: ExpressionId,
        value: Option<&OwnedValue>,
    ) {
        let id = self.checker.unit_expression(expression);
        if let Some(c) = self.alias_cleanup.retained_map.active.as_mut()
            && c.arm.is_some()
        {
            c.invalid |= c.take(id, value).is_none();
        }
    }
    pub(super) fn retained_map_insert(
        &mut self,
        statement: StatementId,
        symbol: UnitSymbolId,
        state: &ValueState,
    ) {
        if let Some(c) = self.alias_cleanup.retained_map.active.as_mut()
            && c.source().split.0.statement() == statement
        {
            c.invalid |= c.insert(symbol, state).is_none();
        }
    }
    pub(super) fn retained_map_before_return(&mut self, call: ExpressionId, state: &ValueState) {
        let id = self.checker.unit_expression(call);
        if let Some(c) = self.alias_cleanup.retained_map.active.as_mut()
            && c.source().sites.iter().any(|s| s.call == id)
        {
            c.invalid |= c.before_return(id, state).is_none();
        }
    }
    pub(super) fn retained_map_drain(&mut self, call: UnitExpressionId, action: &Action) {
        if let Some(c) = self.alias_cleanup.retained_map.active.as_mut()
            && c.source().sites.iter().any(|s| s.call == call)
        {
            c.invalid |= c.drain(call, action).is_none();
        }
    }
    pub(super) fn retained_map_after_return(&mut self, call: ExpressionId, state: &ValueState) {
        let id = self.checker.unit_expression(call);
        if let Some(c) = self.alias_cleanup.retained_map.active.as_mut()
            && c.source().sites.iter().any(|s| s.call == id)
        {
            c.invalid |= c.after_return(id, state).is_none();
        }
    }
}

// Only actual completed proofs can be projected. Missing/ambiguous nominated
// source leaves an explicit absent candidate, including across source units.
impl Plans {
    pub(super) fn projected(
        &self,
    ) -> Vec<Option<crate::ownership_checking::UnitRetainedMapChoiceReceipt>> {
        if self.nominations == 0 {
            return Vec::new();
        }
        let receipt = match (self.nominations, self.complete.as_slice()) {
            (1, [proof]) => proof.project(),
            _ => None,
        };
        vec![receipt]
    }
}

impl Proof {
    fn project(&self) -> Option<crate::ownership_checking::UnitRetainedMapChoiceReceipt> {
        use crate::ownership_checking::{
            UnitRetainedMapChoiceReceipt, UnitRetainedMapHolder, UnitRetainedMapRoot,
            UnitRetainedMapSite,
        };
        if self.taken != self.holders
            || self.selected.owner.is_some()
            || self.selected.symbol != self.source.split.2
            || self
                .roots
                .iter()
                .chain(&self.holders)
                .any(|value| value.owner.is_none())
        {
            return None;
        }
        let source = &self.source;
        Some(UnitRetainedMapChoiceReceipt {
            scope: source.scope,
            caller: source.caller,
            selector: source.selector,
            split: source.split,
            receiver: source.receiver,
            prelude: source.prelude,
            holders: std::array::from_fn(|i| {
                let holder = &source.holders[i];
                UnitRetainedMapHolder {
                    declaration: holder.declaration,
                    symbol: holder.symbol,
                    formation: holder.capture.formation,
                    capture_root: holder.capture.source,
                    capture_span: holder.capture.origin,
                    arm_read: source.arm_reads[i],
                }
            }),
            roots: source.roots.each_ref().map(|root| UnitRetainedMapRoot {
                symbol: root.root,
                statement: root.statement,
                call: root.call,
                read: root.read,
            }),
            sites: std::array::from_fn(|i| {
                let site = &source.sites[i];
                let evidence = &self.calls[i];
                UnitRetainedMapSite {
                    statement: site.declaration,
                    call: site.call,
                    receiver: site.receiver,
                    key: site.key,
                    action: site.action,
                    result: site.result,
                    guard: site.guard,
                    print: site.print,
                    receiver_loan: evidence.checked.receiver_loan.clone(),
                    receiver_end: evidence.checked.receiver.clone(),
                    key_end: evidence.checked.key.clone(),
                    action_end: evidence.checked.callback.clone(),
                    registered: evidence.registered.clone(),
                    removed: evidence.removed.clone(),
                }
            }),
            skipped: self.skipped,
            selected_drop: self.selected_drop,
            root_drops: self.root_drops,
        })
    }
}
