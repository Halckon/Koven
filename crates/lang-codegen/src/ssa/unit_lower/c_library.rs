//! Multi-root SSA lowering entrypoints for C ABI library exports.

use std::collections::BTreeMap;

use super::super::{DeclarationId, FunctionId, LoweringError, Program};
use super::lower_unit_roots_impl;

/// Multi-root lowering for C ABI library exports (top-level monomorphic roots only).
pub(crate) fn lower_owned_unit_c_library_roots(
    unit: &lang_frontend::ownership_checking::OwnedCompilationUnitView<'_, '_>,
    entries: &[DeclarationId],
) -> Result<(Program, BTreeMap<DeclarationId, FunctionId>), LoweringError> {
    lower_unit_roots_impl(
        (unit.sources(), unit.inputs()),
        unit.names(),
        unit.types(),
        unit.ownership(),
        None,
        (entries, true),
        #[cfg(test)]
        None,
    )
}

/// Multi-root lowering for C ABI library exports from a const-owned compilation unit.
pub(crate) fn lower_const_owned_unit_c_library_roots(
    unit: &lang_frontend::ownership_checking::ConstOwnedCompilationUnitView<'_, '_>,
    entries: &[DeclarationId],
) -> Result<(Program, BTreeMap<DeclarationId, FunctionId>), LoweringError> {
    lower_unit_roots_impl(
        (unit.sources(), unit.inputs()),
        unit.names(),
        unit.types(),
        unit.ownership(),
        Some(unit.constant_ownership()),
        (entries, true),
        #[cfg(test)]
        None,
    )
}
