//! Root planner entry points and isolated indexed caller observations.
use super::*;

pub(in crate::ownership_checking::compilation_unit::dataflow) type IndexedCallerTrace =
    crate::ownership_checking::borrow_result::IndexedBorrowBindingTrace<
        UnitExpressionId,
        UnitSymbolId,
        crate::ownership_checking::UnitLoanTarget,
    >;
pub(in crate::ownership_checking::compilation_unit::dataflow) struct IndexedCallerRetirement {
    pub(in crate::ownership_checking::compilation_unit::dataflow) transport:
        crate::ownership_checking::UnitBorrowBindingTransportFact,
    pub(in crate::ownership_checking::compilation_unit::dataflow) end:
        crate::ownership_checking::borrow_result::BorrowBindingEndFact<
            UnitSymbolId,
            crate::ownership_checking::UnitDropPoint,
        >,
    pub(in crate::ownership_checking::compilation_unit::dataflow) source_owner_drop:
        Option<UnitDropFact>,
}

/// Run the original planner once on the exact checked caller root. Only the
/// binding transport/end and its unique source-owner drop may leave this
/// isolated traversal; no other ordinary facts are published.
pub(in crate::ownership_checking::compilation_unit::dataflow) fn capture_indexed_caller(
    checker: &Checker<'_>,
    trace: &IndexedCallerTrace,
) -> Option<IndexedCallerRetirement> {
    let item = trace.caller.item();
    if checker.constant_control
        || !checker.typed.has_valid_type_facts()
        || !checker.checker_deferred.is_empty()
        || checker.nested_shared.is_some()
        || checker.nullable_recurrence.borrow().is_some()
        || !checker.same_backing_ranges.is_empty()
        || !checker.iterations.is_empty()
        || !checker.map_iterations.is_empty()
        || !checker.visited_lambdas.is_empty()
        || trace.caller.source_unit() != checker.source_unit
        || !checker.parsed.roots().contains(&item)
        || !matches!(
            checker.parsed.ast().items().get(item).ok()?.payload(),
            Item::Function { .. }
        )
    {
        return None;
    }
    let live = liveness::build_indexed_caller(checker, item).ok()?;
    if !live.deferred.is_empty() {
        return None;
    }
    let mut planner = DropPlanner::new(checker, live);
    planner.owner_observation_enabled = false;
    planner.iteration_actions.enabled = true;
    planner.indexed_formal = indexed_formal::Site::checked(checker, trace);
    planner.item(item).ok()?;
    if planner.common_backing.failure().is_some() {
        return None;
    }

    // Exact single transport plus exact matching planner end. Independently
    // corroborate the source and position against the checked caller below.
    let mut candidates = planner.borrow_binding_transports.iter().filter(|row| {
        row.binding() == trace.binding || row.source_loan().call() == trace.source.call()
    });
    let transport = candidates.next()?;
    let source = transport.source_loan();
    if candidates.next().is_some()
        || transport.binding() != trace.binding
        || source.call() != trace.source.call()
        || source.argument() != trace.source.argument()
        || source.kind() != crate::ownership_checking::LoanKind::Shared
        || source.target() != &trace.origin
        || source.begin_span() != trace.begin
    {
        return None;
    }
    let ends = planner.iteration_actions.borrow_binding_ends();
    let mut ends = ends
        .into_iter()
        .filter(|end| end.binding() == trace.binding);
    let end = ends.next()?;
    let mut checked = checker
        .borrow_results
        .ends
        .iter()
        .filter(|end| end.binding() == trace.binding);
    if ends.next().is_some()
        || end.point() != transport.point()
        || checked.next() != Some(&end)
        || checked.next().is_some()
    {
        return None;
    }
    let crate::ownership_checking::UnitLoanTarget::Place(place) = &trace.origin else {
        return None;
    };
    let mut owner_drops = planner
        .facts
        .iter()
        .copied()
        .filter(|fact| fact.target() == PlannerDropTarget::Named(place.root()));
    let source_owner_drop = owner_drops.next();
    if owner_drops.next().is_some()
        || source_owner_drop.is_some_and(|fact| fact.conditional_temporary)
        || planner
            .indexed_formal
            .is_some_and(|site| site.requires_owner_drop() != source_owner_drop.is_some())
    {
        return None;
    }
    Some(IndexedCallerRetirement {
        transport: transport.clone(),
        end,
        source_owner_drop: source_owner_drop.map(|fact| fact.into_unit(checker.source_unit)),
    })
}

pub(in crate::ownership_checking::compilation_unit::dataflow) fn plan(
    checker: &Checker<'_>,
) -> Result<Analysis, OwnershipCheckingError> {
    plan_with_owner_observation(checker, true)
}

pub(in crate::ownership_checking::compilation_unit::dataflow) fn plan_with_owner_observation(
    checker: &Checker<'_>,
    enabled: bool,
) -> Result<Analysis, OwnershipCheckingError> {
    #[cfg(feature = "loan-observation-test-support")]
    let loan_enabled = super::super::super::loan_observation_test_support::enabled();

    #[cfg(not(feature = "loan-observation-test-support"))]
    let loan_enabled = true;
    plan_with_observations(checker, enabled, loan_enabled)
}

pub(in crate::ownership_checking::compilation_unit::dataflow) fn plan_direct(
    checker: &Checker<'_>,
    watch: direct_replacement::Watch,
) -> Result<Analysis, OwnershipCheckingError> {
    plan_with_named_observation(checker, true, true, Some(watch))
}
