//! Sealed read-only facts consumed by the existing whole-unit backend preflight.
//! This interface does not itself certify source identity or successful preflight.
use super::*;
use crate::name_resolution::UnitSymbolId;
use crate::ownership_checking::borrow_result::UnitBorrowResults;
use crate::type_checking::{UnitExpressionId, UnitStatementId};
use std::collections::{HashMap, HashSet};

mod alias_range_replacement;
mod continuing_range_pair;
pub use continuing_range_pair::ContinuingRangePair;
mod derived_named_range_return;
pub use derived_named_range_return::DerivedNamedRangeReturn;
mod named_range_loop_continuation;
pub use named_range_loop_continuation::NamedRangeLoopContinuation;
/// Pre-checked receipt for one bounded named-Range loop reuse.
/// Callers with AST access must still verify that `body_control` is the sole
/// `if` in `loop_statement`'s body and `observer` is the expression of `end_statement`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NamedRangeLoopReuseControl {
    loop_statement: UnitStatementId,
    body_control: UnitExpressionId,
    end_statement: UnitStatementId,
    observer: UnitExpressionId,
    transfer: Option<NamedRangeLoopTransfer<UnitExpressionId>>,
}

impl NamedRangeLoopReuseControl {
    /// The optional authenticated explicit loop transfer.
    pub const fn transfer(&self) -> Option<NamedRangeLoopTransfer<UnitExpressionId>> {
        self.transfer
    }
    /// The `for` statement iterating the named Range binding.
    pub const fn loop_statement(&self) -> UnitStatementId {
        self.loop_statement
    }
    /// The sole `if` expression inside `loop_statement`'s body.
    pub const fn body_control(&self) -> UnitExpressionId {
        self.body_control
    }
    /// The statement whose `AfterStatement` edge retires the Range binding.
    pub const fn end_statement(&self) -> UnitStatementId {
        self.end_statement
    }
    /// The final read call expression observing the Range binding.
    pub const fn observer(&self) -> UnitExpressionId {
        self.observer
    }
}

pub(crate) mod sealed {
    pub trait Sealed {}
}
/// The exact branching expression and, optionally, its sealed direct terminal arm.
#[derive(Clone, Copy, Debug)]
pub struct ClosedRangeJoinControl {
    control: UnitExpressionId,
    terminal: Option<UnitExpressionId>,
    terminal_move: Option<UnitExpressionId>,
}

impl ClosedRangeJoinControl {
    /// The branching expression selected by the owning product.
    pub const fn control(self) -> UnitExpressionId {
        self.control
    }
    /// The exact terminal arm expression, if present.
    pub const fn terminal(self) -> Option<UnitExpressionId> {
        self.terminal
    }
    /// The certified owner move immediately preceding this terminal arm.
    pub const fn terminal_move(self) -> Option<UnitExpressionId> {
        self.terminal_move
    }
}

/// Only frontend-issued fact owners may implement this query surface.
/// No ownership product, conversion, mutation or arbitrary callback is exposed.
///
/// External callers cannot issue their own fact provider.
/// ```compile_fail,E0277
/// use lang_frontend::ownership_checking::UnitPreflightFacts;
/// struct Forged;
/// impl UnitPreflightFacts for Forged {}
/// ```
pub trait UnitPreflightFacts: sealed::Sealed {
    /// At most one exact complementary pair, on this original qualified body.
    fn same_backing_range(
        &self,
        _item: crate::type_checking::UnitItemId,
    ) -> Option<&SameBackingRangeRetirement> {
        None
    }

