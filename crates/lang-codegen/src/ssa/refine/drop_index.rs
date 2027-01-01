//! Shared Refine handoff indices: subset scope, preparation, and exact emission point.
mod argument_contracts;
#[cfg(test)]
mod array_iteration_work;
mod borrow_return_origins;
mod companion_members;
#[cfg(test)]
mod construction_work;
mod direct_call_ends;
mod exact_call_loans;
mod factory_callee;
mod forwarded_sources;
#[cfg(test)]
pub(super) mod guarded_capture_work;
mod indexed_lexical;
mod map_direct_key;
mod map_receiver_result;
#[cfg(test)]
mod nullable_when_work;
mod r05_typed;
mod r06_typed;
#[cfg(test)]
pub(super) mod range_use_work;
pub(super) mod temporary_regions;
mod unused_shared_membership;
use lang_frontend::{
    name_resolution::{SourceUnitId, UnitSymbolId, ValidatedCompilationUnitNames},
    ownership_checking::{
        BorrowBindingEndFact, BorrowBindingFact, BorrowCallUseFact, DerivedNamedRangeReturn,
        NamedRangeLoopTransfer, RangeUseFact, RangeUseSite, UnitConditionalReceiverDropFact,
        UnitConstructionOwnershipPlan, UnitDirectCallLoanEndFact, UnitDropFact, UnitDropPoint,
        UnitDropTarget, UnitIterationOwnershipPlan, UnitLoanFact, UnitLoanTarget,
    },
    source::{SourceId, Span},
    type_checking::{
        UnitExpressionId, UnitNonNullUseDescriptor, UnitNullableWhenDescriptor,
        UnitNullableWhenUseWitness, UnitStatementId,
    },
};
use std::{
    cell::{OnceCell, RefCell},
    collections::{BTreeMap, HashMap, HashSet},
};
type UnwindKey = (UnitExpressionId, UnitExpressionId, UnitExpressionId);
type UnwindIndex = BTreeMap<UnwindKey, Vec<(usize, usize)>>;
type TemporaryUnwindIndex = BTreeMap<(UnitExpressionId, UnitExpressionId), Vec<Span>>;

type ScopeRows = Vec<(usize, usize)>;
pub(super) type BindingFact = BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>;
pub(super) type SynchronousBorrowUse =
    BorrowCallUseFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget, UnitDropPoint>;
type BorrowUseKey = (UnitExpressionId, UnitExpressionId);
pub(super) type RangeContinuation = RangeUseFact<UnitExpressionId, UnitLoanTarget>;

#[derive(Default)]
struct BindingInitializers {
    by_expression: HashMap<UnitExpressionId, usize>,
    by_binding: HashMap<(UnitExpressionId, UnitSymbolId), usize>,
}

type InvariantLoops = HashMap<UnitStatementId, (usize, bool)>;

use crate::ssa::{
    borrow_result_support::frontier::Frontier,
    provider::borrow_result::{
        DerivedReturns, nullable_entry_return::Plans as NullableEntryReturns,
    },
};

#[derive(Default)]
pub(in crate::ssa) struct RefineDropIndex {
    nullable_entry_returns: Option<NullableEntryReturns>,
    derived_returns: DerivedReturns,
    borrow_frontiers: RefCell<HashMap<(SourceUnitId, SourceId), Frontier>>,
    ordinary_iterations: OnceCell<HashMap<UnitStatementId, usize>>,
    ordinary: OnceCell<Option<Vec<ScopeRows>>>,
    conditional: OnceCell<Option<Vec<ScopeRows>>>,
    emission: OnceCell<HashMap<UnitDropPoint, Vec<usize>>>,
    unique_named_drops: OnceCell<HashMap<UnitSymbolId, Option<usize>>>,
    direct_unwinds: OnceCell<UnwindIndex>,
    temporary_unwinds: OnceCell<TemporaryUnwindIndex>,
    fresh_non_null_uses: OnceCell<HashMap<UnitExpressionId, usize>>,
    exact_call_loans: OnceCell<exact_call_loans::Rows>,
    non_source_inout_handoffs: OnceCell<HashMap<UnitExpressionId, Option<usize>>>,
    map_direct_keys: RefCell<HashMap<(SourceUnitId, SourceId), map_direct_key::SourceRows>>,
    argument_contracts: OnceCell<argument_contracts::Rows>,
    value_deliveries: OnceCell<argument_contracts::Rows>,
    factory_temporary_drops: OnceCell<factory_callee::Rows>,
    factory_display_receivers: OnceCell<factory_callee::ReceiverRows>,
    borrow_return_origins: OnceCell<borrow_return_origins::Rows>,
    companion_members: OnceCell<companion_members::Rows>,
    forwarded_sources: OnceCell<forwarded_sources::Rows>,
    direct_call_ends: OnceCell<direct_call_ends::Rows>,
    temporary_regions: OnceCell<temporary_regions::Rows>,
    named_regions: OnceCell<temporary_regions::Rows>,
    indexed_lexical: OnceCell<indexed_lexical::Rows>,
    binding_ends: OnceCell<HashMap<UnitDropPoint, Vec<usize>>>,
    binding_markers: OnceCell<HashMap<UnitSymbolId, Span>>,
    binding_initializers: OnceCell<BindingInitializers>,
    synchronous_borrows: OnceCell<HashMap<BorrowUseKey, usize>>,
    map_receiver: map_receiver_result::Index,
    range_uses: OnceCell<RangeUseRows>,
    named_range_returns: OnceCell<HashMap<UnitExpressionId, Option<UnitSymbolId>>>,
    nullable_when_descriptors: OnceCell<HashMap<UnitExpressionId, usize>>,
    nullable_when_uses: OnceCell<HashMap<UnitExpressionId, Vec<usize>>>,
    construction_roots: OnceCell<HashMap<UnitExpressionId, Option<usize>>>,
    r05_typed_effects: OnceCell<HashSet<UnitExpressionId>>,
    r05_constructions: OnceCell<r06_typed::Rows>,
    r06_projections: OnceCell<r06_typed::Rows>,
    r06_containers: OnceCell<r06_typed::Rows>,
    r06_map_requires: OnceCell<r06_typed::Rows>,
    invariant_source_rows: OnceCell<HashMap<SourceUnitId, Vec<usize>>>,
    invariant_loops: RefCell<HashMap<SourceUnitId, InvariantLoops>>,
    conditional_emission: OnceCell<HashMap<UnitDropPoint, usize>>,
}

