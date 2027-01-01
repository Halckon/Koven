//! Multi-root C ABI v0.1 library object emission from checked compilation units.

use std::collections::BTreeSet;
use std::path::Path;

use lang_frontend::{
    name_resolution::{DeclarationId, ValidatedCompilationUnitNames},
    ownership_checking::{ConstOwnedCompilationUnitView, OwnedCompilationUnitView},
    type_checking::CompilationUnitTypes,
};

use crate::{
    c_abi::{
        CLibraryExportPlan, CTarget, extract_opaque_handle_metadata, extract_pod_struct_metadata,
        plan_c_library_exports_by_id_with_meta,
    },
    llvm,
    ssa::unit_lower::orchestrate::c_library::{
        lower_const_owned_unit_c_library_roots, lower_owned_unit_c_library_roots,
    },
};

use super::{
    NativeObjectError, NativeObjectErrorKind, SiblingObject, map_backend_error, map_lowering_error,
};

fn native_error(kind: NativeObjectErrorKind, detail: impl Into<String>) -> NativeObjectError {
    NativeObjectError {
        kind,
        span: None,
        detail: detail.into(),
        diagnostic: None,
    }
}

/// Binds one top-level monomorphic Koven declaration to a verbatim public C symbol name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CExportBinding {
    /// Resolved top-level function declaration in the compilation unit.
    pub declaration: DeclarationId,
    /// Public C symbol name to export verbatim.
    pub export_name: String,
}

/// Emits a PIC native library object with C ABI v0.1 export wrappers and
/// library DWARF debug info (without synthesizing `main`) from an owned unit.
pub fn emit_native_c_library_object(
    unit: &OwnedCompilationUnitView<'_, '_>,
    exports: &[CExportBinding],
    output: &Path,
) -> Result<CLibraryExportPlan, NativeObjectError> {
    let roots = collect_unique_roots(exports)?;
    let (program, lowered_roots) =
        lower_owned_unit_c_library_roots(unit, &roots).map_err(map_lowering_error)?;
    emit_c_library_program(
        (unit.sources(), unit.names(), unit.types()),
        &program,
        &lowered_roots,
        exports,
        output,
    )
}

/// Emits a PIC native library object with C ABI v0.1 export wrappers from a const-owned unit.
pub fn emit_native_const_c_library_object(
    unit: &ConstOwnedCompilationUnitView<'_, '_>,
    exports: &[CExportBinding],
    output: &Path,
) -> Result<CLibraryExportPlan, NativeObjectError> {
    let roots = collect_unique_roots(exports)?;
    let (program, lowered_roots) =
        lower_const_owned_unit_c_library_roots(unit, &roots).map_err(map_lowering_error)?;
    emit_c_library_program(
        (unit.sources(), unit.names(), unit.types()),
        &program,
        &lowered_roots,
        exports,
        output,
    )
}

fn collect_unique_roots(
    exports: &[CExportBinding],
) -> Result<Vec<DeclarationId>, NativeObjectError> {
    if exports.is_empty() {
        return Err(native_error(
            NativeObjectErrorKind::InvalidEntry,
            "C library export whitelist must not be empty",
        ));
    }
    let mut seen = BTreeSet::new();
    let mut roots = Vec::with_capacity(exports.len());
    for export in exports {
        if seen.insert(export.declaration) {
            roots.push(export.declaration);
        }
    }
    Ok(roots)
}

fn emit_c_library_program(
    (sources, names, types): (
        &lang_frontend::source::SourceMap,
        &ValidatedCompilationUnitNames,
        &CompilationUnitTypes,
    ),
    program: &crate::ssa::model::Program,
    lowered_roots: &std::collections::BTreeMap<DeclarationId, crate::ssa::model::FunctionId>,
    exports: &[CExportBinding],
    output: &Path,
) -> Result<CLibraryExportPlan, NativeObjectError> {
    let [ssa_module] = program.modules.as_slice() else {
        return Err(native_error(
            NativeObjectErrorKind::InvalidModel,
            "C library lowering expected a single SSA module",
        ));
    };
    let mut id_bindings = Vec::with_capacity(exports.len());
    for export in exports {
        let Some(&fn_id) = lowered_roots.get(&export.declaration) else {
            return Err(native_error(
                NativeObjectErrorKind::InvalidEntry,
                format!(
                    "exported declaration for C symbol `{}` was not lowered",
                    export.export_name
                ),
            ));
        };
        id_bindings.push((fn_id, export.export_name.as_str()));
    }
    let target = CTarget::host()
        .map_err(|err| native_error(NativeObjectErrorKind::Backend, err.to_string()))?;
    let pod_meta = extract_pod_struct_metadata(ssa_module, names, types);
    let handle_meta = extract_opaque_handle_metadata(ssa_module, names, types);
    let export_plan = plan_c_library_exports_by_id_with_meta(
        target,
        ssa_module,
        &id_bindings,
        Some(&pod_meta),
        Some(&handle_meta),
    )
            .map_err(|err| native_error(NativeObjectErrorKind::InvalidEntry, err.to_string()))?;
    let temporary = SiblingObject::reserve(output)?;
    llvm::emit_verified_library_object(program, sources, &export_plan, temporary.path())
        .map_err(|error| map_backend_error(sources, program, error))?;
    temporary.commit(output)?;
    Ok(export_plan)
}
