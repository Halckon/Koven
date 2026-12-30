//! 普通 validated unit 的封闭借用交接；不存储第二份 index 或重新决定语义。

use std::fmt;

use crate::{
    name_resolution::{SourceUnitInput, ValidatedCompilationUnitNames, index_compilation_unit},
    source::SourceMap,
    type_checking::{
        CompilationUnitSignatures, CompilationUnitTypes, TypeEnvironment, UnitFinalTypeReceipt,
        ValidatedCompilationUnitTypes,
    },
};

use super::{CompilationUnitOwnership, ValidatedCompilationUnitOwnership};
mod guarded;
pub(super) mod guarded_third;

/// 已核对完整来源身份链的普通 owned compilation unit 只读借用。
///
/// 调用方继续拥有源码、AST、临时 inputs 和全部阶段产物；view 不能比其中任一借用存活更久。
/// 字段不公开，只有 [`owned_compilation_unit_view`] 能构造；常量与 recovery 产物不接受此交接。
pub struct OwnedCompilationUnitView<'view, 'parsed: 'view> {
    sources: &'view SourceMap,
    inputs: &'view [SourceUnitInput<'parsed>],
    names: &'view ValidatedCompilationUnitNames,
    _environment: &'view TypeEnvironment,
    typed: &'view ValidatedCompilationUnitTypes,
    owned: &'view ValidatedCompilationUnitOwnership,
    final_types: Option<&'view UnitFinalTypeReceipt>,
}

impl<'view, 'parsed: 'view> OwnedCompilationUnitView<'view, 'parsed> {
    /// 返回被借用的源码集合。
    #[must_use]
    pub const fn sources(&self) -> &'view SourceMap {
        self.sources
    }

    /// 返回调用方的源码输入切片；不复制 AST。
    #[must_use]
    pub const fn inputs(&self) -> &'view [SourceUnitInput<'parsed>] {
        self.inputs
    }

    /// 返回已决定的名称身份和规范 index。
    #[must_use]
    pub const fn names(&self) -> &'view ValidatedCompilationUnitNames {
        self.names
    }

    /// 返回已决定的类型和调用事实。
    #[must_use]
    pub const fn types(&self) -> &'view CompilationUnitTypes {
        self.typed.types()
    }

    /// Carry an already completed type receipt into the ordinary native route.
    pub fn with_final_types(
        mut self,
        final_types: &'view UnitFinalTypeReceipt,
    ) -> Result<Self, OwnedCompilationUnitViewError> {
        if !final_types.is_same_analysis(self.types()) {
            return Err(OwnedCompilationUnitViewError::MismatchedAnalysis);
        }
        self.final_types = Some(final_types);
        Ok(self)
    }

    /// Whether the ordinary handoff carries the final type receipt for this
    /// same validated analysis; raw/prepared/constant paths cannot supply it.
    #[must_use]
    pub fn has_final_type_receipt(&self) -> bool {
        self.final_types
            .is_some_and(|receipt| receipt.is_same_analysis(self.types()))
    }

    /// Only a validated Unit can supply this bounded native lowering input.
    pub fn indexed_local_lowering(
        &self,
    ) -> Result<
        Option<(
            &'view ValidatedCompilationUnitOwnership,
            &'view UnitFinalTypeReceipt,
        )>,
        OwnedCompilationUnitViewError,
    > {
        if !self.owned.has_checked_indexed_local_pair() {
            return Ok(None);
        }
        let final_types = self
            .final_types
            .ok_or(OwnedCompilationUnitViewError::MismatchedAnalysis)?;
        if self
            .owned
            .checked_indexed_local_pair(self.types(), final_types)
            .is_none()
        {
            return Err(OwnedCompilationUnitViewError::MismatchedAnalysis);
        }
        Ok(Some((self.owned, final_types)))
    }

    /// 返回已发布的所有权事实。
    #[must_use]
    pub const fn ownership(&self) -> &'view CompilationUnitOwnership {
        self.owned.ownership()
    }
}

/// 普通或常量专用 owned-unit 交接的来源或分析身份错误。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnedCompilationUnitViewError {
    /// 源码与 inputs 不能建立合法的 compilation-unit index。
    MismatchedSource,
    /// 合法 inputs 与名称、环境、类型或所有权产物的身份不匹配。
    MismatchedAnalysis,
}