impl RefineDropIndex {
    pub(in crate::ssa) fn with_preflight_returns(
        plans: Option<NullableEntryReturns>,
        derived_returns: DerivedReturns,
    ) -> Self {
        Self {
            nullable_entry_returns: plans,
            derived_returns,
            ..Self::default()
        }
    }

    pub(in crate::ssa) fn with_borrow_frontier<T>(
        &self,
        source: SourceUnitId,
        physical: SourceId,
        parsed: &lang_frontend::parser::ParsedFile,
        check: impl FnOnce(&Frontier) -> T,
    ) -> T {
        let mut indices = self.borrow_frontiers.borrow_mut();
        let index = indices
            .entry((source, physical))
            .or_insert_with(|| Frontier::build(parsed, physical));
        check(index)
    }

    pub(super) fn nullable_entry_returns(&self) -> Option<&NullableEntryReturns> {
        self.nullable_entry_returns.as_ref()
    }
}

#[derive(Default)]
struct RangeUseRows {
    // Presence retains the original any-row semantics. A duplicated inline
    // witness is different: it must not authorize a borrow at all.
    present: [HashSet<UnitExpressionId>; 3],
    inline: HashMap<UnitExpressionId, Option<usize>>,
}

#[derive(Clone, Copy)]
pub(super) enum RangeRole {
    ImmediateSource,
    IterationSource,
    CallConsumer,
}

impl RangeRole {
    fn matches(self, row: &RangeContinuation, id: UnitExpressionId) -> bool {
        match (self, row.site()) {
            (Self::ImmediateSource, RangeUseSite::Call(_)) => row.expression() == id,
            (Self::IterationSource, RangeUseSite::Iteration) => row.expression() == id,
            (Self::CallConsumer, RangeUseSite::Call(call)) => call == id,
            _ => false,
        }
    }
}

