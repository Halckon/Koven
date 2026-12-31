use crate::{
    name_resolution::{SourceUnitInput, ValidatedCompilationUnitNames},
    ownership_checking::{
        CompilationUnitOwnership, MixedLoopCleanupProof, OwnershipCheckingError,
        check_compilation_unit_ownership, prepare_final_unit,
    },
    source::{SourceId, SourceMap},
    type_checking::{
        CompilationUnitTypes, TypeEnvironment, UnitFinalTypeReceipt, ValidatedCompilationUnitTypes,
    },
};

/// 基础类型能力验证后的分流结果；按值拥有事实，不借用输入或证明额外身份。
///
/// 成功分支保存 validated typed 与原始 ownership（可含诊断或 deferred）；
/// NotBasic 分支原样保存 validation 返回的 boxed typed recovery，不尝试常量能力。
pub struct BasicOwnershipOutcome {
    result: Result<
        (ValidatedCompilationUnitTypes, CompilationUnitOwnership),
        Box<CompilationUnitTypes>,
    >,
}

impl BasicOwnershipOutcome {
    /// 取回按值阶段产物；Err 仅表示 NotBasic 分流，不是 ownership 内部错误。
    pub fn into_result(
        self,
    ) -> Result<(ValidatedCompilationUnitTypes, CompilationUnitOwnership), Box<CompilationUnitTypes>>
    {
        self.result
    }
}

/// 只推进 typed 基础能力验证与普通 ownership，不执行宿主诊断 gate 或 const fallback。
///
/// 必须先消费 typed validation：NotBasic 不核验其他输入的身份，直接交回原 Box；
/// basic 成功后由原 checker 核验输入身份并产生 raw ownership。外层 Err 保留其内部错误。
/// 调用方自行聚合诊断、选择 const、验证 ownership 或选择 entry；本函数不复制 typed。
pub fn analyze_basic_unit_ownership(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    typed: CompilationUnitTypes,
) -> Result<BasicOwnershipOutcome, OwnershipCheckingError> {
    let result =
        super::unit_recovery_kernel::dispatch_basic_ownership_by(typed.validate(), |typed| {
            check_compilation_unit_ownership(sources, inputs, names, environment, typed)
        })?;
    Ok(BasicOwnershipOutcome { result })
}

/// Final-typed native preparation performs one ownership pass. Only an exact
/// deferred mixed loop may produce the optional scoped proof. This is not a
/// substitute for ordinary ownership admission or root reachability checks.
#[doc(hidden)]
pub fn analyze_final_basic_unit_ownership(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    typed: CompilationUnitTypes,
    final_types: &UnitFinalTypeReceipt,
) -> Result<(BasicOwnershipOutcome, Option<MixedLoopCleanupProof>), OwnershipCheckingError> {
    analyze_final_basic_unit_ownership_with_factory_sources(
        sources,
        inputs,
        names,
        environment,
        typed,
        final_types,
        None,
    )
}

/// A host-issued pair and registered standard source set; only this final
/// preparation path may nominate the exact CF-X03 production resource receipt.
/// Raw or ordinary ownership validation remains unchanged.
#[doc(hidden)]
pub fn analyze_final_basic_unit_ownership_with_factory_sources(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    typed: CompilationUnitTypes,
    final_types: &UnitFinalTypeReceipt,
    factory_sources: Option<([SourceId; 2], &[SourceId])>,
) -> Result<(BasicOwnershipOutcome, Option<MixedLoopCleanupProof>), OwnershipCheckingError> {
    let factory_pair = factory_sources.and_then(|(pair, standard)| {
        use std::collections::HashSet;
        if pair[0] == pair[1] || inputs.len() != 2 + standard.len() {
            return None;
        }
        let expected = pair
            .into_iter()
            .chain(standard.iter().copied())
            .collect::<HashSet<_>>();
        let actual = inputs
            .iter()
            .map(|input| input.source_id())
            .collect::<HashSet<_>>();
        let index = names.names().index();
        if expected.len() != inputs.len()
            || expected != actual
            || index.source_units().len() != inputs.len()
            || !pair.iter().all(|id| {
                inputs
                    .iter()
                    .any(|input| input.source_id() == *id && input.root_identity().is_some())
                    && index
                        .source_units()
                        .iter()
                        .any(|unit| unit.source_id() == *id && unit.project_name().is_none())
            })
        {
            return None;
        }
        Some(pair)
    });

    let staged =
        super::unit_recovery_kernel::dispatch_basic_ownership_by(typed.validate(), |typed| {
            prepare_final_unit(
                sources,
                inputs,
                names,
                environment,
                typed,
                final_types,
                (true, factory_pair),
            )
        })?;
    Ok(match staged {
        Ok((typed, (owned, proof))) => (
            BasicOwnershipOutcome {
                result: Ok((typed, owned)),
            },
            proof,
        ),
        Err(typed) => (BasicOwnershipOutcome { result: Err(typed) }, None),
    })
}