    /// Test-only-domain selection; ordinary facts never grant this experimental admission.
    #[cfg(any(feature = "e2-two-source-test-support", feature = "two-source-unit"))]
    fn experimental_two_source_binding(
        &self,
        _binding: UnitSymbolId,
    ) -> Option<two_source_experiment::ExperimentalBinding<'_>> {
        None
    }

    /// Confirm the original closed-branch witness using the ordinary owned
    /// product's actual drop, source-loan, end and value-delivery records.
    fn closed_range_join_controls(&self) -> HashMap<UnitSymbolId, UnitExpressionId> {
        HashMap::new()
    }

    /// Only the exact continuing If, paired to both original Range bindings.
    fn alias_range_replacement_controls(&self) -> HashMap<UnitSymbolId, UnitExpressionId> {
        HashMap::new()
    }

    /// Confirm the closed branch plus any exact terminal arm against the actual product.
    fn closed_range_join_authorities(&self) -> HashMap<UnitSymbolId, ClosedRangeJoinControl> {
        HashMap::new()
    }

    /// Confirm the exact Range loop-body control against actual iteration,
    /// last-use and owner-delivery records.
    fn named_range_loop_reuse_controls(
        &self,
    ) -> HashMap<
        UnitSymbolId,
        (
            UnitExpressionId,
            Option<NamedRangeLoopTransfer<UnitExpressionId>>,
        ),
    > {
        self.named_range_loop_reuse_receipts()
            .into_iter()
            .map(|(symbol, receipt)| (symbol, (receipt.body_control(), receipt.transfer())))
            .collect()
    }

    /// Verify the complete named Range control and observer receipt.
    fn named_range_loop_reuse_receipts(&self) -> HashMap<UnitSymbolId, NamedRangeLoopReuseControl> {
        HashMap::new()
    }

    /// Minimal named Range continuation for exact observer tails or direct break; no raw facts.
    fn named_range_observer_continuations(
        &self,
    ) -> HashMap<crate::type_checking::UnitStatementId, NamedRangeLoopContinuation> {
        HashMap::new()
    }

    /// Authority over a derived child iteration and exact ordered paired terminal cuts.
    fn derived_named_range_returns(
        &self,
    ) -> HashMap<crate::type_checking::UnitStatementId, DerivedNamedRangeReturn> {
        HashMap::new()
    }

    /// Authority derived from real paired lexical cuts and owner moves.
    fn continuing_range_pairs(
        &self,
    ) -> HashMap<crate::type_checking::UnitStatementId, ContinuingRangePair> {
        HashMap::new()
    }

    /// Original binding kind query; no fact reconstruction.
    fn binding_kind(&self, symbol: UnitSymbolId) -> Option<OwnershipBindingKind>;
    /// Original borrow call prefix ends query; no fact reconstruction.
    fn borrow_call_prefix_ends(&self) -> &[UnitBorrowCallPrefixEndFact];
    /// Original borrow forward transports query; no fact reconstruction.
    fn borrow_forward_transports(&self) -> &[UnitBorrowForwardTransportFact];
    /// A completed asymmetric Range retirement, if issued by this owned product.
    fn conditional_range_custody(
        &self,
        _outer: UnitExpressionId,
    ) -> Option<&super::ConditionalRangeCustody> {
        None
    }
    /// A completed paired Range retirement, or no authority to admit it.
    fn paired_range_retirement(
        &self,
        _outer: UnitExpressionId,
    ) -> Option<&super::PairedRangeRetirement> {
        None
    }
    /// Original borrow results query; no fact reconstruction.
    fn borrow_results(&self) -> &UnitBorrowResults;
    /// Exact terminal split and its unique per-arm origin, forwarding and loan rows.
    /// The caller must still verify syntax, declaration identity, types and cleanup.
    fn terminal_map_return(
        &self,
        exit: UnitExpressionId,
        root: UnitSymbolId,
        marker: crate::source::Span,
    ) -> Option<&TerminalMapSplit<UnitExpressionId>>;
    /// Original borrow return origins query; no fact reconstruction.
    fn borrow_return_origins(
        &self,
    ) -> &[BorrowReturnOriginFact<crate::type_checking::UnitExpressionId, UnitLoanTarget>];
    /// Original call argument contracts query; no fact reconstruction.
    fn call_argument_contracts(&self) -> &[UnitCallArgumentOwnershipContract];
    /// Original field replacements query; no fact reconstruction.
    fn field_replacements(&self) -> &[UnitFieldReplaceOwnershipPlan];
    /// Original formed owned locals query; no fact reconstruction.
    fn formed_owned_locals(&self) -> &[UnitSymbolId];
    /// Original loans query; no fact reconstruction.
    fn loans(&self) -> &[UnitLoanFact];
    /// Original nullable when query.
    fn nullable_when(&self, control: UnitExpressionId) -> Option<&UnitNullableWhenOwnershipPlan>;
    /// Indexed ordinary proofs of a fresh lexical result in an isolated List body.
    fn fresh_list_body_borrows(&self) -> HashMap<UnitSymbolId, &UnitIterationOwnershipPlan> {
        HashMap::new()
    }
    /// Original map iterations query; no fact reconstruction.
    fn map_iterations(&self) -> &[UnitMapIterationOwnershipPlan];
    /// Original no carry branches query; no fact reconstruction.
    fn no_carry_branches(&self) -> &[UnitLoopBranchNoCarryFact];
    /// Original no carry break branches query; no fact reconstruction.
    fn no_carry_break_branches(&self) -> &[UnitLoopBreakBranchNoCarryFact];
    /// Original no carry break prefixes query; no fact reconstruction.
    fn no_carry_break_prefixes(&self) -> &[UnitLoopBreakPrefixFact];
    /// Original no carry counter branches query; no fact reconstruction.
    fn no_carry_counter_branches(&self) -> &[UnitLoopCounterBranchNoCarryFact];
    /// Original no carry counter break branches query; no fact reconstruction.
    fn no_carry_counter_break_branches(&self) -> &[UnitLoopCounterBreakBranchNoCarryFact];
    /// Original no carry loops query; no fact reconstruction.
    fn no_carry_loops(&self) -> &[UnitLoopNoCarryFact];
    /// Original no carry prefix counter breaks query; no fact reconstruction.
    fn no_carry_prefix_counter_breaks(&self) -> &[UnitLoopPrefixCounterBreakFact];
    /// Original owns no carry branch query; no fact reconstruction.
    fn owns_no_carry_branch(&self, fact: &UnitLoopBranchNoCarryFact) -> bool;
    /// Original owns no carry break branch query; no fact reconstruction.
    fn owns_no_carry_break_branch(&self, fact: &UnitLoopBreakBranchNoCarryFact) -> bool;
    /// Original owns no carry break prefix query; no fact reconstruction.
    fn owns_no_carry_break_prefix(&self, fact: &UnitLoopBreakPrefixFact) -> bool;
    /// Original owns no carry counter branch query; no fact reconstruction.
    fn owns_no_carry_counter_branch(&self, fact: &UnitLoopCounterBranchNoCarryFact) -> bool;
    /// Original owns no carry counter break branch query; no fact reconstruction.
    fn owns_no_carry_counter_break_branch(
        &self,
        fact: &UnitLoopCounterBreakBranchNoCarryFact,
    ) -> bool;
    /// Original owns no carry loop query; no fact reconstruction.
    fn owns_no_carry_loop(&self, fact: &UnitLoopNoCarryFact) -> bool;
    /// Original owns no carry prefix counter break query; no fact reconstruction.
    fn owns_no_carry_prefix_counter_break(&self, fact: &UnitLoopPrefixCounterBreakFact) -> bool;
}