impl super::RefineInputs<'_> {
    pub(super) fn sealed_derived_named_range_return(
        &self,
        jump: UnitExpressionId,
    ) -> Option<DerivedNamedRangeReturn> {
        self.drop_index?.derived_returns.at(jump)
    }

    pub(super) fn sealed_named_range_return(&self, jump: UnitExpressionId) -> Option<UnitSymbolId> {
        let index = self.drop_index?;
        index
            .named_range_returns
            .get_or_init(|| {
                let mut returns = HashMap::new();
                for (binding, (_, transfer)) in self.owned.named_range_loop_reuse_controls() {
                    if let Some(NamedRangeLoopTransfer::Return(point)) = transfer {
                        match returns.entry(point) {
                            std::collections::hash_map::Entry::Vacant(row) => {
                                row.insert(Some(binding));
                            }
                            std::collections::hash_map::Entry::Occupied(mut row) => {
                                row.insert(None);
                            }
                        }
                    }
                }
                returns
            })
            .get(&jump)
            .copied()
            .flatten()
    }

    pub(super) fn ordinary_iteration(
        &self,
        statement: UnitStatementId,
    ) -> Option<&UnitIterationOwnershipPlan> {
        let Some(rows) = self.owned.ordinary_iterations() else {
            return self.owned.iteration(statement);
        };
        #[cfg(test)]
        array_iteration_work::observe(|work| work.0 += 1);
        if let Some(index) = self.drop_index {
            let indexed = index.ordinary_iterations.get_or_init(|| {
                let mut indexed = HashMap::with_capacity(rows.len());
                for (ordinal, plan) in rows.iter().enumerate() {
                    #[cfg(test)]
                    array_iteration_work::observe(|work| work.1 += 1);
                    indexed
                        .entry(plan.descriptor().statement())
                        .or_insert(ordinal);
                }
                indexed
            });
            #[cfg(test)]
            array_iteration_work::observe(|work| work.2 += 1);
            return rows.get(*indexed.get(&statement)?);
        }
        rows.iter().find(|plan| {
            #[cfg(test)]
            array_iteration_work::observe(|work| work.2 += 1);
            plan.descriptor().statement() == statement
        })
    }

    pub(super) fn has_range_use(&self, id: UnitExpressionId, role: RangeRole) -> bool {
        #[cfg(test)]
        range_use_work::visit(|current| current.probes[role as usize] += 1);
        let facts = self.owned.borrow_results().range_uses();
        match self.drop_index {
            Some(index) => index.has_range_use(facts, id, role),
            None => facts.iter().any(|row| {
                #[cfg(test)]
                range_use_work::visit(|current| current.rows += 1);
                role.matches(row, id)
            }),
        }
    }

    /// Look up the unchanged publication ordinal of an exact cleanup action.
    pub(super) fn exact_drop_ordinal(&self, expected: &UnitDropFact) -> Option<usize> {
        let facts = self.owned.drops();
        let matches = |candidate: &UnitDropFact| {
            #[cfg(test)]
            guarded_capture_work::visit(|counts| counts.exact_rows += 1);
            candidate == expected
        };
        match self.drop_index {
            Some(index) => index
                .emission_rows(expected.point(), facts)
                .iter()
                .copied()
                .find(|&row| facts.get(row).is_some_and(matches)),
            None => facts.iter().position(matches),
        }
    }

    pub(super) fn nullable_when_descriptor(
        &self,
        control: UnitExpressionId,
    ) -> Option<&UnitNullableWhenDescriptor> {
        match self.drop_index {
            Some(index) => index.nullable_when_descriptor(self.typed.nullable_whens(), control),
            None => self.typed.nullable_when(control),
        }
    }

    /// `when (x) { null -> …; else -> … }` 的主体是自有绑定、借用形参或循环元素，载荷为 MoveOnly：
    /// 与 `if (x == null) … else …` 等价，非空分支沿用普通判空视图，不需要专用的使用事实。
    pub(super) fn ordinary_when(&self, control: UnitExpressionId) -> bool {
        use lang_frontend::type_checking::{
            Copyability,
            NullableWhenSubjectCategory::{BorrowRoot, InoutRoot, OwnedRoot},
            ParameterMode,
        };
        self.nullable_when_descriptor(control)
            .is_some_and(|descriptor| {
                let Some(root) = descriptor.stable_symbol() else {
                    return false;
                };
                let mode = self
                    .parameters
                    .iter()
                    .zip(&self.modes)
                    .find(|(parameter, _)| **parameter == root)
                    .map(|(_, mode)| *mode);
                let Some(inner) = self.concrete(descriptor.inner_type()) else {
                    return false;
                };
                self.typed.copyability(inner) == Copyability::MoveOnly
                    && match descriptor.source_category() {
                        OwnedRoot => true,
                        BorrowRoot => {
                            mode == Some(ParameterMode::Borrow) || self.lends_shared_storage(root)
                        }
                        // `inout` 主体：分支里的读取各自从独占借用只读重借视图；改写与
                        // `if (x != null)` 相同，先取出载荷再放回（SPEC-1575）。
                        InoutRoot => {
                            mode == Some(ParameterMode::Inout)
                                && (self
                                    .concrete(descriptor.nullable_type())
                                    .is_some_and(|ty| self.is_nullable_string(ty))
                                    || self.borrowed_nullable_class_inner(root).is_some()
                                    || self.borrowed_nullable_inline_inner(root).is_some())
                        }
                        _ => false,
                    }
            })
    }

    /// 仍依赖 `when` 专用事实的非空使用；普通判空路径的 `when` 不在此列。
    pub(super) fn scoped_when_use(
        &self,
        expression: UnitExpressionId,
    ) -> Option<UnitNullableWhenUseWitness> {
        self.typed
            .nullable_when_use(expression)
            .filter(|witness| !self.ordinary_when(witness.control()))
    }

    pub(super) fn nullable_when_uses(
        &self,
        control: UnitExpressionId,
    ) -> impl Iterator<Item = &UnitNullableWhenUseWitness> {
        let facts = self.typed.nullable_when_uses();
        let (slots, fallback) = match self.drop_index {
            Some(index) => (index.nullable_when_use_rows(facts, control), &[][..]),
            None => (&[][..], facts),
        };
        slots
            .iter()
            .filter_map(move |&slot| {
                #[cfg(test)]
                nullable_when_work::visit(|counts| counts.2 += 1);
                facts
                    .get(slot)
                    .filter(|witness| witness.control() == control)
            })
            .chain(
                fallback
                    .iter()
                    .filter(move |witness| witness.control() == control),
            )
    }

    pub(super) fn unique_construction_plan(
        &self,
        expression: UnitExpressionId,
    ) -> Option<&UnitConstructionOwnershipPlan> {
        let plans = self.owned.construction_plans();
        if let Some(index) = self.drop_index {
            return index.unique_construction_plan(plans, expression);
        }
        #[cfg(test)]
        let plans = if plans.is_empty()
            && expression.source_unit() == self.source_unit
            && let Some(prepared) = self.exact_indexed_borrow_caller()
        {
            prepared.caller_constructions()?
        } else {
            plans
        };
        let mut rows = plans.iter().filter(|row| row.construction() == expression);
        match (rows.next(), rows.next()) {
            (Some(row), None) => Some(row),
            _ => None,
        }
    }
}

