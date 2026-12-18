//! Preserve one exact caller-side planner transaction without releasing the producer refusal.
pub(super) mod callee_use;
mod caller_argument;
mod local_construction;

use std::sync::Arc;

use crate::{
    diagnostic::{Diagnostic, codes},
    name_resolution::{DeclarationId, UnitSymbolId},
    ownership_checking::{
        BorrowBindingEndFact, BorrowBindingFact, BorrowBindingStorage, LoanKind,
        UnitBorrowBindingTransportFact, UnitConstructionOwnershipPlan, UnitDropFact, UnitDropPoint,
        UnitDropTarget, UnitLoanAction, UnitLoanActionId, UnitLoanActionObservation,
        UnitLoanTarget,
        borrow_result::{INDEXED_RETURN_REFUSAL, IndexedBorrowReturnTrace, UnitBorrowResults},
    },
    type_checking::{
        BuiltinType, CompilationUnitTypes, UnitAggregateProjectionDescriptor, UnitCallTarget,
        UnitElementPlaceDescriptor, UnitExpressionId, UnitFinalTypeReceipt, UnitItemId,
    },
};

use super::{CompilationUnitOwnership, ValidatedCompilationUnitOwnership};

/// A bounded planning input, not a validated Unit or a lowering permission.
/// The caller-side planner transported and ended the original Shared token.
/// The producer still refuses lowering; the caller and callee must also match
/// exact planned instance identities before a future codegen route can use it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexedBorrowPreparation {
    // This receipt is rare. Keep the by-value Unit analysis product small on
    // ordinary code paths that do not publish an indexed borrow.
    data: Box<IndexedBorrowPreparationData>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct IndexedBorrowPreparationData {
    typed_owner: Arc<()>,
    caller: UnitItemId,
    caller_declaration: DeclarationId,
    producer: IndexedBorrowReturnTrace,
    binding: BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>,
    end: BorrowBindingEndFact<UnitSymbolId, UnitDropPoint>,
    transport: UnitBorrowBindingTransportFact,
    source_owner_drop: Option<UnitDropFact>,
    caller_constructions: Option<Vec<UnitConstructionOwnershipPlan>>,
    direct_predecessors: Vec<UnitExpressionId>,
    ordinary_retirement: bool,
    ordinary_formal_mode: Option<crate::type_checking::ParameterMode>,
    // Diagnostic recovery never carries this indivisible normal-planner proof.
    ordinary_local_cleanup: Option<OrdinaryIndexedLocalCleanup>,
}

/// Complete local proof prepared before the Unit's diagnostic publication.
/// This type is not constructible from a rejected Unit or a replay receipt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CheckedIndexedLocalPair {
    prepared: IndexedBorrowPreparation,
}

impl CheckedIndexedLocalPair {
    pub(super) fn proves(&self, producer: IndexedBorrowReturnTrace) -> bool {
        self.prepared.data.producer == producer
    }

    /// The current probe only exposes this as a diagnostic observation.
    pub(super) fn into_diagnostic_observation(self) -> IndexedBorrowPreparation {
        self.prepared
    }
}

/// Catalog-bound action IDs from one actual local-owner retirement chain.
/// This does not certify other edges or grant codegen authority.
#[derive(Clone, Debug, PartialEq, Eq)]
struct OrdinaryIndexedLocalCleanup {
    retirement: UnitLoanActionId,
    owner_drop: Option<UnitLoanActionId>,
}

impl IndexedBorrowPreparation {
    /// A producer receipt must be lowered with the type analysis that made it.
    pub fn matches_analysis(&self, typed: &CompilationUnitTypes) -> bool {
        Arc::ptr_eq(&self.data.typed_owner, typed.analysis_owner())
    }

    /// Physical Unit item containing the checked direct call.
    pub fn caller(&self) -> UnitItemId {
        self.data.caller
    }