// The ordinary provider seals its original receipts in one pass for an entire
// preflight. A repeated row poisons the key even if both payloads are identical.
fn insert_unique<K: Copy + std::hash::Hash + Eq, V>(
    rows: &mut HashMap<K, Option<V>>,
    key: K,
    value: V,
) {
    match rows.entry(key) {
        std::collections::hash_map::Entry::Vacant(entry) => {
            entry.insert(Some(value));
        }
        std::collections::hash_map::Entry::Occupied(mut entry) => {
            entry.insert(None);
        }
    }
}

impl CompilationUnitOwnership {
    pub(super) fn index_closed_range_join_controls(
        &self,
        visit: impl FnMut(usize),
    ) -> HashMap<UnitSymbolId, UnitExpressionId> {
        self.index_closed_range_join_authorities(visit)
            .into_iter()
            .map(|(symbol, authority)| (symbol, authority.control()))
            .collect()
    }

    fn index_closed_range_join_authorities(
        &self,
        mut visit: impl FnMut(usize),
    ) -> HashMap<UnitSymbolId, ClosedRangeJoinControl> {
        let results = self.borrow_results();
        let candidates = results.closed_range_joins.iter();
        let pairs = &results.closed_range_pairs;
        let candidates = candidates.chain(pairs.iter().flat_map(|pair| pair.lanes.iter()));
        if candidates.clone().next().is_none() {
            return HashMap::new();
        }
        let pair_points: HashSet<_> = pairs
            .iter()
            .flat_map(|pair| pair.lanes.iter().filter_map(|lane| lane.terminal))
            .map(UnitDropPoint::ControlTransfer)
            .collect();
        let mut pair_early_drops = HashMap::<_, Vec<_>>::new();
        let mut pair_early_ends = HashMap::<_, Vec<_>>::new();
        let mut joins = HashMap::new();
        let mut roots = HashSet::new();
        for join in candidates {
            visit(0);
            insert_unique(&mut joins, join.binding, join);
            roots.insert(join.root);
            if let Some(movement) = join.terminal_move {
                roots.insert(movement.root);
            }
            if let Some(proof) = join.continuing_move {
                roots.insert(proof.movement.root);
            }
        }
        let mut drops = HashMap::new();
        for drop in self.drops() {
            visit(1);
            if pair_points.contains(&drop.point()) {
                pair_early_drops
                    .entry(drop.point())
                    .or_default()
                    .push(drop.target());
            }
            if let UnitDropTarget::Named(root) = drop.target()
                && roots.contains(&root)
            {
                insert_unique(&mut drops, root, drop);
            }
        }
        let mut ends = HashMap::new();
        let mut early_ends = HashMap::new();
        let mut unexpected_ends = HashSet::new();
        for end in results.ends() {
            visit(2);
            if pair_points.contains(&end.point()) {
                pair_early_ends
                    .entry(end.point())
                    .or_default()
                    .push(end.binding());
            }
            if let Some(Some(join)) = joins.get(&end.binding()) {
                if end.point() == join.end {
                    insert_unique(&mut ends, end.binding(), end.point());
                } else if join
                    .terminal
                    .is_some_and(|terminal| end.point() == UnitDropPoint::ControlTransfer(terminal))
                {
                    insert_unique(&mut early_ends, end.binding(), ());
                } else {
                    unexpected_ends.insert(end.binding());
                }
            }
        }
        let mut bindings = HashMap::new();
        let mut loan_keys = HashSet::new();
        for fact in results.bindings() {
            visit(3);
            if joins.contains_key(&fact.binding()) {
                insert_unique(&mut bindings, fact.binding(), fact);
                if let Some(source) = fact.source_loan() {
                    loan_keys.insert((source.call(), source.argument()));
                }
            }
        }
        let mut loans = HashMap::new();
        for loan in self.loans() {
            visit(4);
            let key = (loan.call(), loan.argument());
            if loan_keys.contains(&key) {
                insert_unique(&mut loans, key, loan);
            }
        }
        let mut moves = HashMap::new();
        for delivery in self.value_deliveries() {
            visit(5);
            if delivery.kind() == UnitValueDeliveryKind::Move
                && let Some(place) = delivery.place()
                && roots.contains(&place.root())
            {
                insert_unique(&mut moves, place.root(), delivery);
            }
        }
        let authorities: HashMap<_, _> = joins
            .into_iter()
            .filter_map(|(binding, join)| {
                visit(6);
                let join = join?;
                if unexpected_ends.contains(&binding)
                    || join.control.source_unit() != binding.source_unit()
                    || ends.get(&binding).copied().flatten() != Some(join.end)
                    || !matches!(join.end, UnitDropPoint::AfterStatement(_))
                {
                    return None;
                }
                if let Some(terminal) = join.terminal {
                    if terminal.source_unit() != binding.source_unit()
                        || terminal == join.control
                        || early_ends.get(&binding).copied().flatten().is_none()
                    {
                        return None;
                    }
                    let drop = (*drops.get(&join.root)?)?;
                    if drop.point() != UnitDropPoint::ControlTransfer(terminal)
                        || drop.is_conditional_temporary()
                    {
                        return None;
                    }
                } else if drops.contains_key(&join.root) {
                    return None;
                }
                if let Some(movement) = join.terminal_move {
                    let terminal = join.terminal?;
                    let normal_drop = (*drops.get(&movement.root)?)?;
                    let delivery = (*moves.get(&movement.root)?)?;
                    if movement.root == binding
                        || movement.root == join.root
                        || movement.root.source_unit() != binding.source_unit()
                        || movement.call.source_unit() != binding.source_unit()
                        || movement.operand.source_unit() != binding.source_unit()
                        || movement.call == terminal
                        || movement.call == join.consume
                        || normal_drop.is_conditional_temporary()
                        || normal_drop.point()
                            != (UnitDropPoint::BranchExit {
                                control: join.control,
                                branch: 1,
                            })
                        || delivery.call() != movement.call
                        || delivery.argument() != movement.operand
                        || !delivery.place().is_some_and(|place| place.is_root())
                    {
                        return None;
                    }
                }
                if let Some(proof) = join.continuing_move {
                    let movement = proof.movement;
                    let false_drop = (*drops.get(&movement.root)?)?;
                    let delivery = (*moves.get(&movement.root)?)?;
                    if join.terminal.is_some()
                        || join.terminal_move.is_some()
                        || movement.root == binding
                        || movement.root == join.root
                        || movement.root.source_unit() != binding.source_unit()
                        || movement.call.source_unit() != binding.source_unit()
                        || movement.operand.source_unit() != binding.source_unit()
                        || movement.call == join.consume
                        || false_drop.is_conditional_temporary()
                        || false_drop.value_origin() != proof.birth
                        || false_drop.point()
                            != (UnitDropPoint::BranchExit {
                                control: join.control,
                                branch: 1,
                            })
                        || delivery.call() != movement.call
                        || delivery.argument() != movement.operand
                        || !delivery.place().is_some_and(|place| place.is_root())
                    {
                        return None;
                    }
                }
                let fact = bindings.get(&binding).copied().flatten()?;
                let source = fact.source_loan()?;
                let loan = loans
                    .get(&(source.call(), source.argument()))
                    .copied()
                    .flatten()?;
                if fact.storage() != BorrowBindingStorage::NewRangeDescriptor
                    || !matches!(fact.origin(), UnitLoanTarget::Place(place) if place.is_root()
                    && place.root() == join.root)
                    || loan.target() != fact.origin()
                    || loan.kind() != LoanKind::Shared
                {
                    return None;
                }
                let delivery = moves.get(&join.root).copied().flatten()?;
                (delivery.call() == join.consume
                    && delivery.argument() == join.consumed_operand
                    && delivery.place().is_some_and(|place| place.is_root()))
                .then_some((
                    binding,
                    ClosedRangeJoinControl {
                        control: join.control,
                        terminal: join.terminal,
                        terminal_move: join.terminal_move.map(|movement| movement.call),
                    },
                ))
            })
            .collect();
        {
            let mut authorities = authorities;
            for pair in pairs {
                let [left, right] = pair.lanes;
                let drops_expected = [right.root, left.root];
                let drops_expected = match pair.owned_entry {
                    None => Some(drops_expected),
                    Some(root)
                        if root == right.root
                            && self.binding_kind(root) == Some(OwnershipBindingKind::Owned) =>
                    {
                        Some([left.root, right.root])
                    }
                    Some(_) => None,
                };
                let common_backing = pair.common_backing;
                let shape = || {
                    let drops_expected = drops_expected?.map(UnitDropTarget::Named);
                    let expected_shape = if common_backing {
                        pair.owned_entry.is_none()
                            && left.root == right.root
                            && left.consume == right.consume
                            && left.consumed_operand == right.consumed_operand
                    } else {
                        left.root != right.root
                            && left.consume != right.consume
                            && left.consumed_operand != right.consumed_operand
                    };
                    let drop_count = if common_backing { 1 } else { 2 };
                    let exit = left.terminal?;
                    let source = left.control.source_unit();
                    let point = UnitDropPoint::ControlTransfer(exit);
                    (self.diagnostics().is_empty() && self.deferred().is_empty()
                        && source == exit.source_unit()
                        && left.control == right.control
                        && right.terminal == Some(exit)
                        && left.binding != right.binding && left.end != right.end && expected_shape
                        && pair.initializers[0] != pair.initializers[1]
                        && pair_early_ends.get(&point).is_some_and(|rows| rows.as_slice() == [right.binding, left.binding])
                        && pair_early_drops.get(&point).is_some_and(|rows| rows.as_slice() == &drops_expected[..drop_count])
                        && pair.lanes.into_iter().zip(pair.initializers).all(|(lane, init)| {
                            [left.binding, right.binding].iter().all(|id| *id != lane.root)
                                && lane.binding.source_unit() == source && lane.root.source_unit() == source
                                && lane.consume.source_unit() == source && lane.consumed_operand.source_unit() == source
                                && init.source_unit() == source
                                && lane.terminal_move.is_none()
                                && matches!(lane.end, UnitDropPoint::AfterStatement(stmt) if stmt.source_unit() == source)
                                && authorities.contains_key(&lane.binding)
                                && bindings.get(&lane.binding).copied().flatten().is_some_and(|fact| {
                                    fact.initializer() == init && fact.parent().is_none()
                                        && fact.upstream_range_source().is_none()
                                        && fact.source_loan().is_some_and(|loan| loan.call() == init && loan.argument().source_unit() == source)
                                })
                        }))
                        .then_some(())
                };
                if shape().is_none() {
                    authorities.remove(&left.binding);
                    authorities.remove(&right.binding);
                }
            }
            authorities
        }
    }
}