impl RefineDropIndex {
    fn nullable_when_descriptor<'a>(
        &self,
        facts: &'a [UnitNullableWhenDescriptor],
        control: UnitExpressionId,
    ) -> Option<&'a UnitNullableWhenDescriptor> {
        if facts.is_empty() {
            return None;
        }
        let index = self.nullable_when_descriptors.get_or_init(|| {
            let mut index = HashMap::with_capacity(facts.len());
            for (slot, descriptor) in facts.iter().enumerate() {
                #[cfg(test)]
                nullable_when_work::visit(|counts| counts.3 += 1);
                // The typed product's exact lookup returns its first matching row.
                index.entry(descriptor.expression()).or_insert(slot);
            }
            index
        });
        #[cfg(test)]
        nullable_when_work::visit(|counts| counts.4 += 1);
        let descriptor = facts.get(*index.get(&control)?)?;
        (descriptor.expression() == control).then_some(descriptor)
    }

    fn nullable_when_use_rows(
        &self,
        facts: &[UnitNullableWhenUseWitness],
        control: UnitExpressionId,
    ) -> &[usize] {
        if facts.is_empty() {
            return &[];
        }
        let index = self.nullable_when_uses.get_or_init(|| {
            let mut index = HashMap::<_, Vec<_>>::new();
            for (slot, witness) in facts.iter().enumerate() {
                #[cfg(test)]
                nullable_when_work::visit(|counts| counts.0 += 1);
                index.entry(witness.control()).or_default().push(slot);
            }
            index
        });
        #[cfg(test)]
        nullable_when_work::visit(|counts| counts.1 += 1);
        index.get(&control).map_or(&[], Vec::as_slice)
    }

    fn unique_construction_plan<'a>(
        &self,
        plans: &'a [UnitConstructionOwnershipPlan],
        expression: UnitExpressionId,
    ) -> Option<&'a UnitConstructionOwnershipPlan> {
        if plans.is_empty() {
            return None;
        }
        let index = self.construction_roots.get_or_init(|| {
            let mut index = HashMap::with_capacity(plans.len());
            for (slot, plan) in plans.iter().enumerate() {
                #[cfg(test)]
                construction_work::visit(|counts| counts.0 += 1);
                index
                    .entry(plan.construction())
                    .and_modify(|value| *value = None)
                    .or_insert(Some(slot));
            }
            index
        });
        #[cfg(test)]
        construction_work::visit(|counts| counts.1 += 1);
        let plan = plans.get((*index.get(&expression)?)?)?;
        (plan.construction() == expression).then_some(plan)
    }

    fn range_use_rows(&self, facts: &[RangeContinuation]) -> &RangeUseRows {
        self.range_uses.get_or_init(|| {
            let mut index = RangeUseRows::default();
            for (row, fact) in facts.iter().enumerate() {
                #[cfg(test)]
                range_use_work::visit(|current| current.rows += 1);
                let expression = fact.expression();
                match fact.site() {
                    RangeUseSite::Call(consumer) => {
                        index.present[RangeRole::ImmediateSource as usize].insert(expression);
                        index.present[RangeRole::CallConsumer as usize].insert(consumer);
                    }
                    RangeUseSite::Iteration => {
                        index.present[RangeRole::IterationSource as usize].insert(expression);
                    }
                }
                if fact.upstream_source_loan().is_some() {
                    index
                        .inline
                        .entry(expression)
                        .and_modify(|entry| *entry = None)
                        .or_insert(Some(row));
                }
            }
            index
        })
    }

    fn has_range_use(
        &self,
        facts: &[RangeContinuation],
        expression: UnitExpressionId,
        role: RangeRole,
    ) -> bool {
        !facts.is_empty() && self.range_use_rows(facts).present[role as usize].contains(&expression)
    }

    pub(super) fn inline_range<'a>(
        &self,
        facts: &'a [RangeContinuation],
        expression: UnitExpressionId,
    ) -> Option<&'a RangeContinuation> {
        if facts.is_empty() {
            return None;
        }
        let index = self.range_use_rows(facts);
        facts.get((*index.inline.get(&expression)?)?)
    }

    /// Share the synchronous Borrow proof between subset and emission while
    /// retaining the frontend's existing first-row match and original evidence.
    pub(super) fn synchronous_borrow_use<'a>(
        &self,
        facts: &'a [SynchronousBorrowUse],
        key: BorrowUseKey,
    ) -> Option<&'a SynchronousBorrowUse> {
        if facts.is_empty() {
            return None;
        }
        let index = self.synchronous_borrows.get_or_init(|| {
            let mut index = HashMap::with_capacity(facts.len());
            for (row, fact) in facts.iter().enumerate() {
                index.entry((fact.call(), fact.argument())).or_insert(row);
            }
            index
        });
        facts.get(*index.get(&key)?)
    }

    /// Match the planner's unique named-row rule, retaining global ambiguity.
    /// Built once for the original Unit rows; a second Named drop at any point
    /// makes this owner ineligible for the guarded lexical proof.
    pub(super) fn unique_named_drop<'a>(
        &self,
        symbol: UnitSymbolId,
        facts: &'a [UnitDropFact],
    ) -> Option<&'a UnitDropFact> {
        let index = self.unique_named_drops.get_or_init(|| {
            let mut index = HashMap::new();
            for (ordinal, drop) in facts.iter().enumerate() {
                if let UnitDropTarget::Named(owner) = drop.target() {
                    index
                        .entry(owner)
                        .and_modify(|prior| *prior = None)
                        .or_insert(Some(ordinal));
                }
            }
            index
        });
        facts
            .get((*index.get(&symbol)?)?)
            .filter(|row| row.target() == UnitDropTarget::Named(symbol))
    }

    /// Keep original ordinals in publication order. Consumption remains per builder.
    pub(super) fn emission_rows(&self, point: UnitDropPoint, facts: &[UnitDropFact]) -> &[usize] {
        let index = self.emission.get_or_init(|| {
            let mut index = HashMap::<_, Vec<_>>::new();
            for (ordinal, fact) in facts.iter().enumerate() {
                #[cfg(test)]
                super::receiver_receipt::work_count::visit(|c| c.emission_drop_index_rows += 1);
                index.entry(fact.point()).or_default().push(ordinal);
            }
            index
        });
        index.get(&point).map_or(&[], Vec::as_slice)
    }

    pub(super) fn fresh_non_null_use<'a>(
        &self,
        expression: UnitExpressionId,
        facts: &'a [UnitNonNullUseDescriptor],
    ) -> Option<&'a UnitNonNullUseDescriptor> {
        first_expression_fact(&self.fresh_non_null_uses, expression, facts, |fact| {
            fact.expression()
        })
    }

    /// Use the source-qualified edge and operand identity before comparing the full loan.
    pub(super) fn ends_before_drops(
        index: Option<&Self>,
        facts: [&[UnitDirectCallLoanEndFact]; 3],
        transfer: UnitExpressionId,
        loan: &UnitLoanFact,
    ) -> bool {
        let matches = |fact: &UnitDirectCallLoanEndFact| {
            fact.point() == UnitDropPoint::ControlTransfer(transfer)
                && fact.loan() == loan
                && fact.preceding_drops() == 0
        };
        let Some(index) = index else {
            return facts.into_iter().flatten().any(matches);
        };
        let rows = index.direct_unwinds.get_or_init(|| {
            let mut rows = UnwindIndex::new();
            for (table, facts) in facts.iter().enumerate() {
                for (index, end) in facts.iter().enumerate() {
                    if let UnitDropPoint::ControlTransfer(transfer) = end.point()
                        && end.preceding_drops() == 0
                    {
                        rows.entry((transfer, end.loan().call(), end.loan().argument()))
                            .or_default()
                            .push((table, index));
                    }
                }
            }
            rows
        });
        rows.get(&(transfer, loan.call(), loan.argument()))
            .is_some_and(|indices| {
                indices
                    .iter()
                    .any(|&(table, index)| matches(&facts[table][index]))
            })
    }

    /// Find the exact unconditional drop for a completed temporary on this edge.
    pub(super) fn unconditional_temporary_drop(
        index: Option<&Self>,
        facts: &[UnitDropFact],
        transfer: UnitExpressionId,
        owner: UnitExpressionId,
        origin: Span,
    ) -> bool {
        let key = (transfer, owner);
        let eligible = |fact: &UnitDropFact| {
            let (UnitDropPoint::ControlTransfer(transfer), UnitDropTarget::Temporary(owner)) =
                (fact.point(), fact.target())
            else {
                return None;
            };
            (!fact.is_conditional_temporary()).then_some((transfer, owner))
        };
        let Some(index) = index else {
            return facts
                .iter()
                .any(|fact| eligible(fact) == Some(key) && fact.value_origin() == origin);
        };
        let rows = index.temporary_unwinds.get_or_init(|| {
            let mut rows = TemporaryUnwindIndex::new();
            for fact in facts {
                if let Some(key) = eligible(fact) {
                    rows.entry(key).or_default().push(fact.value_origin());
                }
            }
            rows
        });
        rows.get(&key)
            .is_some_and(|origins| origins.contains(&origin))
    }

    /// Borrow binding retirement can share a point with other ends. Preserve
    /// every row, in the frontend's exact publication order.
    pub(super) fn binding_end_rows(
        &self,
        point: UnitDropPoint,
        facts: &[BorrowBindingEndFact<UnitSymbolId, UnitDropPoint>],
    ) -> &[usize] {
        if facts.is_empty() {
            return &[];
        }
        let index = self.binding_ends.get_or_init(|| {
            let mut index = HashMap::<_, Vec<_>>::new();
            for (ordinal, fact) in facts.iter().enumerate() {
                #[cfg(test)]
                super::receiver_receipt::work_count::visit(|c| c.binding_end_index_rows += 1);
                index.entry(fact.point()).or_default().push(ordinal);
            }
            index
        });
        index.get(&point).map_or(&[], Vec::as_slice)
    }

    /// Keep the first published marker for a source-qualified binding,
    /// matching the unindexed lookup.
    pub(super) fn binding_marker(
        &self,
        binding: UnitSymbolId,
        markers: impl Iterator<Item = (UnitSymbolId, Span)>,
    ) -> Option<Span> {
        let index = self.binding_markers.get_or_init(|| {
            let mut index = HashMap::new();
            for (symbol, span) in markers {
                #[cfg(test)]
                super::receiver_receipt::work_count::visit(|c| c.binding_marker_index_rows += 1);
                index.entry(symbol).or_insert(span);
            }
            index
        });
        index.get(&binding).copied()
    }

    /// Cache only admission, never the current builder's lease/slot state.
    /// Keep a duplicate marker so malformed models still fail at lookup.
    pub(super) fn invariant_binding<'a>(
        &self,
        statement: UnitStatementId,
        facts: &'a [BindingFact],
        admit: impl Fn(&BindingFact) -> Option<UnitStatementId>,
    ) -> Option<(&'a BindingFact, bool)> {
        let rows = self
            .invariant_source_rows
            .get_or_init(|| {
                let mut rows = HashMap::<_, Vec<_>>::new();
                for (ordinal, fact) in facts.iter().enumerate() {
                    #[cfg(test)]
                    super::receiver_receipt::work_count::visit(|c| {
                        c.invariant_loop_index_rows += 1
                    });
                    rows.entry(fact.binding().source_unit())
                        .or_default()
                        .push(ordinal);
                }
                rows
            })
            .get(&statement.source_unit())?;
        let mut per_source = self.invariant_loops.borrow_mut();
        let index = per_source
            .entry(statement.source_unit())
            .or_insert_with(|| {
                let mut index = InvariantLoops::new();
                for &ordinal in rows {
                    #[cfg(test)]
                    super::receiver_receipt::work_count::visit(|c| {
                        c.invariant_loop_candidate_rows += 1
                    });
                    if let Some(id) = admit(&facts[ordinal]) {
                        index
                            .entry(id)
                            .and_modify(|row| row.1 = true)
                            .or_insert((ordinal, false));
                    }
                }
                index
            });
        let (ordinal, duplicate) = *index.get(&statement)?;
        Some((facts.get(ordinal)?, duplicate))
    }

    /// Match both original first-row queries: declaration discovery by
    /// initializer, and fact consumption by exact initializer/binding pair.
    pub(super) fn binding_initializer<'a>(
        &self,
        facts: &'a [BindingFact],
        initializer: UnitExpressionId,
        binding: Option<UnitSymbolId>,
    ) -> Option<&'a BindingFact> {
        let index = self.binding_initializers.get_or_init(|| {
            let mut index = BindingInitializers::default();
            for (row, fact) in facts.iter().enumerate() {
                #[cfg(test)]
                super::receiver_receipt::work_count::visit(|c| {
                    c.binding_initializer_index_rows += 1
                });
                index.by_expression.entry(fact.initializer()).or_insert(row);
                index
                    .by_binding
                    .entry((fact.initializer(), fact.binding()))
                    .or_insert(row);
            }
            index
        });
        let row = match binding {
            Some(binding) => index.by_binding.get(&(initializer, binding))?,
            None => index.by_expression.get(&initializer)?,
        };
        facts.get(*row)
    }

    /// Match the old `.find`: if a point has several rows, the first wins
    /// even when the current receiver does not match that row.
    pub(super) fn first_conditional_emission<'a>(
        &self,
        point: UnitDropPoint,
        facts: &'a [UnitConditionalReceiverDropFact],
    ) -> Option<&'a UnitConditionalReceiverDropFact> {
        if facts.is_empty() {
            return None;
        }
        let index = self.conditional_emission.get_or_init(|| {
            let mut index = HashMap::new();
            for (ordinal, fact) in facts.iter().enumerate() {
                #[cfg(test)]
                super::receiver_receipt::work_count::visit(|c| {
                    c.emission_conditional_index_rows += 1
                });
                index.entry(fact.point()).or_insert(ordinal);
            }
            index
        });
        let fact = facts.get(*index.get(&point)?)?;
        (fact.point() == point).then_some(fact)
    }

    pub(super) fn candidates(
        &self,
        names: &ValidatedCompilationUnitNames,
        unit: SourceUnitId,
        scope: Span,
        facts: &[UnitDropFact],
    ) -> Option<Vec<usize>> {
        let origins = facts.iter().map(|fact| {
            #[cfg(test)]
            super::receiver_receipt::work_count::visit(|c| c.subset_drop_index_rows += 1);
            (point_source(fact.point()).index(), fact.value_origin())
        });
        scoped_candidates(&self.ordinary, names, unit, scope, origins)
    }

    pub(super) fn conditional_candidates(
        &self,
        names: &ValidatedCompilationUnitNames,
        unit: SourceUnitId,
        scope: Span,
        facts: &[UnitConditionalReceiverDropFact],
    ) -> Option<Vec<usize>> {
        if facts.is_empty() {
            return Some(Vec::new());
        }
        let origins = facts.iter().map(|fact| {
            #[cfg(test)]
            super::receiver_receipt::work_count::visit(|c| {
                c.subset_conditional_drop_index_rows += 1
            });
            (point_source(fact.point()).index(), fact.value_origin())
        });
        scoped_candidates(&self.conditional, names, unit, scope, origins)
    }
}

