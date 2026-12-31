//! Ownership validation and authenticated resource callers.
use super::*;

impl CompilationUnitOwnership {
    pub(in crate::ownership_checking::compilation_unit::product) fn take_covered_loop_markers(
        successful: bool,
        dataflow: &mut dataflow::Analysis,
    ) -> Vec<UnitOwnershipDeferredFact> {
        if successful
            && dataflow.prepared_partial_resources.is_empty()
            && !dataflow.prepared_loop_resources.is_empty()
            && dataflow.deferred.len() == dataflow.prepared_loop_resources.len()
            && dataflow.deferred.iter().all(|marker| {
                dataflow
                    .prepared_loop_resources
                    .get(&marker.expression())
                    .is_some_and(|row| row.marker == *marker)
            })
        {
            std::mem::take(&mut dataflow.deferred)
        } else {
            Vec::new()
        }
    }

    /// 查询一个 unit-global 类型的结构化跨线程转移能力。
    #[must_use]
    pub fn transferability(&self, ty: UnitTypeId) -> Option<Transferability> {
        self.transferabilities.get(ty.index()).copied()
    }

    /// 返回阻止 validated codegen gate 的显式 recovery 边界。
    #[must_use]
    pub fn deferred(&self) -> &[UnitOwnershipDeferredFact] {
        &self.deferred
    }

    /// 没有诊断，且全部推迟都只因资源的析构位置不能静态确定。
    pub(in crate::ownership_checking::compilation_unit) fn awaits_only_resource_lifetimes(
        &self,
    ) -> bool {
        self.diagnostics.is_empty()
            && !self.deferred.is_empty()
            && self
                .deferred
                .iter()
                .all(|fact| fact.reason() == OwnershipDeferredReason::ResourceLifetime)
    }

    /// 无 ownership error、drop plan 完整且不含常量来源时才发布基础 codegen view。
    pub fn validate(self) -> Result<ValidatedCompilationUnitOwnership, Box<Self>> {
        if !self.has_valid_ownership_model() {
            Err(Box::new(self))
        } else {
            Ok(ValidatedCompilationUnitOwnership(self))
        }
    }

    pub(in crate::ownership_checking::compilation_unit) fn has_valid_ownership_model(
        &self,
    ) -> bool {
        self.deferred.is_empty()
            && self.when_observation.is_none()
            && self.nullable_lexical_resource.is_none()
            && self.prepared_partial_resources.is_empty()
            && self.prepared_loop_resources.is_empty()
            && self.has_ordinary_ownership_core()
    }