    /// Authored ordinary caller to resolve in the same frozen instance plan.
    /// This declaration is not an entry selection or a SourceToken.
    pub fn caller_declaration(&self) -> DeclarationId {
        self.data.caller_declaration
    }

    /// Physical Unit item containing the authenticated return edge.
    pub fn producer(&self) -> UnitItemId {
        self.data.producer.item
    }

    /// Declaration of the function that produced the borrowed field.
    pub fn callee(&self) -> DeclarationId {
        self.data.producer.declaration
    }

    /// Signed source formal that anchors the producer projection.
    pub fn root(&self) -> UnitSymbolId {
        self.data.producer.source
    }

    /// Ordered element addressing followed by any middle field, then the leaf.
    pub fn ordered_projection(
        &self,
    ) -> (
        UnitElementPlaceDescriptor,
        Option<UnitAggregateProjectionDescriptor>,
        UnitAggregateProjectionDescriptor,
    ) {
        (
            self.data.producer.address,
            self.data.producer.middle,
            self.data.producer.leaf,
        )
    }

    /// Exact normally dispatched call observed by ownership before ordinary
    /// publication withheld the rejected Unit's broader provenance.
    pub fn checked_call(&self) -> UnitExpressionId {
        self.data.transport.source_loan().call()
    }

    /// Exact zero-argument, direct calls into the prepared caller observed
    /// before the rejected Unit withheld ordinary call provenance. This is
    /// worklist reachability only, not an ownership or cleanup receipt.
    pub fn checked_direct_predecessor(&self, call: UnitExpressionId) -> bool {
        self.data.direct_predecessors.binary_search(&call).is_ok()
    }

    /// Exact checked initializer metadata kept private to this paired route.
    pub fn caller_binding(
        &self,
    ) -> &BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget> {
        &self.data.binding
    }

    /// Actual retirement of that binding; not authority for other cleanup edges.
    pub fn caller_binding_end(&self) -> BorrowBindingEndFact<UnitSymbolId, UnitDropPoint> {
        self.data.end
    }

    /// Whether the normal planner certified one full local cleanup chain:
    /// acquisition, handoff and retirement, then drop of the same List.
    pub fn has_observed_ordinary_retirement(&self) -> bool {
        self.data.ordinary_local_cleanup.is_some()
    }

    /// Unique actual caller-owned drop, if any. A borrowed formal has no
    /// owner drop; this never grants authority to publish other caller facts.
    pub fn source_owner_drop(&self) -> Option<&UnitDropFact> {
        self.data.source_owner_drop.as_ref()
    }

    /// Ordered construction rows for a checked local owner. A checked
    /// empty List yields Some(empty); a formal or unproved local yields None.
    pub fn caller_constructions(&self) -> Option<&[UnitConstructionOwnershipPlan]> {
        self.data.caller_constructions.as_deref()
    }

    pub(super) fn retain_local_constructions(
        &mut self,
        names: &crate::name_resolution::CompilationUnitNames,
        parsed: &crate::parser::ParsedFile,
        typed: &CompilationUnitTypes,
        rows: &[UnitConstructionOwnershipPlan],
    ) {
        self.verify_local_constructions(names, parsed, typed, rows);
    }

    /// Empty construction lists can be valid (an empty List); keep absence
    /// of checked construction evidence distinct from a checked empty list.
    pub(super) fn verify_local_constructions(
        &mut self,
        names: &crate::name_resolution::CompilationUnitNames,
        parsed: &crate::parser::ParsedFile,
        typed: &CompilationUnitTypes,
        rows: &[UnitConstructionOwnershipPlan],
    ) -> bool {
        self.data.caller_constructions = (self.matches_analysis(typed)
            && (self.data.ordinary_local_cleanup.is_none()
                || matches!(
                    self.data.binding.origin(),
                    UnitLoanTarget::Place(place) if place.is_root()
                        && caller_argument::matches(
                            &self.data.producer, self.data.caller, names, parsed, typed,
                            caller_argument::LocalBorrowOperand {
                                call: self.checked_call(),
                                argument: self.data.transport.source_loan().argument(),
                                owner: place.root(),
                            },
                        )
                )))
        .then(|| local_construction::collect(self, names, parsed, typed, rows))
        .flatten();
        self.data.caller_constructions.is_some()
    }