/// The subject and its grouping operands must survive evaluation, then
/// the whole control must carry exactly the expected subject cleanup.
pub(super) fn temporary_when_drop_contract(
    index: Option<&RefineDropIndex>,
    facts: &[UnitDropFact],
    operands: &[UnitExpressionId],
    control: UnitExpressionId,
    subject: UnitExpressionId,
    expected: usize,
) -> bool {
    #[cfg(test)]
    nullable_when_work::visit_drop_proof(|counts| counts.0 += 1);
    let early = |fact: &UnitDropFact| {
        let operand_point = matches!(fact.point(), UnitDropPoint::AfterExpression(point) if operands.contains(&point));
        #[cfg(test)]
        nullable_when_work::visit_drop_proof(|counts| {
            counts.1 += 1;
            counts.2 += usize::from(!operand_point);
        });
        operand_point
            && matches!(fact.target(), UnitDropTarget::Temporary(target) if operands.contains(&target))
    };
    let control_point = UnitDropPoint::AfterExpression(control);
    let cleanup = |fact: &UnitDropFact| {
        let at_control = fact.point() == control_point;
        #[cfg(test)]
        nullable_when_work::visit_drop_proof(|counts| {
            counts.1 += 1;
            counts.2 += usize::from(!at_control);
        });
        at_control && fact.target() == UnitDropTarget::Temporary(subject)
    };
    if let Some(index) = index {
        let at = |point| {
            index
                .emission_rows(point, facts)
                .iter()
                .filter_map(|&row| facts.get(row))
        };
        // A wrapper's point can drop a *different* operand. Do not pair
        // each point only with a temporary of the same expression ID.
        !operands
            .iter()
            .any(|&operand| at(UnitDropPoint::AfterExpression(operand)).any(early))
            && at(control_point).filter(|fact| cleanup(fact)).count() == expected
    } else {
        !facts.iter().any(early) && facts.iter().filter(|fact| cleanup(fact)).count() == expected
    }
}

