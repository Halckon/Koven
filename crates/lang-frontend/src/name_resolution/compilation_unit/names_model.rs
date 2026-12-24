use std::{collections::BTreeMap, error::Error, fmt};

use crate::{
    diagnostic::{Diagnostic, DiagnosticCodeError, DiagnosticError, Severity},
    name_resolution::{ExternalSymbolId, NameResolution, NameResolutionError, Namespace},
    source::Span,
};

use super::{
    CompilationUnitIndex, CompilationUnitInputError, DeclarationId, PackageId, SourceUnitId,
    UnitDiagnosticOrderError, UnitSymbolId,
};

/// compilation-unit 名称解析入口的内部或输入契约错误。
#[derive(Debug)]
pub enum CompilationUnitNameError {
    /// 输入无法重新建立与 index 相同的规范 compilation unit。
    Input(CompilationUnitInputError),
    /// 调用方传入的 index 与 source inputs 不属于同一分析输入。
    MismatchedIndex,
    /// 单文件名称解析发生内部失败。
    Name(NameResolutionError),
    /// unit 诊断无法建立稳定全序。
    DiagnosticOrder(UnitDiagnosticOrderError),
    /// 生产诊断码目录无效。
    DiagnosticCode(DiagnosticCodeError),
    /// unit 诊断无法由受检模型构造。
    Diagnostic(DiagnosticError),
    /// 宿主授权的内建环境来源不在本 unit 中，或未导出所需名称。
    MissingBuiltinExport(&'static str),
}
impl fmt::Display for CompilationUnitNameError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Input(error) => write!(formatter, "invalid compilation-unit input: {error}"),
            Self::MismatchedIndex => formatter
                .write_str("compilation-unit index does not belong to the supplied source inputs"),
            Self::Name(error) => write!(formatter, "name resolution failed: {error}"),
            Self::DiagnosticOrder(error) => {
                write!(formatter, "unit diagnostic ordering failed: {error}")
            }
            Self::DiagnosticCode(error) => write!(formatter, "invalid diagnostic catalog: {error}"),
            Self::Diagnostic(error) => write!(formatter, "invalid unit diagnostic: {error}"),
            Self::MissingBuiltinExport(name) => write!(
                formatter,
                "authorized built-in source does not provide `{name}` in this compilation unit"
            ),
        }
    }
}
impl Error for CompilationUnitNameError {}
impl From<CompilationUnitInputError> for CompilationUnitNameError {
    fn from(error: CompilationUnitInputError) -> Self {
        Self::Input(error)
    }
}
impl From<NameResolutionError> for CompilationUnitNameError {
    fn from(error: NameResolutionError) -> Self {
        Self::Name(error)
    }
}
impl From<UnitDiagnosticOrderError> for CompilationUnitNameError {
    fn from(error: UnitDiagnosticOrderError) -> Self {
        Self::DiagnosticOrder(error)
    }
}
impl From<DiagnosticCodeError> for CompilationUnitNameError {
    fn from(error: DiagnosticCodeError) -> Self {
        Self::DiagnosticCode(error)
    }
}
impl From<DiagnosticError> for CompilationUnitNameError {
    fn from(error: DiagnosticError) -> Self {
        Self::Diagnostic(error)
    }
}

/// unit reference 的目标；package/source 声明不得伪装成 external symbol。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnitReferenceTarget {
    /// 限定路径中的 package segment。
    Package(PackageId),
    /// 可跨文件引用的唯一顶层声明。
    Declaration(DeclarationId),
    /// 同一 package 内的有序函数 overload set。
    OverloadSet(Vec<DeclarationId>),
    /// 文件局部 symbol。
    Symbol(UnitSymbolId),
    /// 文件局部有序 symbol 集合。
    Symbols(Vec<UnitSymbolId>),
    /// compiler-bound 外部 symbol。
    External(ExternalSymbolId),
    /// compiler-bound 外部函数 overload set。
    ExternalOverloadSet(Vec<ExternalSymbolId>),
    /// 当前 unit 中未解析。
    Unresolved,
    /// 同一顺序作用域稍后出现的 local。
    LaterLocal(Span),
}