    /// A local-root route may only use the normal planner's retirement and
    /// authored construction rows. An isolated replay is audit evidence, not
    /// admission. Formals require a separate entry-loan contract.
    pub(super) fn has_ordinary_local_contract(&self) -> bool {
        let UnitLoanTarget::Place(place) = self.data.binding.origin() else {
            return false;
        };
        let Some(cleanup) = &self.data.ordinary_local_cleanup else {
            return false;
        };
        if !self.data.ordinary_retirement
            || !place.is_root()
            || place.root().source_unit() != self.data.caller.source_unit()
        {
            return false;
        }
        match self.data.ordinary_formal_mode {
            None => {
                cleanup.owner_drop.is_some()
                    && self.data.caller_constructions.is_some()
                    && self
                        .source_owner_drop()
                        .is_some_and(|drop| drop.target() == UnitDropTarget::Named(place.root()))
            }
            Some(crate::type_checking::ParameterMode::Value) => {
                cleanup.owner_drop.is_some()
                    && self.data.caller_constructions.is_none()
                    && self
                        .source_owner_drop()
                        .is_some_and(|drop| drop.target() == UnitDropTarget::Named(place.root()))
            }
            Some(crate::type_checking::ParameterMode::Borrow) => {
                cleanup.owner_drop.is_none()
                    && self.data.caller_constructions.is_none()
                    && self.source_owner_drop().is_none()
            }
            Some(crate::type_checking::ParameterMode::Inout) => false,
        }
    }

    /// Actual planner transport of the original source token.
    pub fn transport(&self) -> &UnitBorrowBindingTransportFact {
        &self.data.transport
    }
}

impl ValidatedCompilationUnitOwnership {
    pub(in crate::ownership_checking) fn has_checked_indexed_local_pair(&self) -> bool {
        self.ownership().checked_indexed_local.is_some()
    }

    /// Read the indexed local pair from a successfully validated Unit of the
    /// exact final body analysis. Diagnostic and replay products have no pair.
    pub fn checked_indexed_local_pair<'a>(
        &'a self,
        typed: &CompilationUnitTypes,
        final_types: &UnitFinalTypeReceipt,
    ) -> Option<&'a IndexedBorrowPreparation> {
        let owned = self.ownership();
        let pair = owned.checked_indexed_local.as_ref()?;
        (owned.matches_raw_types(typed)
            && final_types.is_same_analysis(typed)
            && pair.prepared.matches_analysis(typed))
        .then_some(&pair.prepared)
    }
}

impl CompilationUnitOwnership {
    /// Return the one ordinary local-root contract tied to the final type
    /// receipt. The diagnostic remains present and lowering still has to
    /// authenticate both callable instances and the selected entry.
    #[doc(hidden)]
    pub fn ordinary_local_indexed_borrow_preparation(
        &self,
        typed: &CompilationUnitTypes,
        final_types: &UnitFinalTypeReceipt,
    ) -> Option<&IndexedBorrowPreparation> {
        self.indexed_borrow_preparation(typed, final_types)
            .filter(|plan| self.deferred().is_empty() && plan.has_ordinary_local_contract())
    }

    /// Read the exact preparation from the same completed body analysis.
    /// Does not suppress the ownership diagnostic or select any entry.
    pub fn indexed_borrow_preparation(
        &self,
        typed: &CompilationUnitTypes,
        final_types: &UnitFinalTypeReceipt,
    ) -> Option<&IndexedBorrowPreparation> {
        let preparation = self.indexed_borrow_preparation.as_ref()?;
        (self.matches_raw_types(typed)
            && final_types.is_same_analysis(typed)
            && preparation.matches_analysis(typed)
            && matches_only_producer_refusal(self.diagnostics(), preparation.data.producer))
        .then_some(preparation)
    }
}