impl sealed::Sealed for CompilationUnitOwnership {}
impl UnitPreflightFacts for CompilationUnitOwnership {
    fn same_backing_range(
        &self,
        item: crate::type_checking::UnitItemId,
    ) -> Option<&SameBackingRangeRetirement> {
        self.same_backing_range_at(item)
    }

    fn closed_range_join_controls(&self) -> HashMap<UnitSymbolId, UnitExpressionId> {
        self.index_closed_range_join_controls(|_| {})
    }

    fn alias_range_replacement_controls(&self) -> HashMap<UnitSymbolId, UnitExpressionId> {
        alias_range_replacement::controls(self)
    }

    fn closed_range_join_authorities(&self) -> HashMap<UnitSymbolId, ClosedRangeJoinControl> {
        self.index_closed_range_join_authorities(|_| {})
    }

    fn named_range_loop_reuse_receipts(&self) -> HashMap<UnitSymbolId, NamedRangeLoopReuseControl> {
        CompilationUnitOwnership::named_range_loop_reuse_receipts(self)
    }

    fn named_range_observer_continuations(
        &self,
    ) -> HashMap<crate::type_checking::UnitStatementId, NamedRangeLoopContinuation> {
        named_range_loop_continuation::certify(self)
    }

    fn derived_named_range_returns(
        &self,
    ) -> HashMap<crate::type_checking::UnitStatementId, DerivedNamedRangeReturn> {
        derived_named_range_return::certify(self)
    }

