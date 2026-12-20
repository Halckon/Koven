//! Preserve the original per-source planner order when restoring a refused source.
use super::CompilationUnitOwnership;
use crate::{
    name_resolution::SourceUnitId,
    ownership_checking::{
        UnitDropFact, compilation_unit::owner_transport_validation::point_source,
    },
};

impl CompilationUnitOwnership {
    pub(in crate::ownership_checking) fn restore_observed_mixed_loop_drops(
        &mut self,
        source: SourceUnitId,
        drops: Vec<UnitDropFact>,
    ) -> bool {
        let Some(position) = self.observed_mixed_loop_position(source, &drops) else {
            return false;
        };
        self.named_drop_targets
            .extend(Self::index_named_drop_targets(&drops));
        self.drops.splice(position..position, drops);
        true
    }

    // Only after observed_mixed_loop_position authenticated the sorted raw table.
    pub(in crate::ownership_checking) fn observed_alias_source_drops(
        &self,
        source: SourceUnitId,
    ) -> &[UnitDropFact] {
        let key = |fact: &UnitDropFact| point_source(fact.point()).index();
        let source = source.index();
        let first = self.drops.partition_point(|fact| key(fact) < source);
        let last = self.drops[first..].partition_point(|fact| key(fact) == source);
        &self.drops[first..first + last]
    }

    pub(in crate::ownership_checking) fn observed_mixed_loop_position(
        &self,
        source: SourceUnitId,
        drops: &[UnitDropFact],
    ) -> Option<usize> {
        let key = |fact: &UnitDropFact| point_source(fact.point()).index();
        let source = source.index();
        // An existing row at this source means it was not the isolated
        // refused source. Never replace, interleave, or duplicate its facts.
        if drops.iter().any(|fact| key(fact) != source)
            || self.drops.iter().any(|fact| key(fact) == source)
            || !self.drops.is_sorted_by_key(key)
        {
            return None;
        }
        Some(self.drops.partition_point(|fact| key(fact) < source))
    }
}