pub(super) fn matches_only_producer_refusal(
    diagnostics: &[Diagnostic],
    producer: IndexedBorrowReturnTrace,
) -> bool {
    let [diagnostic] = diagnostics else {
        return false;
    };
    diagnostic.primary_span() == producer.return_span
        && diagnostic.message() == INDEXED_RETURN_REFUSAL
        && codes::catalog()
            .and_then(|catalog| catalog.resolve(codes::UNSUPPORTED_BORROW_FLOW))
            .is_ok_and(|code| code == diagnostic.code())
}

/// Only a transport from the normal source planner can be paired with its
/// authoritative published end; replay never grants ordinary admission.
pub(super) enum Retirement<'a> {
    Ordinary(&'a UnitBorrowBindingTransportFact),
    Isolated(&'a UnitBorrowBindingTransportFact, Option<UnitDropFact>),
}

pub(super) fn prepare<'a>(
    typed: &CompilationUnitTypes,
    diagnostics: &[Diagnostic],
    facts: &UnitBorrowResults,
    ordinary_drops: &[UnitDropFact],
    was_dispatched: impl Fn(UnitExpressionId) -> bool,
    transports: impl IntoIterator<Item = Retirement<'a>>,
) -> Option<IndexedBorrowPreparation> {
    let [producer] = facts.indexed_return_traces.as_slice() else {
        return None;
    };
    if !matches_only_producer_refusal(diagnostics, *producer) {
        return None;
    }
    correlate_planned_return(
        typed,
        *producer,
        facts,
        ordinary_drops,
        was_dispatched,
        transports,
    )
}

/// Same-analysis source and construction facts for one ordinary local caller.
pub(super) struct IndexedLocalSource<'a, F> {
    pub(super) names: &'a crate::name_resolution::CompilationUnitNames,
    pub(super) parsed_caller: F,
    pub(super) constructions: &'a [UnitConstructionOwnershipPlan],
    pub(super) formed_owned_locals: &'a [UnitSymbolId],
}