    fn has_ordinary_ownership_core(&self) -> bool {
        let has_error = self
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.severity() == Severity::Error);
        self.provenance.typed_basic_is_valid
            && !has_error
            && !self.provenance.requires_constant_capability
            && self.ownership_primitives_are_valid()
            && self.field_replacements_are_valid()
            && self.iterations_are_valid()
    }

    pub(in crate::ownership_checking) fn checked_partial_resource_callers(
        &self,
        typed: &ValidatedCompilationUnitTypes,
    ) -> Option<std::collections::BTreeMap<UnitItemId, &PreparedPartialResource>> {
        // Provisional formatter requirements cannot authorize lowering.
        if self.has_incomplete_nominal_display(typed) {
            return None;
        }
        self.validate_partial_resource_callers(typed)
    }

    fn has_incomplete_nominal_display(&self, typed: &ValidatedCompilationUnitTypes) -> bool {
        self.interpolation_evaluations().iter().any(|evaluation| {
            evaluation.completes()
                && evaluation.requirement().is_some_and(|requirement| {
                    typed.types().completed_root_display(evaluation.operand()) != Some(requirement)
                })
        })
    }

    // Only use the relaxed shape to derive implicit call types. No AST/product
    // view exposing provisional lowering facts is returned to callers.
    pub(crate) fn can_complete_partial_resource_display(
        &self,
        typed: &ValidatedCompilationUnitTypes,
    ) -> bool {
        self.has_incomplete_nominal_display(typed)
            && self.validate_partial_resource_callers(typed).is_some()
    }

    fn validate_partial_resource_callers(
        &self,
        typed: &ValidatedCompilationUnitTypes,
    ) -> Option<std::collections::BTreeMap<UnitItemId, &PreparedPartialResource>> {
        if !self.is_compatible_with(typed)
            || !self.has_ordinary_ownership_core()
            || self.prepared_partial_resources.is_empty()
            || !self.prepared_loop_resources.is_empty()
        {
            return None;
        }
        if self
            .prepared_partial_resources
            .values()
            .any(|proof| proof.guarded_complementary().is_some())
            && (self.prepared_partial_resources.len() != 1
                || self.when_observation.is_some()
                || self.nullable_lexical_resource.is_some()
                || self.held_rotation.is_some()
                || self.named_direct.is_some()
                || self.scoped_nested.is_some()
                || self.conditional_break.is_some()
                || !self.selected_owned_loops.is_empty())
        {
            return None;
        }
        #[cfg(any(test, feature = "e2-two-source-test-support"))]
        let factory_index = (super::super::prepared_partial_resource::factory::private_pair()
            .is_some()
            && self.prepared_partial_resources.len() == 1
            && self
                .prepared_partial_resources
                .values()
                .any(PreparedPartialResource::has_unconsumed_factory))
        .then(|| {
            super::super::prepared_partial_resource::factory::FactoryPlans::new(
                &self.construction_plans,
            )
        });
        let mut controls = std::collections::BTreeMap::new();
        let mut callers = std::collections::BTreeMap::new();
        let mut ordered = std::collections::HashMap::new();
        let mut empty_exits = std::collections::HashSet::new();
        for (&key, proof) in &self.prepared_partial_resources {
            #[cfg(any(test, feature = "e2-two-source-test-support"))]
            if proof.has_unconsumed_factory()
                && (!proof.private_scope_matches()
                    || !factory_index.as_ref().is_some_and(|plans| {
                        proof
                            .checked_pending_factory(typed.types(), plans)
                            .is_some()
                    }))
            {
                return None;
            }
            if let Some(guarded) = proof.guarded_complementary() {
                let roots = guarded.roots();
                let carries = |root| {
                    roots.contains(&root)
                        || guarded
                            .third_sibling()
                            .is_some_and(|third| third.birth().0 == root)
                };
                let sentinel = proof.ordinary()?;
                // The two conditional obligations are represented ONLY by
                // the sealed carriers. All published Named rows, including
                // wrong-point rows not in the normal-exit index, must agree.
                let actual = self
                    .drops
                    .iter()
                    .filter(
                        |row| matches!(row.target(), UnitDropTarget::Named(root) if carries(root)),
                    )
                    .copied();
                let conflicting_loan = self.loans.iter().any(|loan| {
                    matches!(loan.target(), UnitLoanTarget::Place(place) if carries(place.root()))
                });
                if !actual.eq([sentinel]) || conflicting_loan {
                    return None;
                }
            }
            if let Some((first, _)) = proof.acquisitions
                && !empty_exits.insert(UnitDropPoint::ControlTransfer(first))
            {
                return None;
            }
            if let Some(errors) = proof.late_peer_errors() {
                if !empty_exits.insert(UnitDropPoint::ControlTransfer(proof.returned())) {
                    return None;
                }
                for (at, row) in errors {
                    if row.is_none() && !empty_exits.insert(UnitDropPoint::ControlTransfer(at)) {
                        return None;
                    }
                }
            }
            if !proof.validates(key, typed.types())
                || !proof
                    .markers()
                    .all(|marker| controls.insert(marker.expression(), marker).is_none())
                || callers.insert(proof.callable, proof).is_some()
            {
                return None;
            }
            for row in proof.exit_rows() {
                let (caller, queue) = ordered
                    .entry(row.point())
                    .or_insert_with(|| (proof.callable, std::collections::VecDeque::new()));
                if *caller != proof.callable || queue.iter().any(|existing| *existing == row) {
                    return None;
                }
                queue.push_back(row);
            }
        }
        if controls.len() != self.deferred.len()
            || self
                .deferred
                .iter()
                .any(|marker| controls.remove(&marker.expression()) != Some(*marker))
        {
            return None;
        }
        for drop in &self.drops {
            if empty_exits.contains(&drop.point()) {
                return None;
            }
            if let Some((_, queue)) = ordered.get_mut(&drop.point())
                && queue.pop_front() != Some(drop)
            {
                return None;
            }
        }
        ordered
            .values()
            .all(|(_, queue)| queue.is_empty())
            .then_some(callers)
    }
    pub(in crate::ownership_checking) fn checked_loop_resource_callers(
        &self,
        typed: &ValidatedCompilationUnitTypes,
        inputs: &[crate::name_resolution::SourceUnitInput<'_>],
    ) -> Option<std::collections::BTreeMap<UnitItemId, &PreparedLoopResource>> {
        if !self.is_compatible_with(typed)
            || !self.has_ordinary_ownership_core()
            || self.prepared_loop_resources.is_empty()
            || !self.prepared_partial_resources.is_empty()
            || self
                .interpolation_evaluations()
                .iter()
                .any(|evaluation| evaluation.completes() && evaluation.requirement().is_some())
        {
            return None;
        }
        let mut controls = std::collections::BTreeMap::new();
        let mut callers = std::collections::BTreeMap::new();
        let mut zero = std::collections::HashSet::new();
        let mut roots = std::collections::BTreeSet::new();
        for (&key, row) in &self.prepared_loop_resources {
            let source = inputs
                .iter()
                .find(|input| input.source_id() == row.original.source_id())?;
            if !row.validates(key, typed.types(), source.parsed())
                || callers.insert(row.callable, row).is_some()
                || controls.insert(key, row.marker).is_some()
                || !zero.insert(row.cleanup)
                || !roots.insert(row.root)
            {
                return None;
            }
        }
        if controls.len() != self.deferred.len()
            || self
                .deferred
                .iter()
                .any(|marker| controls.remove(&marker.expression()) != Some(*marker))
            || self.drops.iter().any(|drop| {
                zero.contains(&drop.point())
                    || matches!(drop.target(), UnitDropTarget::Named(root) if roots.contains(&root))
            })
        {
            return None;
        }
        Some(callers)
    }
}