    fn continuing_range_pairs(
        &self,
    ) -> HashMap<crate::type_checking::UnitStatementId, ContinuingRangePair> {
        continuing_range_pair::certify(self)
    }

    fn binding_kind(&self, symbol: UnitSymbolId) -> Option<OwnershipBindingKind> {
        CompilationUnitOwnership::binding_kind(self, symbol)
    }
    fn borrow_call_prefix_ends(&self) -> &[UnitBorrowCallPrefixEndFact] {
        CompilationUnitOwnership::borrow_call_prefix_ends(self)
    }
    fn borrow_forward_transports(&self) -> &[UnitBorrowForwardTransportFact] {
        CompilationUnitOwnership::borrow_forward_transports(self)
    }
    fn conditional_range_custody(
        &self,
        outer: UnitExpressionId,
    ) -> Option<&super::ConditionalRangeCustody> {
        CompilationUnitOwnership::conditional_range_custody(self, outer)
    }
    fn paired_range_retirement(
        &self,
        outer: UnitExpressionId,
    ) -> Option<&super::PairedRangeRetirement> {
        CompilationUnitOwnership::paired_range_retirement(self, outer)
    }

    fn terminal_map_return(
        &self,
        exit: UnitExpressionId,
        root: UnitSymbolId,
        marker: crate::source::Span,
    ) -> Option<&TerminalMapSplit<UnitExpressionId>> {
        self.exact_terminal_map_return(exit, root, marker)
    }
    fn borrow_results(&self) -> &UnitBorrowResults {
        CompilationUnitOwnership::borrow_results(self)
    }
    fn borrow_return_origins(
        &self,
    ) -> &[BorrowReturnOriginFact<crate::type_checking::UnitExpressionId, UnitLoanTarget>] {
        CompilationUnitOwnership::borrow_return_origins(self)
    }
    fn call_argument_contracts(&self) -> &[UnitCallArgumentOwnershipContract] {
        CompilationUnitOwnership::call_argument_contracts(self)
    }
    fn field_replacements(&self) -> &[UnitFieldReplaceOwnershipPlan] {
        CompilationUnitOwnership::field_replacements(self)
    }
    fn formed_owned_locals(&self) -> &[UnitSymbolId] {
        CompilationUnitOwnership::formed_owned_locals(self)
    }
    fn loans(&self) -> &[UnitLoanFact] {
        CompilationUnitOwnership::loans(self)
    }
    fn nullable_when(&self, control: UnitExpressionId) -> Option<&UnitNullableWhenOwnershipPlan> {
        CompilationUnitOwnership::nullable_when(self, control)
    }
    fn fresh_list_body_borrows(&self) -> HashMap<UnitSymbolId, &UnitIterationOwnershipPlan> {
        let mut rows = HashMap::new();
        let mut collisions = HashSet::new();
        for plan in self.iterations() {
            let Some(binding) = plan.fresh_local_binding() else {
                continue;
            };
            if !collisions.contains(&binding) && rows.insert(binding, plan).is_some() {
                rows.remove(&binding);
                collisions.insert(binding);
            }
        }
        rows
    }

