//! 含常量声明的单元：专用类型 gate 与所有权检查。
use lang_frontend::ownership_checking::{
    check_compilation_unit_constant_conditional_ownership,
    check_compilation_unit_constant_ownership,
};

use super::{
    CheckedProducts, CheckedUnit, CompilationUnitTypes, SourceMap, SourceUnitInput,
    TypeEnvironment, UnitBuildError, ValidatedCompilationUnitNames, frontend_diagnostics,
};

// Keep the constant-only alternatives off the ordinary admission path.
#[inline(never)]
pub(super) fn check_constant_typed_unit<'a>(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &'a ValidatedCompilationUnitNames,
    type_environment: &TypeEnvironment,
    typed: CompilationUnitTypes,
) -> Result<CheckedUnit<'a>, UnitBuildError> {
    // 基础 capability 拒绝常量；交给 frontend 专用 gate，不从 AST 猜测能力。
    let typed = match typed.validate_constants() {
        Ok(typed) => typed,
        Err(typed) => {
            return Err(frontend_diagnostics(
                sources,
                names.names().index().source_units(),
                typed.diagnostics(),
            )?);
        }
    };
    let owned =
        check_compilation_unit_constant_ownership(sources, inputs, names, type_environment, &typed)
            .map_err(UnitBuildError::Ownership)?;
    if !owned.ownership().diagnostics().is_empty() {
        return Err(frontend_diagnostics(
            sources,
            names.names().index().source_units(),
            owned.ownership().diagnostics(),
        )?);
    }
    let owned = match owned.validate() {
        Ok(owned) => owned,
        Err(owned) => check_compilation_unit_constant_conditional_ownership(
            sources,
            inputs,
            names,
            type_environment,
            &typed,
            &owned,
        )
        .map_err(UnitBuildError::Ownership)?
        .ok_or(UnitBuildError::IncompleteOwnership)?,
    };
    Ok(CheckedUnit {
        names,
        products: CheckedProducts::Constant { typed, owned },
    })
}