impl CompilationUnitOwnership {
    pub(in crate::ownership_checking) fn checked_when_resource(
        &self,
        typed: &ValidatedCompilationUnitTypes,
    ) -> Option<&PreparedWhenResource> {
        let row = self.deferred_when_resource(typed)?;
        let prior_symbols = row
            .ordered_preceding()
            .filter_map(|fact| match fact.target() {
                crate::ownership_checking::UnitDropTarget::Named(symbol) => Some(symbol),
                _ => None,
            })
            .collect::<std::collections::BTreeSet<_>>();
        let at_exit = self.drops.iter().filter(|drop| drop.point() == row.exit());
        (self.has_ordinary_ownership_core()
            && row.matches_lexical_callable(typed.types(), &self.drops)
            && !self
                .interpolation_evaluations()
                .iter()
                .any(|e| e.completes() && e.requirement().is_some())
            && at_exit.copied().eq(row.ordered_preceding())
            && !self.drops.iter().any(|drop| {
                matches!(drop.target(), crate::ownership_checking::UnitDropTarget::Named(symbol)
                    if symbol == row.root() || (prior_symbols.contains(&symbol)
                        && drop.point() != row.exit()))
            }))
        .then_some(row)
    }

    /// Inspect a sole deferred enum join for Refine planning. This is not a
    /// validated ownership view and cannot admit a native or constant route.
    #[doc(hidden)]
    pub fn deferred_when_resource(
        &self,
        typed: &ValidatedCompilationUnitTypes,
    ) -> Option<&PreparedWhenResource> {
        let row = self.when_observation.as_deref()?;
        (self.is_compatible_with(typed)
            && !self.provenance.requires_constant_capability
            && self.provenance.typed_basic_is_valid
            && self.diagnostics.is_empty()
            && self.prepared_partial_resources.is_empty()
            && self.prepared_loop_resources.is_empty()
            && self.deferred.as_slice() == [row.marker]
            && typed.types().symbol_type(row.root()) == Some(row.resource())
            && match row.result_test() {
                Some(test) => {
                    test.source_unit() == row.control().source_unit()
                        && typed.types().expression_type(test).is_some()
                        && row.consumed_entry() == 0
                        && row.retained_entry() == 1
                        && row.ordered_preceding().next().is_none()
                }
                None => typed.types().when_closed_after(row.control()) == Some(2),
            }
            && typed.types().aggregate_projection(row.payload()).is_some())
        .then_some(row)
    }
}

impl CompilationUnitOwnership {
    pub(super) fn take_covered_nullable_lexical_resource(
        successful: bool,
        no_when: bool,
        dataflow: &mut dataflow::Analysis,
    ) -> (
        Option<Box<PreparedNullableLexicalResource>>,
        Option<UnitOwnershipDeferredFact>,
    ) {
        let receipt = dataflow.nullable_lexical_resource.take();
        let covered = receipt
            .as_ref()
            .filter(|row| {
                successful
                    && no_when
                    && dataflow.deferred.as_slice() == [row.marker()]
                    && dataflow.prepared_partial_resources.is_empty()
                    && dataflow.prepared_loop_resources.is_empty()
            })
            .and_then(|_| dataflow.deferred.pop());
        (receipt, covered)
    }
    pub(in crate::ownership_checking) fn checked_nullable_lexical_resource(
        &self,
        typed: &ValidatedCompilationUnitTypes,
    ) -> Option<&PreparedNullableLexicalResource> {
        let row = self.nullable_lexical_resource.as_deref()?;
        (self.is_compatible_with(typed)
            && self.has_ordinary_ownership_core()
            && !self.has_incomplete_nominal_display(typed)
            && self.when_observation.is_none()
            && self.prepared_partial_resources.is_empty()
            && self.prepared_loop_resources.is_empty()
            && self.deferred.as_slice() == [row.marker()]
            && self.diagnostics.is_empty()
            && row.validates_types(typed.types())
            && row.validates_drops(&self.drops)
            && self.call_site_was_entered(row.call())
            && self.call_may_dispatch(row.call()) == Some(true)
            && self.call_argument_completed(row.argument())
            && self
                .value_deliveries
                .iter()
                .filter(|delivery| {
                    delivery.call() == row.call()
                        && delivery.argument() == row.argument()
                        && delivery.kind() == crate::ownership_checking::UnitValueDeliveryKind::Move
                        && delivery
                            .place()
                            .is_some_and(|place| place.is_root() && place.root() == row.root())
                })
                .count()
                == 1)
            .then_some(row)
    }
}
