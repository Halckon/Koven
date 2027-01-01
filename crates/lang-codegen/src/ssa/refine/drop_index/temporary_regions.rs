//! Source-qualified callable lookup for complete protocol-1 regions.
use super::{HashMap, RefineDropIndex};
use lang_frontend::{
    ownership_checking::{
        UnitDirectCallLoanRegion, UnitLoanActionCoverage, UnitLoanActionObservation,
    },
    type_checking::UnitItemId,
};

pub(super) type Rows = HashMap<UnitItemId, Vec<(usize, usize)>>;

pub(in crate::ssa::refine) fn callable_of(region: &UnitDirectCallLoanRegion) -> Option<UnitItemId> {
    if region.protocol_version() == 1 && region.coverage() == UnitLoanActionCoverage::Complete {
        region.callable()
    } else {
        None
    }
}

impl RefineDropIndex {
    pub(in crate::ssa::refine) fn temporary_region_rows(
        &self,
        callable: UnitItemId,
        observations: &[UnitLoanActionObservation],
    ) -> &[(usize, usize)] {
        if observations.is_empty() {
            return &[];
        }
        self.temporary_regions
            .get_or_init(|| {
                let mut rows = Rows::new();
                for (catalog, observation) in observations.iter().enumerate() {
                    for (ordinal, region) in observation.regions().iter().enumerate() {
                        #[cfg(test)]
                        super::super::temporary_receipt::drop_lookup_work::visit_region(true);
                        if let Some(callable) = callable_of(region) {
                            rows.entry(callable).or_default().push((catalog, ordinal));
                        }
                    }
                }
                rows
            })
            .get(&callable)
            .map_or(&[], Vec::as_slice)
    }
}

/// P3 complete region ordinals preserve multiplicity and original catalog ownership.
impl RefineDropIndex {
    pub(in crate::ssa::refine) fn named_region_rows(
        &self,
        callable: UnitItemId,
        observations: &[UnitLoanActionObservation],
    ) -> &[(usize, usize)] {
        self.named_regions
            .get_or_init(|| {
                let mut rows = Rows::new();
                for (catalog, observation) in observations.iter().enumerate() {
                    for (ordinal, region) in observation.regions().iter().enumerate() {
                        if region.protocol_version() == 3
                            && region.coverage() == UnitLoanActionCoverage::Complete
                            && let Some(item) = region.callable()
                        {
                            rows.entry(item).or_default().push((catalog, ordinal));
                        }
                    }
                }
                rows
            })
            .get(&callable)
            .map_or(&[], Vec::as_slice)
    }
}