/// Stage a local-source plan before the refusal is materialized. This does
/// not publish a successful ownership analysis, or authorize code generation.
/// In contrast to the observation path, do not accept isolated retirements.
pub(super) fn prepare_ordinary_local<'a, 's>(
    typed: &CompilationUnitTypes,
    expected_producer: IndexedBorrowReturnTrace,
    facts: &UnitBorrowResults,
    ordinary: (&[UnitDropFact], &[UnitLoanActionObservation]),
    was_dispatched: impl Fn(UnitExpressionId) -> bool,
    ordinary_transports: impl IntoIterator<Item = &'a UnitBorrowBindingTransportFact>,
    source: IndexedLocalSource<
        's,
        impl FnOnce(UnitItemId) -> Option<&'s crate::parser::ParsedFile>,
    >,
) -> Option<CheckedIndexedLocalPair> {
    // Match the full producer path to this typed body, including the
    // qualified index expression and exact returned leaf. Correlated caller
    // rows alone must not authenticate a coarse or stale producer observation.
    let leaf = expected_producer.leaf.expression();
    if !expected_producer.matches_declared_contract(typed) {
        return None;
    }
    let string = typed.types().builtin(BuiltinType::String)?;
    if typed.bounded_indexed_field_path(leaf, string)
        != Some((
            expected_producer.address,
            expected_producer.middle,
            expected_producer.leaf,
        ))
    {
        return None;
    }
    let (ordinary_drops, observations) = ordinary;
    let mut prepared = correlate_planned_return(
        typed,
        expected_producer,
        facts,
        ordinary_drops,
        was_dispatched,
        ordinary_transports.into_iter().map(Retirement::Ordinary),
    )?;
    // This producer proof covers one concrete call, not the declaration
    // irrespective of its callers. Inspect the completed Unit inventory,
    // including calls outside the selected entry, before pairing cleanup.
    if !has_sole_indexed_direct_caller(
        typed,
        expected_producer.declaration,
        prepared.checked_call(),
    ) {
        return None;
    }
    let UnitLoanTarget::Place(place) = prepared.data.binding.origin() else {
        return None;
    };
    if !prepared.data.ordinary_retirement
        || !place.is_root()
        || place.root().source_unit() != prepared.data.caller.source_unit()
    {
        return None;
    }
    let root = place.root();
    let formal_mode = if source.formed_owned_locals.contains(&root) {
        None
    } else if source
        .names
        .source_units()
        .get(root.source_unit().index())
        .and_then(|unit| unit.resolution().symbols().get(root.symbol().index()))
        .map(|symbol| symbol.kind())
        == Some(crate::name_resolution::SymbolKind::ValueParameter)
    {
        let signature = typed
            .signatures()
            .declaration(prepared.caller_declaration())?
            .callable()?;
        let mut formals = signature
            .parameters()
            .iter()
            .filter(|p| p.symbol() == Some(root));
        let formal = formals.next()?;
        if formals.next().is_some()
            || typed.expression_type(prepared.data.transport.source_loan().argument())
                != Some(formal.ty())
        {
            return None;
        }
        match formal.mode() {
            crate::type_checking::ParameterMode::Value
                if typed.copyability(formal.ty())
                    == crate::type_checking::Copyability::MoveOnly =>
            {
                Some(crate::type_checking::ParameterMode::Value)
            }
            crate::type_checking::ParameterMode::Borrow => {
                Some(crate::type_checking::ParameterMode::Borrow)
            }
            _ => return None,
        }
    } else {
        return None;
    };
    prepared.data.ordinary_formal_mode = formal_mode;
    let (observation, retirement) =
        ordinary_retirement_action(observations, &prepared.data.transport, prepared.data.end)?;
    let owner_drop = match formal_mode {
        None | Some(crate::type_checking::ParameterMode::Value) => {
            let expected_drop = *prepared.source_owner_drop()?;
            if expected_drop.target() != UnitDropTarget::Named(root)
                || expected_drop.point() != prepared.data.end.point()
            {
                return None;
            }
            let owner_drop = observation.indexed_local_drop_after(&retirement)?;
            if retirement.index >= owner_drop.index
                || !matches!(
                    observation.action(&owner_drop),
                    Some(UnitLoanAction::Cleanup {
                        point,
                        action: crate::ownership_checking::UnitIterationCleanupAction::Drop(drop),
                    }) if *point == expected_drop.point() && *drop == expected_drop
                )
            {
                return None;
            }
            Some(owner_drop)
        }
        Some(crate::type_checking::ParameterMode::Borrow) => {
            if prepared.source_owner_drop().is_some()
                || observation.indexed_local_drop_after(&retirement).is_some()
            {
                return None;
            }
            None
        }
        Some(crate::type_checking::ParameterMode::Inout) => return None,
    };
    prepared.data.ordinary_local_cleanup = Some(OrdinaryIndexedLocalCleanup {
        retirement,
        owner_drop,
    });
    let parsed = (source.parsed_caller)(prepared.caller())?;
    if !callee_use::has_only_authored_call_use(
        source.names,
        parsed,
        prepared.callee(),
        prepared.checked_call(),
    ) || !caller_argument::matches(
        &prepared.data.producer,
        prepared.data.caller,
        source.names,
        parsed,
        typed,
        caller_argument::LocalBorrowOperand {
            call: prepared.checked_call(),
            argument: prepared.data.transport.source_loan().argument(),
            owner: root,
        },
    ) {
        return None;
    }
    if formal_mode.is_none()
        && !prepared.verify_local_constructions(source.names, parsed, typed, source.constructions)
    {
        return None;
    }
    if !prepared.has_ordinary_local_contract() {
        return None;
    }
    Some(CheckedIndexedLocalPair { prepared })
}