    fn map_iterations(&self) -> &[UnitMapIterationOwnershipPlan] {
        CompilationUnitOwnership::map_iterations(self)
    }
    fn no_carry_branches(&self) -> &[UnitLoopBranchNoCarryFact] {
        CompilationUnitOwnership::no_carry_branches(self)
    }
    fn no_carry_break_branches(&self) -> &[UnitLoopBreakBranchNoCarryFact] {
        CompilationUnitOwnership::no_carry_break_branches(self)
    }
    fn no_carry_break_prefixes(&self) -> &[UnitLoopBreakPrefixFact] {
        CompilationUnitOwnership::no_carry_break_prefixes(self)
    }
    fn no_carry_counter_branches(&self) -> &[UnitLoopCounterBranchNoCarryFact] {
        CompilationUnitOwnership::no_carry_counter_branches(self)
    }
    fn no_carry_counter_break_branches(&self) -> &[UnitLoopCounterBreakBranchNoCarryFact] {
        CompilationUnitOwnership::no_carry_counter_break_branches(self)
    }
    fn no_carry_loops(&self) -> &[UnitLoopNoCarryFact] {
        CompilationUnitOwnership::no_carry_loops(self)
    }
    fn no_carry_prefix_counter_breaks(&self) -> &[UnitLoopPrefixCounterBreakFact] {
        CompilationUnitOwnership::no_carry_prefix_counter_breaks(self)
    }
    fn owns_no_carry_branch(&self, fact: &UnitLoopBranchNoCarryFact) -> bool {
        CompilationUnitOwnership::owns_no_carry_branch(self, fact)
    }
    fn owns_no_carry_break_branch(&self, fact: &UnitLoopBreakBranchNoCarryFact) -> bool {
        CompilationUnitOwnership::owns_no_carry_break_branch(self, fact)
    }
    fn owns_no_carry_break_prefix(&self, fact: &UnitLoopBreakPrefixFact) -> bool {
        CompilationUnitOwnership::owns_no_carry_break_prefix(self, fact)
    }
    fn owns_no_carry_counter_branch(&self, fact: &UnitLoopCounterBranchNoCarryFact) -> bool {
        CompilationUnitOwnership::owns_no_carry_counter_branch(self, fact)
    }
    fn owns_no_carry_counter_break_branch(
        &self,
        fact: &UnitLoopCounterBreakBranchNoCarryFact,
    ) -> bool {
        CompilationUnitOwnership::owns_no_carry_counter_break_branch(self, fact)
    }
    fn owns_no_carry_loop(&self, fact: &UnitLoopNoCarryFact) -> bool {
        CompilationUnitOwnership::owns_no_carry_loop(self, fact)
    }
    fn owns_no_carry_prefix_counter_break(&self, fact: &UnitLoopPrefixCounterBreakFact) -> bool {
        CompilationUnitOwnership::owns_no_carry_prefix_counter_break(self, fact)
    }
}