impl fmt::Display for OwnedCompilationUnitViewError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::MismatchedSource => "owned compilation-unit view has mismatched source inputs",
            Self::MismatchedAnalysis => {
                "owned compilation-unit view has mismatched analysis identity"
            }
        })
    }
}

impl std::error::Error for OwnedCompilationUnitViewError {}

/// 以一次 index 重建核对普通 unit 的完整来源身份链，并封闭为只读借用。
///
/// 顺序为 source/input index、names index、签名保存的 inputs/names/environment 身份，最后核对
/// ownership 的 typed-body owner；合法 clone 与同 typed 的重新 ownership 检查保留兼容性。
pub fn owned_compilation_unit_view<'view, 'parsed: 'view>(
    sources: &'view SourceMap,
    inputs: &'view [SourceUnitInput<'parsed>],
    names: &'view ValidatedCompilationUnitNames,
    environment: &'view TypeEnvironment,
    typed: &'view ValidatedCompilationUnitTypes,
    owned: &'view ValidatedCompilationUnitOwnership,
) -> Result<OwnedCompilationUnitView<'view, 'parsed>, OwnedCompilationUnitViewError> {
    let source_gate = validate_source_analysis(
        sources,
        inputs,
        names,
        environment,
        typed.types().signatures(),
    );
    let ownership_ok = source_gate.is_ok() && owned.ownership().is_compatible_with(typed);
    super::handoff_kernel::validate_owned_handoff_gate(source_gate, ownership_ok)?;
    Ok(OwnedCompilationUnitView {
        sources,
        inputs,
        names,
        _environment: environment,
        typed,
        owned,
        final_types: None,
    })
}

/// Independently sealed intake for the bounded Refine-only resource route.
#[doc(hidden)]
pub struct PreparedResourceRefineView<'v, 'p: 'v> {
    sources: &'v SourceMap,
    inputs: &'v [SourceUnitInput<'p>],
    names: &'v ValidatedCompilationUnitNames,
    typed: &'v ValidatedCompilationUnitTypes,
    owned: &'v super::CompilationUnitOwnership,
    when_resource: Option<&'v super::PreparedWhenResource>,
    nullable_lexical_resource: Option<&'v super::PreparedNullableLexicalResource>,
    callers: std::collections::BTreeMap<
        crate::type_checking::UnitItemId,
        &'v super::PreparedPartialResource,
    >,
}
impl<'v, 'p: 'v> PreparedResourceRefineView<'v, 'p> {
    /// Mutually exclusive with the consuming-call map.
    pub fn when_resource(&self) -> Option<&'v super::PreparedWhenResource> {
        self.when_resource
    }
    /// Sole two-level nullable lexical resource receipt, mutually exclusive with other prepared lanes.
    pub fn nullable_lexical_resource(&self) -> Option<&'v super::PreparedNullableLexicalResource> {
        self.nullable_lexical_resource
    }
    pub fn sources(&self) -> &'v SourceMap {
        self.sources
    }
    pub fn inputs(&self) -> &'v [SourceUnitInput<'p>] {
        self.inputs
    }
    pub fn names(&self) -> &'v ValidatedCompilationUnitNames {
        self.names
    }
    pub fn types(&self) -> &'v crate::type_checking::CompilationUnitTypes {
        self.typed.types()
    }
    pub fn ownership(&self) -> &'v super::CompilationUnitOwnership {
        self.owned
    }
    pub fn callers(
        &self,
    ) -> &std::collections::BTreeMap<
        crate::type_checking::UnitItemId,
        &'v super::PreparedPartialResource,
    > {
        &self.callers
    }
}