pub(super) fn has_sole_indexed_direct_caller(
    typed: &CompilationUnitTypes,
    callee: DeclarationId,
    actual: UnitExpressionId,
) -> bool {
    let mut incoming = typed
        .calls()
        .iter()
        .filter(|call| call.target() == UnitCallTarget::Declaration(callee));
    incoming.next().map(|call| call.expression()) == Some(actual) && incoming.next().is_none()
}

/// Reuse the action stream’s already validated links, never position of two
/// similar cleanup rows. The final owner Drop requires a separate causal link.
fn ordinary_retirement_action<'a>(
    observations: &'a [UnitLoanActionObservation],
    transport: &UnitBorrowBindingTransportFact,
    end: BorrowBindingEndFact<UnitSymbolId, UnitDropPoint>,
) -> Option<(&'a UnitLoanActionObservation, UnitLoanActionId)> {
    let original = transport.source_loan();
    let mut source = observations
        .iter()
        .filter(|row| row.source() == original.call().source_unit());
    let observation = source.next()?;
    if source.next().is_some() {
        return None;
    }
    let mut ends = observation
        .actions()
        .iter()
        .enumerate()
        .filter_map(|(index, row)| {
            let UnitLoanAction::BorrowBindingSourceRetired(retired) = row else {
                return None;
            };
            (retired.transaction() == transport).then_some((index, retired))
        });
    let (index, retired) = ends.next()?;
    if ends.next().is_some() {
        return None;
    }
    let begin = retired.source_begin()?;
    let handoff = retired.handoff()?;
    let binding_end = retired.binding_end()?;
    (begin.index < handoff.index
        && handoff.index < binding_end.index
        && binding_end.index < index
        && matches!(observation.action(&begin), Some(UnitLoanAction::Begin(loan)) if loan == original)
        && matches!(observation.action(&handoff), Some(UnitLoanAction::BorrowHandoffCommitted(commit))
            if commit.binding() == transport.binding() && commit.source_loan() == original)
        && observation.action(&binding_end) == Some(&UnitLoanAction::BorrowBindingEnd(end)))
        .then(|| observation.action_id(index).map(|id| (observation, id)))
        .flatten()
}