/// import、限定路径或普通 Identifier 的 unit-global reference fact。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitNameReference {
    source_unit: SourceUnitId,
    span: Span,
    namespace: Option<Namespace>,
    target: UnitReferenceTarget,
}
impl UnitNameReference {
    pub(super) fn new(
        source_unit: SourceUnitId,
        span: Span,
        namespace: Option<Namespace>,
        target: UnitReferenceTarget,
    ) -> Self {
        Self {
            source_unit,
            span,
            namespace,
            target,
        }
    }
    /// 返回引用所属 source unit。
    #[must_use]
    pub const fn source_unit(&self) -> SourceUnitId {
        self.source_unit
    }
    /// 返回真实 Identifier Span。
    #[must_use]
    pub const fn span(&self) -> Span {
        self.span
    }
    /// 返回查询命名空间；package segment 为 `None`。
    #[must_use]
    pub const fn namespace(&self) -> Option<Namespace> {
        self.namespace
    }
    /// 返回 unit-global 目标。
    #[must_use]
    pub const fn target(&self) -> &UnitReferenceTarget {
        &self.target
    }
}

/// `receiver.name` 成员名处可见的扩展声明，尚未按 receiver 类型筛选。
///
/// 它不是已解析引用；最终选择哪个扩展以类型阶段发布的调用描述符为准。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitExtensionLookup {
    source_unit: SourceUnitId,
    span: Span,
    explicit: Vec<DeclarationId>,
    wildcard: Vec<DeclarationId>,
}
impl UnitExtensionLookup {
    pub(super) const fn new(
        source_unit: SourceUnitId,
        span: Span,
        explicit: Vec<DeclarationId>,
        wildcard: Vec<DeclarationId>,
    ) -> Self {
        Self {
            source_unit,
            span,
            explicit,
            wildcard,
        }
    }
    /// 返回成员名所属 source unit。
    #[must_use]
    pub const fn source_unit(&self) -> SourceUnitId {
        self.source_unit
    }
    /// 返回成员名 Identifier Span。
    #[must_use]
    pub const fn span(&self) -> Span {
        self.span
    }
    /// 返回同 package 或 exact import 可见的扩展。
    #[must_use]
    pub fn explicit(&self) -> &[DeclarationId] {
        &self.explicit
    }
    /// 返回 wildcard import 可见的扩展；仅当 [`Self::explicit`] 无 receiver 匹配者时参与选择。
    #[must_use]
    pub fn wildcard(&self) -> &[DeclarationId] {
        &self.wildcard
    }
    /// 按查找优先级返回两层候选。
    pub(crate) fn tiers(&self) -> [&[DeclarationId]; 2] {
        [&self.explicit, &self.wildcard]
    }
}

/// 一个 source unit 的文件局部名称产物。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceUnitNames {
    source_unit: SourceUnitId,
    resolution: NameResolution,
}
impl SourceUnitNames {
    pub(super) const fn new(source_unit: SourceUnitId, resolution: NameResolution) -> Self {
        Self {
            source_unit,
            resolution,
        }
    }
    /// 返回 source-unit identity。
    #[must_use]
    pub const fn source_unit(&self) -> SourceUnitId {
        self.source_unit
    }
    /// 返回保留旧 `ReferenceTarget` 语义的文件局部产物。
    #[must_use]
    pub const fn resolution(&self) -> &NameResolution {
        &self.resolution
    }
}

/// SPEC-0025 的 recovery 名称产物。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompilationUnitNames {
    index: CompilationUnitIndex,
    source_units: Vec<SourceUnitNames>,
    declaration_symbols: BTreeMap<DeclarationId, UnitSymbolId>,
    references: Vec<UnitNameReference>,
    extension_lookups: BTreeMap<(SourceUnitId, usize, usize), UnitExtensionLookup>,
    builtin_result: Option<DeclarationId>,
    builtin_display: Option<DeclarationId>,
    builtin_pair: Option<DeclarationId>,
    diagnostics: Vec<Diagnostic>,
}
impl CompilationUnitNames {
    pub(super) fn new(
        index: CompilationUnitIndex,
        source_units: Vec<SourceUnitNames>,
        declaration_symbols: BTreeMap<DeclarationId, UnitSymbolId>,
        references: Vec<UnitNameReference>,
        diagnostics: Vec<Diagnostic>,
    ) -> Self {
        Self {
            index,
            source_units,
            declaration_symbols,
            references,
            extension_lookups: BTreeMap::new(),
            builtin_result: None,
            builtin_display: None,
            builtin_pair: None,
            diagnostics,
        }
    }
    pub(super) fn with_builtins(
        mut self,
        result: Option<DeclarationId>,
        display: Option<DeclarationId>,
        pair: Option<DeclarationId>,
    ) -> Self {
        self.builtin_result = result;
        self.builtin_display = display;
        self.builtin_pair = pair;
        self
    }
    /// 返回宿主授权标准源中的内建 `Result` 声明；未授权内建环境时为 `None`。
    #[must_use]
    pub const fn builtin_result_declaration(&self) -> Option<DeclarationId> {
        self.builtin_result
    }
    pub(crate) const fn builtin_pair_declaration(&self) -> Option<DeclarationId> {
        self.builtin_pair
    }

