//! C ABI v0.1 library object emission from checked single-unit or project frontend products.

use std::path::Path;

use lang_codegen::{
    CExportBinding, NativeObjectError, c_abi::CLibraryExportPlan, emit_native_c_library_object,
    emit_native_const_c_library_object,
};
use lang_frontend::{
    analysis::UnitNameSnapshot,
    name_resolution::{DeclarationVisibility, SymbolKind},
    ownership_checking::{const_owned_compilation_unit_view, owned_compilation_unit_view},
    source::SourceId,
    type_checking::{FinalTypeAdmissionInternalError, TypeEnvironment},
};

use super::{
    CheckedProducts, CheckedUnit, ProjectEntryError, SingleEntryError, UnitBuildError,
    check_single_unit_frontend, check_unit_frontend, codegen_error, function_with_body,
};

/// Runs single-unit frontend analysis, resolves each `(koven_fn, c_export_name)` pair
/// to a unique top-level function declaration with a body in `source`, and emits a PIC library `.o`.
pub(crate) fn emit_c_library_object(
    snapshot: &UnitNameSnapshot,
    type_environment: &TypeEnvironment,
    source: SourceId,
    exports: &[(String, String)],
    object: &Path,
) -> Result<CLibraryExportPlan, UnitBuildError> {
    let checked = check_single_unit_frontend(snapshot, type_environment, source)?;
    let index = checked.names.names().index();
    let inputs = snapshot.inputs();
    let source_unit = index
        .source_units()
        .iter()
        .find(|unit| unit.source_id() == source)
        .ok_or(UnitBuildError::MissingSingleSource)?
        .id();

    let mut bindings = Vec::with_capacity(exports.len());
    for (koven_name, export_name) in exports {
        let mut candidates = Vec::new();
        for declaration in index.declarations() {
            if declaration.source_unit() == source_unit
                && declaration.kind() == SymbolKind::Function
                && declaration.name() == koven_name.as_str()
                && function_with_body(
                    &inputs,
                    declaration.source_unit().index(),
                    declaration.root(),
                )?
                .is_some()
            {
                candidates.push(declaration.id());
            }
        }
        match candidates.as_slice() {
            [] => {
                return Err(UnitBuildError::SingleEntry(SingleEntryError::Missing(
                    koven_name.clone(),
                )));
            }
            [single] => {
                bindings.push(CExportBinding {
                    declaration: *single,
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

    emit_checked_c_library_object(snapshot, type_environment, &checked, &bindings, object)
}

/// Runs project-unit frontend analysis, resolves each `(qualified_selector, c_export_name)`
/// pair to a unique non-private top-level function with body in `root_sources`, and emits
/// a PIC library `.o`.
pub(crate) fn emit_project_c_library_object(
    snapshot: &UnitNameSnapshot,
    type_environment: &TypeEnvironment,
    root_sources: &[SourceId],
    exports: &[(Vec<String>, String)],
    object: &Path,
) -> Result<CLibraryExportPlan, UnitBuildError> {
    let checked = check_unit_frontend(snapshot, type_environment)?;
    let index = checked.names.names().index();
    let inputs = snapshot.inputs();

    let mut bindings = Vec::with_capacity(exports.len());
    for (selector, export_name) in exports {
        let selector_text = selector.join(".");
        let (name, package_segments) = selector
            .split_last()
            .expect("validated project export selector has at least one segment");
        let mut selected_package = None;
        for package in index.packages() {
            let package_name = package
                .name()
                .ok_or(UnitBuildError::UnresolvedPackageIdentity)?;
            if package_name
                .segments()
                .iter()
                .map(String::as_str)
                .eq(package_segments.iter().map(String::as_str))
            {
                selected_package = Some(package);
            }
        }
        let Some(package) = selected_package else {
            return Err(UnitBuildError::ProjectEntry(ProjectEntryError::Missing(
                selector_text,
            )));
        };
        let candidates = index
            .declarations()
            .iter()
            .filter(|declaration| {
                declaration.package() == package.id()
                    && declaration.name() == name
                    && root_sources.contains(
                        &index.source_units()[declaration.source_unit().index()].source_id(),
                    )
            })
            .collect::<Vec<_>>();
        if candidates.is_empty() {
            return Err(UnitBuildError::ProjectEntry(ProjectEntryError::Missing(
                selector_text,
            )));
        }
        let visible = candidates
            .into_iter()
            .filter(|declaration| declaration.visibility() != DeclarationVisibility::Private)
            .collect::<Vec<_>>();
        if visible.is_empty() {
            return Err(UnitBuildError::ProjectEntry(
                ProjectEntryError::Inaccessible(selector_text),
            ));
        }
        let mut valid = Vec::new();
        for declaration in visible {
            if declaration.kind() == SymbolKind::Function
                && function_with_body(
                    &inputs,
                    declaration.source_unit().index(),
                    declaration.root(),
                )?
                .is_some()
            {
                valid.push(declaration.id());
            }
        }
        match valid.as_slice() {
            [] => {
                return Err(UnitBuildError::ProjectEntry(ProjectEntryError::Missing(
                    selector_text,
                )));
            }
            [single] => {
                bindings.push(CExportBinding {
                    declaration: *single,
                    export_name: export_name.clone(),
                });
            }
            many => {
                return Err(UnitBuildError::ProjectEntry(ProjectEntryError::Ambiguous {
                    selector: selector_text,
                    count: many.len(),
                }));
            }
        }
    }

    emit_checked_c_library_object(snapshot, type_environment, &checked, &bindings, object)
}

fn emit_checked_c_library_object(
    snapshot: &UnitNameSnapshot,
    type_environment: &TypeEnvironment,
    checked: &CheckedUnit<'_>,
    bindings: &[CExportBinding],
    object: &Path,
) -> Result<CLibraryExportPlan, UnitBuildError> {
    let sources = snapshot.sources();
    let inputs = snapshot.inputs();
    let names = checked.names;
    let source_units = names.names().index().source_units();
    match &checked.products {
        CheckedProducts::Basic {
            final_types,
            typed,
            owned,
        } => {
            if !final_types.is_same_analysis(typed.types()) {
                return Err(UnitBuildError::TypeAdmission(
                    FinalTypeAdmissionInternalError::MismatchedAnalysisIdentity,
                ));
            }
            let unit = owned_compilation_unit_view(
                sources,
                &inputs,
                names,
                type_environment,
                typed,
                owned,
            )
            .map_err(|err| codegen_error(sources, source_units, NativeObjectError::from(err)))?;
            let unit = unit.with_final_types(final_types).map_err(|err| {
                codegen_error(sources, source_units, NativeObjectError::from(err))
            })?;
            emit_native_c_library_object(&unit, bindings, object)
                .map_err(|err| codegen_error(sources, source_units, err))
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
            .map_err(|err| codegen_error(sources, source_units, NativeObjectError::from(err)))?;
            emit_native_const_c_library_object(&unit, bindings, object)
                .map_err(|err| codegen_error(sources, source_units, err))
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