impl CompilationUnitOwnership {
    /// Passive validation for the bounded named-Range loop use.
    #[cfg(test)]
    pub(super) fn named_range_loop_reuse_controls(
        &self,
    ) -> HashMap<
        UnitSymbolId,
        (
            UnitExpressionId,
            Option<NamedRangeLoopTransfer<UnitExpressionId>>,
        ),
    > {
        UnitPreflightFacts::named_range_loop_reuse_controls(self)
    }

    pub(super) fn named_range_loop_reuse_receipts(
        &self,
    ) -> HashMap<UnitSymbolId, NamedRangeLoopReuseControl> {
        use UnitIterationCleanupAction as Action;
        use UnitIterationExitKind as Exit;
        let results = self.borrow_results();
        if results.named_range_loop_reuses.is_empty()
            || !self.diagnostics().is_empty()
            || !self.deferred().is_empty()
        {
            return HashMap::new();
        }
        let mut witnesses = HashMap::new();
        for row in &results.named_range_loop_reuses {
            insert_unique(&mut witnesses, row.binding, row);
        }
        let mut ends = HashMap::new();
        let mut bindings = HashMap::new();
        let mut sources = HashSet::new();
        let mut unexpected_ends = HashSet::new();
        for end in results.ends() {
            if let Some(Some(row)) = witnesses.get(&end.binding()) {
                let early = match row.transfer {
                    Some(NamedRangeLoopTransfer::Return(jump)) => {
                        Some(UnitDropPoint::ControlTransfer(jump))
                    }
                    _ => None,
                };
                if end.point() == row.end || Some(end.point()) == early {
                    insert_unique(&mut ends, (end.binding(), end.point()), ());
                } else {
                    unexpected_ends.insert(end.binding());
                }
            }
        }
        for binding in results.bindings() {
            if witnesses.contains_key(&binding.binding()) {
                insert_unique(&mut bindings, binding.binding(), binding);
                if let Some(source) = binding.source_loan() {
                    sources.insert((source.call(), source.argument()));
                }
            }
        }
        let roots: HashSet<_> = witnesses.values().flatten().map(|row| row.root).collect();
        let observers: HashSet<_> = witnesses
            .values()
            .flatten()
            .map(|row| row.observer)
            .collect();
        let mut plans = HashMap::new();
        let mut loans = HashMap::new();
        let mut observer_loans = HashMap::new();
        let mut moves = HashMap::new();
        let mut drops = HashMap::new();
        for plan in self.iterations() {
            insert_unique(&mut plans, plan.descriptor().statement(), plan);
        }
        for loan in self.loans() {
            let key = (loan.call(), loan.argument());
            if sources.contains(&key) {
                insert_unique(&mut loans, key, loan);
            }
            if observers.contains(&loan.call()) {
                insert_unique(&mut observer_loans, loan.call(), loan);
            }
        }
        for delivery in self.value_deliveries() {
            if delivery.kind() == UnitValueDeliveryKind::Move
                && let Some(place) = delivery.place()
                && roots.contains(&place.root())
            {
                insert_unique(&mut moves, place.root(), delivery);
            }
        }
        for drop in self.drops() {
            if let UnitDropTarget::Named(root) = drop.target()
                && roots.contains(&root)
            {
                insert_unique(&mut drops, root, drop);
            }
        }
        witnesses.into_iter().filter_map(|(symbol, row)| {
            let row = row?;
            let UnitDropPoint::LoopExit(statement) = row.loop_exit else { return None; };
            let UnitDropPoint::AfterStatement(end) = row.end else { return None; };
            let source_unit = symbol.source_unit();
            if statement.source_unit() != source_unit || end.source_unit() != source_unit
                || row.root.source_unit() != source_unit
                || [row.source, row.body_control, row.observer, row.consume, row.consumed_operand]
                    .iter().any(|id| id.source_unit() != source_unit)
                || row.body_control == row.source || row.observer == row.consume
                || row.observer == row.source || row.observer == row.body_control
                || row.transfer.is_some_and(|transfer| {
                    let (NamedRangeLoopTransfer::Break(jump) | NamedRangeLoopTransfer::Continue(jump) | NamedRangeLoopTransfer::Return(jump)) = transfer;
                    jump.source_unit() != source_unit
                    || [row.body_control, row.source, row.observer, row.consume, row.consumed_operand]
                        .contains(&jump)
                })
                || unexpected_ends.contains(&symbol)
                || ends.get(&(symbol, row.end)).copied().flatten().is_none()
            { return None; }
            let early_drop = match row.transfer {
                Some(NamedRangeLoopTransfer::Return(jump)) => {
                    let early = UnitDropPoint::ControlTransfer(jump);
                    ends.get(&(symbol, early)).copied().flatten()?;
                    let drop = (*drops.get(&row.root)?)?;
                    if drop.point() != early || drop.is_conditional_temporary() { return None; }
                    Some(drop)
                }
                _ if drops.contains_key(&row.root) => return None,
                _ => None,
            };
            let binding = (*bindings.get(&symbol)?)?;
            let original = binding.source_loan()?;
            let loan = (*loans.get(&(original.call(), original.argument()))?)?;
            let observer_loan = (*observer_loans.get(&row.observer)?)?;
            if binding.storage() != BorrowBindingStorage::NewRangeDescriptor
                || !matches!(binding.origin(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == row.root)
                || loan.target() != binding.origin() || loan.kind() != LoanKind::Shared
                || observer_loan.kind() != LoanKind::Shared
                || observer_loan.target() != binding.origin()
            { return None; }
            let plan = (*plans.get(&statement)?)?;
            if plan.descriptor().source() != row.source
                || plan.descriptor().provider() != crate::type_checking::IterationProvider::RangeView
                || !matches!(plan.source(), Some(UnitLoanTarget::Place(place)) if place.is_root() && place.root() == symbol)
            { return None; }
            let [element] = plan.bindings() else { return None; };
            if element.symbol() == symbol || element.symbol().source_unit() != source_unit
                || element.kind() != OwnershipBindingKind::Shared
            { return None; }
            let mut fallthrough = false;
            let mut exhaustion = false;
            let mut explicit_transfer = None;
            for exit in plan.exits() {
                match exit.kind() {
                    Exit::Fallthrough if !fallthrough => {
                        if !matches!(exit.point(), UnitDropPoint::AfterStatement(body)
                            if body.source_unit() == source_unit)
                            || !matches!(exit.actions(),
                                [Action::EndBinding { statement: owner, symbol: ended }, Action::EndElement(id)]
                                    if *owner == statement && *id == statement && *ended == element.symbol())
                        { return None; }
                        fallthrough = true;
                    }
                    Exit::Exhaustion if !exhaustion && exit.point() == row.loop_exit => {
                        if !matches!(exit.actions(), [Action::FinishProvider(provider), Action::EndSource(source)]
                            if *provider == statement && *source == statement)
                        { return None; }
                        exhaustion = true;
                    }
                    Exit::Break(jump)
                        if explicit_transfer.is_none()
                            && row.transfer == Some(NamedRangeLoopTransfer::Break(jump))
                            && exit.point() == UnitDropPoint::ControlTransfer(jump) =>
                    {
                        if !matches!(exit.actions(), [
                            Action::EndBinding { statement: owner, symbol: ended },
                            Action::EndElement(id),
                            Action::FinishProvider(finish),
                            Action::EndSource(source),
                        ] if *owner == statement && *ended == element.symbol()
                            && *id == statement && *finish == statement && *source == statement)
                        { return None; }
                        explicit_transfer = Some(NamedRangeLoopTransfer::Break(jump));
                    }
                    Exit::Continue(jump)
                        if explicit_transfer.is_none()
                            && row.transfer == Some(NamedRangeLoopTransfer::Continue(jump))
                            && exit.point() == UnitDropPoint::ControlTransfer(jump) =>
                    {
                        if !matches!(exit.actions(), [
                            Action::EndBinding { statement: owner, symbol: ended },
                            Action::EndElement(id),
                        ] if *owner == statement && *ended == element.symbol() && *id == statement)
                        { return None; }
                        explicit_transfer = Some(NamedRangeLoopTransfer::Continue(jump));
                    }
                    Exit::Return(jump)
                        if explicit_transfer.is_none()
                            && row.transfer == Some(NamedRangeLoopTransfer::Return(jump))
                            && exit.point() == UnitDropPoint::ControlTransfer(jump) =>
                    {
                        if !matches!(exit.actions(), [
                            Action::EndBinding { statement: owner, symbol: ended },
                            Action::EndElement(id),
                            Action::FinishProvider(finish),
                            Action::EndSource(source),
                            Action::Drop(drop),
                        ] if *owner == statement && *ended == element.symbol()
                            && *id == statement && *finish == statement && *source == statement
                            && Some(drop) == early_drop)
                        { return None; }
                        explicit_transfer = Some(NamedRangeLoopTransfer::Return(jump));
                    }
                    _ => return None,
                }
            }
            let moved = (*moves.get(&row.root)?)?;
            (fallthrough && exhaustion && explicit_transfer == row.transfer
                && moved.call() == row.consume
                && moved.argument() == row.consumed_operand
                && moved.place().is_some_and(|place| place.is_root()))
            .then_some((
                symbol,
                NamedRangeLoopReuseControl {
                    loop_statement: statement,
                    body_control: row.body_control,
                    end_statement: end,
                    observer: row.observer,
                    transfer: row.transfer,
                },
            ))
        }).collect()
    }
}