/// Correlate planner facts, not diagnostics. This is a private preparation
/// only: callers must separately establish whole-Unit publication policy.
fn correlate_planned_return<'a>(
    typed: &CompilationUnitTypes,
    expected_producer: IndexedBorrowReturnTrace,
    facts: &UnitBorrowResults,
    ordinary_drops: &[UnitDropFact],
    was_dispatched: impl Fn(UnitExpressionId) -> bool,
    transports: impl IntoIterator<Item = Retirement<'a>>,
) -> Option<IndexedBorrowPreparation> {
    let [continuity] = facts.indexed_continuities.as_slice() else {
        return None;
    };
    let [producer] = facts.indexed_return_traces.as_slice() else {
        return None;
    };
    if !typed.has_valid_type_facts()
        || *producer != expected_producer
        || continuity.producer != *producer
        || !was_dispatched(continuity.call)
    {
        return None;
    }
    let mut callers = facts
        .indexed_binding_traces
        .iter()
        .filter(|trace| trace.source.call() == continuity.call);
    let caller = callers.next()?;
    let caller_signature = typed.signatures().declaration(caller.caller_declaration)?;
    if callers.next().is_some()
        || caller.caller != continuity.caller
        || caller.caller_declaration == producer.declaration
        || caller_signature.symbol().source_unit() != continuity.caller.source_unit()
        || caller_signature.callable()?.target()
            != crate::type_checking::UnitCallableTarget::Declaration(caller.caller_declaration)
        || caller.binding != continuity.end.binding()
        || caller.callee != producer.declaration
        || typed.call(continuity.call)?.target()
            != UnitCallTarget::Declaration(producer.declaration)
    {
        return None;
    }
    let mut bindings = facts.bindings.iter().filter(|fact| {
        fact.binding() == caller.binding || fact.initializer() == caller.initializer
    });
    let binding = bindings.next()?;
    if bindings.next().is_some()
        || binding.binding() != caller.binding
        || binding.initializer() != caller.initializer
        || binding.storage() != BorrowBindingStorage::BorrowedStorage
        || binding.parent().is_some()
        || binding.upstream_range_source().is_some()
        || binding.source_loan() != Some(caller.source)
        || binding.origin() != &caller.origin
    {
        return None;
    }
    let mut retired = transports
        .into_iter()
        .map(|retirement| match retirement {
            Retirement::Ordinary(row) => (row, None, true),
            Retirement::Isolated(row, drop) => (row, drop, false),
        })
        .filter(|(row, _, _)| {
            row.binding() == caller.binding || row.source_loan().call() == continuity.call
        });
    let (transport, source_owner_drop, ordinary_transport) = retired.next()?;
    // append_checked_source never merges checker-predicted ends. facts.ends
    // only contains ends from the normal planner; replay ends are separately
    // considered for correlation, not part of this source.
    let mut ordinary_ends = facts
        .ends
        .iter()
        .filter(|row| row.binding() == caller.binding);
    let ordinary_retirement = ordinary_transport
        && ordinary_ends.next() == Some(&continuity.end)
        && ordinary_ends.next().is_none();
    let source = transport.source_loan();
    if retired.next().is_some()
        || transport.binding() != caller.binding
        || transport.point() != continuity.end.point()
        || source.call() != continuity.call
        || source.argument() != caller.source.argument()
        || source.kind() != LoanKind::Shared
        || source.target() != &caller.origin
        || source.begin_span() != caller.begin
    {
        return None;
    }
    let UnitLoanTarget::Place(place) = &caller.origin else {
        return None;
    };
    let source_target = UnitDropTarget::Named(place.root());
    // A caller visited before the producer can retire through the ordinary
    // planner. Keep its actual owner drop before the failed Unit discards
    // ordinary rows. The late-caller transaction supplies the same evidence
    // independently; never choose between competing cleanup rows.
    let mut owner_drops = ordinary_drops
        .iter()
        .copied()
        .filter(|drop| drop.target() == source_target)
        .chain(source_owner_drop);
    let source_owner_drop = owner_drops.next();
    if owner_drops.next().is_some()
        || source_owner_drop
            .is_some_and(|drop| drop.target() != source_target || drop.is_conditional_temporary())
    {
        return None;
    }
    let mut direct_predecessors = typed
        .calls()
        .iter()
        .filter(|call| {
            call.target() == UnitCallTarget::Declaration(caller.caller_declaration)
                && call.receiver().is_none()
                && call.arguments().is_empty()
                && call.instance().type_arguments().is_empty()
                && was_dispatched(call.expression())
        })
        .map(|call| call.expression())
        .collect::<Vec<_>>();
    direct_predecessors.sort_unstable();
    direct_predecessors.dedup();
    Some(IndexedBorrowPreparation {
        data: Box::new(IndexedBorrowPreparationData {
            typed_owner: Arc::clone(typed.analysis_owner()),
            caller: continuity.caller,
            caller_declaration: caller.caller_declaration,
            producer: *producer,
            binding: binding.clone(),
            end: continuity.end,
            transport: transport.clone(),
            source_owner_drop,
            caller_constructions: None,
            direct_predecessors,
            ordinary_retirement,
            ordinary_formal_mode: None,
            ordinary_local_cleanup: None,
        }),
    })
}
