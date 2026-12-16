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
        if !self.is_compatible_with(typed)
            || !self.has_ordinary_ownership_core()
            || self.prepared_partial_resources.is_empty()
            || !self.prepared_loop_resources.is_empty()
            // The ordinary Display re-elaboration intentionally never consumes
            // deferred ownership. Do not lower a provisionally typed method here.
            || self.interpolation_evaluations().iter().any(|evaluation|
                evaluation.completes() && evaluation.requirement().is_some())
        {
            return None;
        }
        let mut controls = std::collections::BTreeMap::new();
        let mut callers = std::collections::BTreeMap::new();
        let mut ordered = std::collections::HashMap::new();
        for (&key, proof) in &self.prepared_partial_resources {
            if !proof.validates(key, typed.types())
                || !proof
                    .markers()
                    .all(|marker| controls.insert(marker.expression(), marker).is_none())
                || callers.insert(proof.callable, proof).is_some()
                || !proof
                    .exit_rows()
                    .all(|row| ordered.insert(row.point(), (row, false)).is_none())
            {
                return None;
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
            if let Some((expected, seen)) = ordered.get_mut(&drop.point()) {
                if *seen || *expected != drop {
                    return None;
                }
                *seen = true;
            }
        }
        ordered.values().all(|(_, seen)| *seen).then_some(callers)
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
        let at_exit = self
            .drops
            .iter()
            .filter(|drop| drop.point() == row.preceding().point());
        (self.has_ordinary_ownership_core()
            && !self
                .interpolation_evaluations()
                .iter()
                .any(|e| e.completes() && e.requirement().is_some())
            && at_exit.copied().eq(row.ordered_preceding())
            && !self.drops.iter().any(|drop| {
                matches!(drop.target(), crate::ownership_checking::UnitDropTarget::Named(symbol)
                    if symbol == row.root() || (prior_symbols.contains(&symbol)
                        && drop.point() != row.preceding().point()))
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
            && typed.types().when_closed_after(row.control()) == Some(2)
            && typed.types().aggregate_projection(row.payload()).is_some())
        .then_some(row)
    }
}
