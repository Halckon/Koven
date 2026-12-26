//! Single-unit C ABI v0.1 library object emission from checked frontend products.

use std::path::Path;

use lang_codegen::{
    CExportBinding, NativeObjectError, c_abi::CLibraryExportPlan, emit_native_c_library_object,
    emit_native_const_c_library_object,
};
use lang_frontend::{
    analysis::UnitNameSnapshot,
    name_resolution::SymbolKind,
    ownership_checking::{const_owned_compilation_unit_view, owned_compilation_unit_view},
    source::SourceId,
    type_checking::TypeEnvironment,
};

use super::{CheckedProducts, SingleEntryError, UnitBuildError, check_single_unit_frontend};

/// Runs single-unit frontend analysis, resolves each `(koven_fn, c_export_name)` pair
/// to a unique top-level function declaration in `source`, and emits a PIC library `.o`.
pub(crate) fn emit_c_library_object(
    snapshot: &UnitNameSnapshot,
    type_environment: &TypeEnvironment,
    source: SourceId,
    exports: &[(String, String)],
    object: &Path,
) -> Result<CLibraryExportPlan, UnitBuildError> {
    let checked = check_single_unit_frontend(snapshot, type_environment, source)?;
    let names = checked.names;
    let index = names.names().index();
    let source_unit = index
        .source_units()
        .iter()
        .find(|unit| unit.source_id() == source)
        .ok_or(UnitBuildError::MissingSingleSource)?
        .id();

    let mut bindings = Vec::with_capacity(exports.len());
    for (koven_name, export_name) in exports {
        let candidates = index
            .declarations()
            .iter()
            .filter(|declaration| {
                declaration.source_unit() == source_unit
                    && declaration.kind() == SymbolKind::Function
                    && declaration.name() == koven_name.as_str()
            })
            .collect::<Vec<_>>();
        match candidates.as_slice() {
            [] => {
                return Err(UnitBuildError::SingleEntry(SingleEntryError::Missing(
                    koven_name.clone(),
                )));
            }
            [single] => {
                bindings.push(CExportBinding {
                    declaration: single.id(),
                    export_name: export_name.clone(),
                });
            }
            many => {
                return Err(UnitBuildError::SingleEntry(SingleEntryError::Ambiguous {
                    name: koven_name.clone(),
                    count: many.len(),
                }));
            }
        }
    }

    let sources = snapshot.sources();
    let inputs = snapshot.inputs();
    match &checked.products {
        CheckedProducts::Basic { typed, owned, .. } => {
            let unit = owned_compilation_unit_view(
                sources,
                &inputs,
                names,
                type_environment,
                typed,
                owned,
            )
            .map_err(|err| UnitBuildError::Codegen(NativeObjectError::from(err)))?;
            emit_native_c_library_object(&unit, &bindings, object).map_err(UnitBuildError::Codegen)
        }
        CheckedProducts::Constant { typed, owned } => {
            let unit = const_owned_compilation_unit_view(
                sources,
                &inputs,
                names,
                type_environment,
                typed,
                owned,
            )
            .map_err(|err| UnitBuildError::Codegen(NativeObjectError::from(err)))?;
            emit_native_const_c_library_object(&unit, &bindings, object)
                .map_err(UnitBuildError::Codegen)
        }
        CheckedProducts::PreparedResource { .. }
        | CheckedProducts::PreparedLoopResource { .. }
        | CheckedProducts::PreparedMixedLoop { .. } => Err(UnitBuildError::SingleEntry(
            SingleEntryError::InvalidConventionalShape(
                "C ABI v0.1 library export supports basic/constant owned units only".to_owned(),
            ),
        )),
    }
}