fn scoped_candidates(
    index: &OnceCell<Option<Vec<ScopeRows>>>,
    names: &ValidatedCompilationUnitNames,
    unit: SourceUnitId,
    scope: Span,
    origins: impl Iterator<Item = (usize, Span)>,
) -> Option<Vec<usize>> {
    let roster = names.names().index().source_units();
    let source = roster.get(unit.index())?;
    if source.id() != unit || source.source_id() != scope.source_id() {
        return None;
    }
    let sorted = index
        .get_or_init(|| {
            let physical = roster
                .iter()
                .map(|source| source.source_id())
                .collect::<Vec<_>>();
            build(&physical, origins)
        })
        .as_ref()?;
    Some(select(sorted.get(unit.index())?, scope))
}

fn point_source(point: UnitDropPoint) -> SourceUnitId {
    match point {
        UnitDropPoint::AfterExpression(id)
        | UnitDropPoint::AfterBinaryOperands(id)
        | UnitDropPoint::CallReturn(id)
        | UnitDropPoint::ControlTransfer(id)
        | UnitDropPoint::LambdaEntry(id)
        | UnitDropPoint::BeforeReplacement(id)
        | UnitDropPoint::AfterReplacement(id) => id.source_unit(),
        UnitDropPoint::WhenComparisonCompleted { control, .. }
        | UnitDropPoint::WhenAlternativeNoMatch { control, .. }
        | UnitDropPoint::WhenAlternativeMatch { control, .. }
        | UnitDropPoint::BranchEntry { control, .. }
        | UnitDropPoint::BranchExit { control, .. } => control.source_unit(),
        UnitDropPoint::AfterStatement(id) | UnitDropPoint::LoopExit(id) => id.source_unit(),
        UnitDropPoint::FunctionEntry(id) => id.source_unit(),
    }
}

