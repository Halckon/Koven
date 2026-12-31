//! Test-only identity of the exact already-selected emission products.
use super::{CheckedProducts, CheckedUnit, NativeUnitEntry, UnitEntrySelection, UnitNameSnapshot};
use crate::project_route_observation::{self, ProjectAdmission};

mod cf_x03_neighbors;
pub(crate) use cf_x03_neighbors::observe_cf_x03_neighbor_build;

pub(super) fn selected_entry(
    snapshot: &UnitNameSnapshot,
    checked: &CheckedUnit<'_>,
    selection: UnitEntrySelection<'_>,
    entry: NativeUnitEntry,
) {
    // This is the same checked value, including process-display completion,
    // which the caller immediately passes to emit_resolved. No path or fixture
    // name is used to nominate an admission path.
    let admission = match &checked.products {
        CheckedProducts::Basic { .. } => ProjectAdmission::Basic,
        CheckedProducts::Constant { .. } => ProjectAdmission::Constant,
        CheckedProducts::PreparedResource { .. } => ProjectAdmission::PreparedResource,
        CheckedProducts::PreparedLoopResource { .. } => ProjectAdmission::PreparedLoopResource,
        CheckedProducts::PreparedMixedLoop { .. } => ProjectAdmission::PreparedMixedLoop,
    };
    cf_x03_neighbors::selected_entry(snapshot, checked, selection, entry, admission);
    project_route_observation::selected_entry(snapshot, checked.names, selection, entry, admission);
}
