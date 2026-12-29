//! Singleton production adapter and private experimental common-root test entry.
use super::*;

/// 共享 lowering 只读取本轮事实；调用方必须先验证完整分析身份链。
pub(in crate::ssa) fn lower_unit_from_facts(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    constant_owned: Option<&ConstEnabledOwnedUnit>,
    entry: DeclarationId,
) -> Result<(Program, FunctionId), LoweringError> {
    lower_unit_impl(
        (sources, inputs),
        names,
        typed,
        owned,
        constant_owned,
        entry,
        #[cfg(test)]
        None,
    )
}

// Refuse an escaped private prepared view before emitting or planning any
// root, even when the selected entry would never reach its prepared caller.
#[cfg(feature = "e2-two-source-test-support")]
pub(super) fn require_live_factory_scope(
    view: &lang_frontend::ownership_checking::PreparedResourceRefineView<'_, '_>,
) -> Result<(), LoweringError> {
    if view
        .callers()
        .values()
        .any(|proof| proof.private_factory_acquisition().is_none())
    {
        return Err(LoweringError {
            kind: LoweringErrorKind::InvalidModel,
            span: None,
        });
    }
    Ok(())
}

pub(super) fn lower_unit_impl(
    source_inputs: (&SourceMap, &[SourceUnitInput<'_>]),
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    constant_owned: Option<&ConstEnabledOwnedUnit>,
    entry: DeclarationId,
    #[cfg(test)] capture: Option<&mut pr120_verifier_diagnostics::Capture>,
) -> Result<(Program, FunctionId), LoweringError> {
    let (program, roots) = super::lower_unit_roots_impl(
        source_inputs,
        names,
        typed,
        owned,
        constant_owned,
        (&[entry], false),
        #[cfg(test)]
        capture,
    )?;
    let id = roots.get(&entry).copied().ok_or(LoweringError {
        kind: LoweringErrorKind::MissingFact,
        span: None,
    })?;
    Ok((program, id))
}

pub(in crate::ssa::unit_lower) fn lower_process_display(
    source_inputs: (&SourceMap, &[SourceUnitInput<'_>]),
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    constant_owned: Option<&ConstEnabledOwnedUnit>,
    entry: DeclarationId,
    display: &ResolvedUnitCallInstance,
) -> Result<(Program, FunctionId, FunctionId), LoweringError> {
    let (program, roots, formatter) = super::lower_unit_roots_with_display(
        source_inputs,
        names,
        typed,
        owned,
        constant_owned,
        ((&[entry], false), Some(display)),
        None,
        None,
        None,
        None,
        #[cfg(test)]
        None,
        None,
        #[cfg(test)]
        None,
    )?;
    let missing = || LoweringError {
        kind: LoweringErrorKind::MissingFact,
        span: None,
    };
    let entry = roots.get(&entry).copied().ok_or_else(missing)?;
    let formatter = formatter.ok_or_else(missing)?;
    Ok((program, entry, formatter))
}

#[cfg(test)]
pub(in crate::ssa) fn lower_roots(
    view: &lang_frontend::ownership_checking::OwnedCompilationUnitView<'_, '_>,
    roots: &[DeclarationId],
) -> Result<(Program, BTreeMap<DeclarationId, FunctionId>), LoweringError> {
    super::lower_unit_roots_impl(
        (view.sources(), view.inputs()),
        view.names(),
        view.types(),
        view.ownership(),
        None,
        (roots, true),
        None,
    )
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod publication_tests;
