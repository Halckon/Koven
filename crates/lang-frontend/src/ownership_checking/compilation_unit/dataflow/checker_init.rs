//! Constructor of the source-qualified ownership checker.
use super::*;

impl<'a> Checker<'a> {
    /// Only Phase 2 selected uses are values; their namespace is never evaluated.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        sources: &'a SourceMap,
        parsed: &'a ParsedFile,
        source_unit: SourceUnitId,
        names: &'a CompilationUnitNames,
        typed: &'a CompilationUnitTypes,
        bindings: &'a BTreeMap<UnitSymbolId, UnitOwnershipBindingDescriptor>,
        field_kinds: &'a BTreeMap<UnitSymbolId, VariableKind>,
        contracts: &[UnitCallArgumentOwnershipContract],
        receiver_contracts: &[UnitCallReceiverOwnershipContract],
        capture_index: &'a closure::CaptureIndex<'a>,
        closures: &'a [UnitClosureDescriptor],
        transferabilities: &'a [Transferability],
        construction_descriptors: &'a BTreeMap<UnitExpressionId, UnitConstructionDescriptor>,
        codes: Codes,
        diagnostics: &'a mut Vec<Diagnostic>,
        loans: &'a mut Vec<UnitLoanFact>,
        value_deliveries: &'a mut Vec<UnitValueDeliveryFact>,
        receiver_facts: &'a mut Vec<UnitReceiverOwnershipFact>,
        conditional_receiver_deliveries: &'a mut Vec<UnitConditionalReceiverDeliveryFact>,
        rc_effects: &'a mut Vec<UnitRcOwnershipEffect>,
        construction_plans: &'a mut Vec<UnitConstructionOwnershipPlan>,
        non_null_assertions: &'a mut Vec<UnitNonNullAssertionOwnershipPlan>,
        callable_sources: &'a mut callable_provenance::Collection,
    ) -> Result<Self, OwnershipCheckingError> {
        sources.source_text(parsed.source_id())?;
        let resolution = names
            .source_units()
            .get(source_unit.index())
            .filter(|source| source.source_unit() == source_unit)
            .ok_or(OwnershipCheckingError::InvalidUnitSource {
                source_unit: source_unit.index(),
            })?
            .resolution();
        let mut symbols_by_span = BTreeMap::new();
        for symbol in resolution.symbols().iter() {
            symbols_by_span.insert(
                span_key(symbol.span()),
                UnitSymbolId::new(source_unit, symbol.id()),
            );
        }
        let mut references_by_span = BTreeMap::new();
        for reference in source_rows(names.references(), source_unit.index(), |reference| {
            reference.source_unit().index()
        }) {
            let symbol = match reference.target() {
                UnitReferenceTarget::Symbol(symbol) => Some(*symbol),
                UnitReferenceTarget::Declaration(declaration) => {
                    names.declaration_symbol(*declaration)
                }
                _ => None,
            };
            if let Some(symbol) = symbol {
                references_by_span.insert(span_key(reference.span()), symbol);
            }
        }
        let mut contracts_by_call = BTreeMap::<_, Vec<_>>::new();
        for &contract in source_rows(contracts, source_unit.index(), |contract| {
            contract.call().source_unit().index()
        }) {
            contracts_by_call
                .entry(contract.call())
                .or_default()
                .push(contract);
        }
        let mut receiver_contracts_by_call = BTreeMap::new();
        for &contract in source_rows(receiver_contracts, source_unit.index(), |contract| {
            contract.call().source_unit().index()
        }) {
            if receiver_contracts_by_call
                .insert(contract.call(), contract)
                .is_some()
            {
                return Err(OwnershipCheckingError::InvalidUnitCall {
                    source_unit: contract.call().source_unit().index(),
                    expression: contract.call().expression().index(),
                });
            }
        }
        let source_loan_base = loans.len();
        let source_delivery_base = value_deliveries.len();
        let source_construction_base = construction_plans.len();
        let source_receiver_base = receiver_facts.len();
        Ok(Self {
            source_loan_base,
            source_delivery_base,
            source_construction_base,
            lp_composite_constructions: Default::default(),
            unit_imported_grouped_field_rows: None,
            imported_grouped_field_rows: Default::default(),
            imported_grouped_field_bodies: Default::default(),
            unit_relay_roots: None,
            relay_roots: Default::default(),
            relay_deliveries: Default::default(),
            fresh_list_body: Default::default(),
            source_receiver_base,
            list_forms: None,
            callable_sources,
            iterations: BTreeMap::new(),
            map_iterations: BTreeMap::new(),
            entered_calls: std::collections::BTreeSet::new(),
            interpolation_evaluations: BTreeMap::new(),
            call_dispatch: BTreeMap::new(),
            completed_arguments: std::collections::BTreeSet::new(),
            visited_lambdas: std::collections::BTreeSet::new(),
            constant_control: false,
            conditional_slots: false,
            loop_moved: BTreeMap::new(),
            exact_guard_scope: None,
            short_circuits: BTreeMap::new(),
            constant_materializations: BTreeMap::new(),
            sources,
            parsed,
            parsed_sources: None,
            cf_factory_constructions: None,
            cf_project_pair: None,
            mixed_loop: None,
            source_unit,
            names,
            typed,
            bindings,
            capture_index,
            closures,
            transferabilities,
            construction_descriptors,
            references_by_span,
            symbols_by_span,
            variable_kinds: BTreeMap::new(),
            field_kinds,
            contracts_by_call,
            receiver_contracts_by_call,
            current_receiver: None,
            checking_borrow_return: false,
            nested_borrow_returns: Default::default(),
            nested_range: Default::default(),
            allowed_borrow_call: None,
            map_receiver_propagation: None,
            map_receiver_requires: Default::default(),
            inline_range: None,
            no_carry: None,
            no_carry_prefix: Default::default(),
            no_carry_proofs: Vec::new(),
            borrow_results: Default::default(),
            box_shared_arguments: Default::default(),
            nested_shared: None,
            nullable_recurrence: Default::default(),
            active_indexed_copy_use: None,
            indexed_caller_item: None,
            indexed_copy_reads: BTreeMap::new(),
            indexed_lexical_index: None,
            indexed_lexical_formed: BTreeSet::new(),
            indexed_lexical_committed: BTreeMap::new(),
            element_field_reads: BTreeMap::new(),
            indexed_publication_obligations: None,
            test_state: Default::default(),
            same_backing_ranges: BTreeMap::new(),
            paired_guard_receipts: BTreeMap::new(),
            active_same_backing_item: None,
            range_use_slots: BTreeMap::new(),
            conditional_alias: Default::default(),
            replacement_choice: Default::default(),
            conditional_for_escape: None,
            conditional_while_zero: None,
            callback_prefix: Default::default(),
            named_callable_prefix: None,
            named_callable_prefixes: BTreeMap::new(),
            computed_callee_site: None,
            computed_callee_retirements: BTreeMap::new(),
            guarded_capture_site: None,
            guarded_capture_inputs: BTreeMap::new(),
            borrow_call_admission: std::cell::OnceCell::new(),
            conditional_scope: None,
            mixed_single_backing_sites: BTreeMap::new(),
            mixed_range_tails: std::cell::OnceCell::new(),
            mixed_range_returns: BTreeMap::new(),
            list_return_pairs: std::cell::RefCell::default(),
            direct_return_borrow_callers: std::cell::OnceCell::new(),
            return_borrow_candidates: BTreeMap::new(),
            loop_spans: loop_spans::LoopSpans::default(),
            loop_accesses: Vec::new(),
            range_producers: Default::default(),
            normal_member_receivers: Default::default(),
            member_return_guards: Default::default(),
            range_join_arm: None,
            alias_range_replacement: None,
            independent_range_arm: None,
            current_borrow_return: None,
            borrow_return_origins: Vec::new(),
            expression_live_after: Vec::new(),
            branch_capture_releases: BTreeMap::new(),
            branch_release_holders: BTreeSet::new(),
            call_capture_sources: BTreeMap::new(),
            if_branch_live_in: BTreeMap::new(),
            when_entry_live_in: BTreeMap::new(),
            statement_live_after: Vec::new(),
            non_fallthrough_whiles: Default::default(),
            loop_has_exit: BTreeMap::new(),
            codes,
            diagnostics,
            formed_owned_locals: Vec::new(),
            loans,
            value_deliveries,
            receiver_facts,
            receiver_activations: Vec::new(),
            conditional_receiver_deliveries,
            rc_effects,
            construction_plans,
            non_null_assertions,
            ownership_primitives: Vec::new(),
            field_replacements: Vec::new(),
            checker_deferred: Vec::new(),
            nullable_whens: Default::default(),
        })
    }
}

// 引用按规范源键排序，SourceUnitId 也按该键分配。两类契约以源编号为首排序键。
fn source_rows<T>(rows: &[T], source: usize, source_of: impl Fn(&T) -> usize) -> &[T] {
    let start = rows.partition_point(|row| source_of(row) < source);
    let tail = &rows[start..];
    let count = tail.partition_point(|row| source_of(row) == source);
    &tail[..count]
}

#[test]
fn source_rows_preserve_ties_and_skip_unrelated_sources() {
    use std::cell::Cell;

    let rows: Vec<_> = (0..4096).map(|i| (2 * (i / 4), i)).collect();
    for source in [0, 1, 1024, 2046, 2047] {
        let probes = Cell::new(0);
        let selected = source_rows(&rows, source, |row| {
            probes.set(probes.get() + 1);
            row.0
        });
        let expected: Vec<_> = rows.iter().copied().filter(|row| row.0 == source).collect();
        assert_eq!(selected, expected);
        assert!(
            probes.get() < 64,
            "scanned {} keys for source {source}",
            probes.get()
        );
    }
    assert!(source_rows::<usize>(&[], 0, |row| *row).is_empty());
}