    pub(crate) const fn builtin_display_declaration(&self) -> Option<DeclarationId> {
        self.builtin_display
    }

    /// Returns the authorized Display source, which has no user document URI.
    #[must_use]
    pub fn builtin_display_source(&self) -> Option<crate::source::SourceId> {
        self.index
            .declarations()
            .get(self.builtin_display?.index())
            .map(|declaration| declaration.name_span().source_id())
    }
    pub(super) fn with_extension_lookups(mut self, lookups: Vec<UnitExtensionLookup>) -> Self {
        self.extension_lookups = lookups
            .into_iter()
            .map(|lookup| {
                let span = lookup.span();
                ((lookup.source_unit(), span.start(), span.end()), lookup)
            })
            .collect();
        self
    }
    /// 按源码顺序返回全部有可见扩展候选的成员名。
    pub fn extension_lookups(&self) -> impl Iterator<Item = &UnitExtensionLookup> {
        self.extension_lookups.values()
    }
    pub(crate) fn extension_lookup(
        &self,
        source: SourceUnitId,
        name: Span,
    ) -> Option<&UnitExtensionLookup> {
        self.extension_lookups
            .get(&(source, name.start(), name.end()))
            .filter(|lookup| lookup.span() == name)
    }

    /// 返回共同拥有的 package/source/declaration index。
    #[must_use]
    pub const fn index(&self) -> &CompilationUnitIndex {
        &self.index
    }
    /// 返回 SourceUnitId 顺序的文件局部产物。
    #[must_use]
    pub fn source_units(&self) -> &[SourceUnitNames] {
        &self.source_units
    }
    /// 返回规范 declaration identity 到真实文件局部 symbol identity 的完整映射。
    #[must_use]
    pub const fn declaration_symbols(&self) -> &BTreeMap<DeclarationId, UnitSymbolId> {
        &self.declaration_symbols
    }
    /// 查询一个顶层声明对应的真实文件局部 symbol identity。
    #[must_use]
    pub fn declaration_symbol(&self, declaration: DeclarationId) -> Option<UnitSymbolId> {
        self.declaration_symbols.get(&declaration).copied()
    }
    /// 按与引用表排序一致的 `(source_unit key, span.start, span.end)` 键二分返回该位置的引用切片。
    #[must_use]
    pub fn references_at(&self, source: SourceUnitId, span: Span) -> &[UnitNameReference] {
        let Some(unit) = self.index.source_units().get(source.index()) else {
            return &[];
        };
        let target_key = (unit.key(), span.start(), span.end());
        let start = self.references.partition_point(|reference| {
            let ref_unit = &self.index.source_units()[reference.source_unit().index()];
            (
                ref_unit.key(),
                reference.span().start(),
                reference.span().end(),
            ) < target_key
        });
        let end = start
            + self.references[start..].partition_point(|reference| {
                let ref_unit = &self.index.source_units()[reference.source_unit().index()];
                (
                    ref_unit.key(),
                    reference.span().start(),
                    reference.span().end(),
                ) <= target_key
            });
        &self.references[start..end]
    }
    /// 返回稳定 source/Span 顺序的 unit reference facts。
    #[must_use]
    pub fn references(&self) -> &[UnitNameReference] {
        &self.references
    }
    /// 返回聚合后的稳定 unit 诊断。
    #[must_use]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }
    /// 共享真实 parser/index/name/import 资格；不以产物 owner 身份替代此判据。
    pub(crate) fn is_valid(&self) -> bool {
        self.index
            .packages()
            .iter()
            .all(|package| package.name().is_some())
            && !self
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.severity() == Severity::Error)
    }

    /// 只在全部 parser/index/name/import 诊断无 error 时发布 validated view。
    pub fn validate(self) -> Result<ValidatedCompilationUnitNames, Box<Self>> {
        if self.is_valid() {
            Ok(ValidatedCompilationUnitNames(self))
        } else {
            Err(Box::new(self))
        }
    }
}

/// 不可伪造的无错误 compilation-unit 名称产物。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidatedCompilationUnitNames(CompilationUnitNames);
impl ValidatedCompilationUnitNames {
    /// 返回只读 recovery product。
    #[must_use]
    pub const fn names(&self) -> &CompilationUnitNames {
        &self.0
    }
    /// 解包为 recovery product。
    #[must_use]
    pub fn into_names(self) -> CompilationUnitNames {
        self.0
    }
    /// 返回内建 `Result` 声明，供 postfix `?` 等后续阶段按身份而非拼写识别。
    #[must_use]
    pub const fn builtin_result_declaration(&self) -> Option<DeclarationId> {
        self.0.builtin_result
    }
}