/// Never upgrades a raw ownership product into ordinary or constant authority.
#[doc(hidden)]
pub fn prepared_resource_refine_view<'v, 'p: 'v>(
    sources: &'v SourceMap,
    inputs: &'v [SourceUnitInput<'p>],
    names: &'v ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &'v ValidatedCompilationUnitTypes,
    owned: &'v super::CompilationUnitOwnership,
) -> Result<Option<PreparedResourceRefineView<'v, 'p>>, OwnedCompilationUnitViewError> {
    validate_source_analysis(
        sources,
        inputs,
        names,
        environment,
        typed.types().signatures(),
    )?;
    let (callers, when_resource, nullable_lexical_resource) = if let Some(row) =
        owned.checked_nullable_lexical_resource(typed)
    {
        let unit = names
            .names()
            .index()
            .source_units()
            .get(row.callable().source_unit().index());
        let mut declarations = names
            .names()
            .index()
            .declarations()
            .iter()
            .filter(|declaration| {
                declaration.source_unit() == row.callable().source_unit()
                    && declaration.root() == row.callable().item()
                    && declaration.kind() == crate::name_resolution::SymbolKind::Function
            });
        if !unit.is_some_and(|unit| unit.source_id() == row.original().source_id())
            || declarations.next().is_none()
            || declarations.next().is_some()
        {
            return Ok(None);
        }
        (Default::default(), None, Some(row))
    } else if let Some(row) = owned.checked_when_resource(typed) {
        (Default::default(), Some(row), None)
    } else if let Some(callers) = owned.checked_partial_resource_callers(typed) {
        if callers.iter().any(|(&caller, proof)| {
            #[cfg(feature = "e2-two-source-test-support")]
            if !proof.private_factory_matches(inputs, names, typed.types()) {
                return true;
            }
            proof.guarded_complementary().is_some()
                && !guarded::source_matches(inputs, names, typed.types(), owned, caller, proof)
        }) {
            return Ok(None);
        }
        (callers, None, None)
    } else {
        return Ok(None);
    };
    Ok(Some(PreparedResourceRefineView {
        sources,
        inputs,
        names,
        typed,
        owned,
        callers,
        when_resource,
        nullable_lexical_resource,
    }))
}

/// Basic 与 const handoff 共用来源门；不授予任一类型或所有权能力。
/// 保留先验证输入、再比较分析身份的错误仲裁，且只重建一次 index。
pub(super) fn validate_source_analysis(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    signatures: &CompilationUnitSignatures,
) -> Result<(), OwnedCompilationUnitViewError> {
    let Ok(rebuilt) = index_compilation_unit(sources, inputs) else {
        return super::handoff_kernel::validate_source_analysis_gate(false, false, false);
    };
    let index_matches = &rebuilt == names.names().index();
    let signatures_ok =
        index_matches && signatures.is_compatible_with_index(&rebuilt, names, environment);
    super::handoff_kernel::validate_source_analysis_gate(true, index_matches, signatures_ok)
}

/// Staged backend-only capability for normal loop-body ownership cleanup.
#[doc(hidden)]
pub struct PreparedLoopResourceRefineView<'v, 'p: 'v> {
    sources: &'v SourceMap,
    inputs: &'v [SourceUnitInput<'p>],
    names: &'v ValidatedCompilationUnitNames,
    typed: &'v ValidatedCompilationUnitTypes,
    owned: &'v super::CompilationUnitOwnership,
    callers: std::collections::BTreeMap<
        crate::type_checking::UnitItemId,
        &'v super::PreparedLoopResource,
    >,
}
impl<'v, 'p: 'v> PreparedLoopResourceRefineView<'v, 'p> {
    pub fn sources(&self) -> &'v SourceMap {
        self.sources
    }
    pub fn inputs(&self) -> &'v [SourceUnitInput<'p>] {
        self.inputs
    }
    pub fn names(&self) -> &'v ValidatedCompilationUnitNames {
        self.names
    }
    pub fn types(&self) -> &'v crate::type_checking::CompilationUnitTypes {
        self.typed.types()
    }
    pub fn ownership(&self) -> &'v super::CompilationUnitOwnership {
        self.owned
    }
    pub fn callers(
        &self,
    ) -> &std::collections::BTreeMap<
        crate::type_checking::UnitItemId,
        &'v super::PreparedLoopResource,
    > {
        &self.callers
    }
}

#[doc(hidden)]
pub fn prepared_loop_resource_refine_view<'v, 'p: 'v>(
    sources: &'v SourceMap,
    inputs: &'v [SourceUnitInput<'p>],
    names: &'v ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &'v ValidatedCompilationUnitTypes,
    owned: &'v super::CompilationUnitOwnership,
) -> Result<Option<PreparedLoopResourceRefineView<'v, 'p>>, OwnedCompilationUnitViewError> {
    validate_source_analysis(
        sources,
        inputs,
        names,
        environment,
        typed.types().signatures(),
    )?;
    Ok(owned
        .checked_loop_resource_callers(typed, inputs)
        .map(|callers| PreparedLoopResourceRefineView {
            sources,
            inputs,
            names,
            typed,
            owned,
            callers,
        }))
}