fn build(
    sources: &[SourceId],
    origins: impl Iterator<Item = (usize, Span)>,
) -> Option<Vec<ScopeRows>> {
    let mut bins = vec![Vec::new(); sources.len()];
    for (ordinal, (unit, origin)) in origins.enumerate() {
        // Validate the complete physical id (including its SourceMap owner).
        // Unexpected origins require the old whole-product predicate.
        if sources.get(unit) != Some(&origin.source_id()) {
            return None;
        }
        bins[unit].push((origin.start(), ordinal));
    }
    for bin in &mut bins {
        bin.sort_unstable();
    }
    Some(bins)
}

fn select(sorted: &[(usize, usize)], scope: Span) -> Vec<usize> {
    let start = sorted.partition_point(|row| row.0 < scope.start());
    let end = sorted.partition_point(|row| row.0 <= scope.end());
    let mut matching: Vec<_> = sorted[start..end].iter().map(|row| row.1).collect();
    // Preserve exact observation/short-circuit order even when origins are unsorted.
    matching.sort_unstable();
    matching
}

#[test]
fn subset_drop_candidates_keep_ordinals_and_refuse_foreign_physical_origin() {
    use lang_frontend::source::SourceMap;
    let mut sources = SourceMap::new();
    let source = sources.add_source("same.ko", "abcdefghij").unwrap();
    let second = sources.add_source("other.ko", "abcdefghij").unwrap();
    let mut other = SourceMap::new();
    let foreign = other.add_source("same.ko", "abcdefghij").unwrap();
    let at = |i, j| sources.span(source, i, j).unwrap();
    let origins = [at(6, 7), at(1, 2), at(3, 9), at(3, 9), at(8, 8), at(7, 7)];
    let after = sources.span(second, 3, 6).unwrap();
    let before = sources.span(second, 1, 4).unwrap();
    let bins = build(
        &[source, second],
        origins
            .into_iter()
            .map(|span| (0, span))
            .chain([(1, after), (1, before)]),
    )
    .unwrap();
    // Exact end/containment remains the original predicate's job.
    assert_eq!(select(&bins[0], at(3, 7)), [0, 2, 3, 5]);
    assert_eq!(select(&bins[1], after), [6]);
    assert!(
        build(
            &[source, second],
            [(0, at(3, 4)), (1, other.span(foreign, 3, 4).unwrap())].into_iter()
        )
        .is_none()
    );
    assert!(build(&[source, second], [(1, at(3, 4))].into_iter()).is_none());
}

fn first_expression_fact<'a, T>(
    cache: &OnceCell<HashMap<UnitExpressionId, usize>>,
    expression: UnitExpressionId,
    facts: &'a [T],
    key: impl Fn(&T) -> UnitExpressionId,
) -> Option<&'a T> {
    if facts.is_empty() {
        return None;
    }
    let rows = cache.get_or_init(|| {
        let mut rows = HashMap::with_capacity(facts.len());
        for (index, fact) in facts.iter().enumerate() {
            rows.entry(key(fact)).or_insert(index);
        }
        rows
    });
    facts
        .get(*rows.get(&expression)?)
        .filter(|fact| key(fact) == expression)
}
