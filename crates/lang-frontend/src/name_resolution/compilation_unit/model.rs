use std::collections::BTreeSet;

use crate::{
    ast::ItemId,
    diagnostic::{Diagnostic, Severity},
    name_resolution::{Namespace, SymbolId, SymbolKind},
    parser::ParsedFile,
    source::{SourceId, Span},
};

macro_rules! define_unit_id {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub(super) usize);
        impl $name {
            /// 返回本次 compilation-unit 索引内的规范下标。
            #[must_use]
            pub const fn index(self) -> usize {
                self.0
            }
        }
    };
}

define_unit_id!(PackageId, "package 在单次 compilation-unit 索引中的身份。");
define_unit_id!(SourceUnitId, "源码单元在规范排序后的身份。");
define_unit_id!(DeclarationId, "可作为跨文件引用目标的顶层声明身份。");

/// compilation unit 中一个文件局部 symbol 的稳定身份。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UnitSymbolId {
    source_unit: SourceUnitId,
    symbol: SymbolId,
}
impl UnitSymbolId {
    /// 构造带 source-unit 限定的 symbol identity。
    #[must_use]
    pub const fn new(source_unit: SourceUnitId, symbol: SymbolId) -> Self {
        Self {
            source_unit,
            symbol,
        }
    }
    /// 返回 symbol 所属 source unit。
    #[must_use]
    pub const fn source_unit(self) -> SourceUnitId {
        self.source_unit
    }
    /// 返回所属文件内的 symbol identity。
    #[must_use]
    pub const fn symbol(self) -> SymbolId {
        self.symbol
    }
}

/// 调用方提供的稳定、不透明 source-root 身份。
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SourceRootIdentity {
    project: Option<String>,
    root: String,
}
impl SourceRootIdentity {
    /// 保存调用方提供的不透明稳定 identity。
    #[must_use]
    pub fn new(identity: impl Into<String>) -> Self {
        Self {
            project: None,
            root: identity.into(),
        }
    }
    /// 返回未经展示路径改写的 identity。
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.root
    }
    pub(super) fn project_name(&self) -> Option<&str> {
        self.project.as_deref()
    }
    pub(super) fn in_project(mut self, project: Option<&str>) -> Self {
        self.project = project.map(str::to_owned);
        self
    }
}

/// 已验证的 root-relative UTF-8 逻辑路径。
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LogicalSourcePath(String);
impl LogicalSourcePath {
    pub(super) fn from_validated(path: String) -> Self {
        Self(path)
    }
    /// 返回使用 `/` 分隔的规范相对路径。
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
    pub(super) fn package_segments(&self) -> impl Iterator<Item = &str> {
        self.0
            .rsplit_once('/')
            .map_or("", |(parent, _)| parent)
            .split('/')
            .filter(|segment| !segment.is_empty())
    }
}

/// compilation-unit 输入中的稳定源码键；内存文档不声称 root-relative 路径。
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SourceUnitKey {
    /// 调用方显式提供并已验证的 root 与逻辑路径。
    Rooted {
        /// 不透明 root identity。
        root: SourceRootIdentity,
        /// root 内规范逻辑路径。
        logical_path: LogicalSourcePath,
    },
    /// 独立单文档 unit 内唯一的不透明源码键；真实来源另由 SourceId 保留。
    MemoryDocument,
}
impl SourceUnitKey {
    pub(super) const fn new(root: SourceRootIdentity, logical_path: LogicalSourcePath) -> Self {
        Self::Rooted { root, logical_path }
    }
    /// 仅 rooted 输入有 source root identity。
    #[must_use]
    pub const fn root(&self) -> Option<&SourceRootIdentity> {
        match self {
            Self::Rooted { root, .. } => Some(root),
            Self::MemoryDocument => None,
        }
    }
    /// 仅 rooted 输入有 root 内逻辑路径。
    #[must_use]
    pub const fn logical_path(&self) -> Option<&LogicalSourcePath> {
        match self {
            Self::Rooted { logical_path, .. } => Some(logical_path),
            Self::MemoryDocument => None,
        }
    }
}

/// 尚未验证的 source key 借用；排序保留 rooted 输入原 root/path 顺序。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SourceUnitInputKey<'input> {
    /// 显式 root-relative 输入，不在此构造器预先校验路径。
    Rooted {
        /// 可选的宿主项目身份，与 root 字符串独立排序。
        project: Option<&'input str>,
        /// 调用方的不透明 root identity。
        root_identity: &'input str,
        /// 调用方的原逻辑路径。
        logical_path: &'input str,
    },
    /// 只可用于恰含一份 selected source 的独立内存文档 unit。
    MemoryDocument,
}

/// 一份尚未规范排序的源码单元输入。
#[derive(Clone, Copy, Debug)]
pub struct SourceUnitInput<'parsed> {
    key: SourceUnitInputKey<'parsed>,
    source_id: SourceId,
    parsed: &'parsed ParsedFile,
    embedded_support: bool,
    direct_dependencies: Option<&'parsed BTreeSet<String>>,
}
impl<'parsed> SourceUnitInput<'parsed> {
    /// 构造显式 rooted 输入；全部不变量由索引入口统一校验。
    #[must_use]
    pub const fn new(
        root_identity: &'parsed str,
        logical_path: &'parsed str,
        source_id: SourceId,
        parsed: &'parsed ParsedFile,
    ) -> Self {
        Self {
            key: SourceUnitInputKey::Rooted {
                project: None,
                root_identity,
                logical_path,
            },
            source_id,
            parsed,
            embedded_support: false,
            direct_dependencies: None,
        }
    }
    /// 构造独立内存文档输入；不从 URI 或 package 推导路径。
    #[must_use]
    pub const fn memory_document(source_id: SourceId, parsed: &'parsed ParsedFile) -> Self {
        Self {
            key: SourceUnitInputKey::MemoryDocument,
            source_id,
            parsed,
            embedded_support: false,
            direct_dependencies: None,
        }
    }
    /// 标注宿主已解析的项目身份与直接依赖。编译器不解析宿主文件系统。
    #[must_use]
    pub fn with_project(
        mut self,
        owner: &'parsed str,
        dependencies: &'parsed BTreeSet<String>,
    ) -> Self {
        if let SourceUnitInputKey::Rooted { project, .. } = &mut self.key {
            *project = Some(owner);
            self.direct_dependencies = Some(dependencies);
        }
        self
    }
    pub(super) const fn direct_dependencies(self) -> Option<&'parsed BTreeSet<String>> {
        self.direct_dependencies
    }
    pub(crate) const fn with_embedded_support(mut self) -> Self {
        self.embedded_support = true;
        self
    }

    pub(super) const fn is_embedded_support(self) -> bool {
        self.embedded_support
    }
    /// 返回未经路径验证、保留输入种类的只读 key。
    #[must_use]
    pub const fn key(self) -> SourceUnitInputKey<'parsed> {
        self.key
    }
    /// 仅 rooted 输入有调用方提供的 root identity。
    #[must_use]
    pub const fn root_identity(self) -> Option<&'parsed str> {
        match self.key {
            SourceUnitInputKey::Rooted { root_identity, .. } => Some(root_identity),
            SourceUnitInputKey::MemoryDocument => None,
        }
    }
    /// 仅 rooted 输入有调用方提供的 root 内逻辑路径。
    #[must_use]
    pub const fn logical_path(self) -> Option<&'parsed str> {
        match self.key {
            SourceUnitInputKey::Rooted { logical_path, .. } => Some(logical_path),
            SourceUnitInputKey::MemoryDocument => None,
        }
    }
    /// 返回输入源码在共同 SourceMap 中的身份。
    #[must_use]
    pub const fn source_id(self) -> SourceId {
        self.source_id
    }
    /// 返回该源码的解析产物。
    #[must_use]
    pub const fn parsed(self) -> &'parsed ParsedFile {
        self.parsed
    }
}

/// 结构化 package identity；空 segment 序列表示默认 package。
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PackageName(Vec<String>);
impl PackageName {
    pub(super) fn new(segments: Vec<String>) -> Self {
        Self(segments)
    }
    /// 返回源码顺序的 package segment。
    #[must_use]
    pub fn segments(&self) -> &[String] {
        &self.0
    }
    /// 返回该名称是否表示默认 package。
    #[must_use]
    pub fn is_default(&self) -> bool {
        self.0.is_empty()
    }
}

/// 完整 package 名称，或只属于原 source key 的未完成文件头恢复身份。
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PackageIdentity {
    /// Rooted 使用逻辑路径名称；MemoryDocument 使用完整初始 header 或真正省略时的默认包。
    /// Named 本身不替代 package/path 或完整名称诊断资格。
    Named(PackageName),
    /// 初始 package 头未完成；不是默认包，也不是可导入的部分名称。
    UnresolvedHeader(SourceUnitKey),
}

/// 一个按完整 package identity 规范排序的 package 记录。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    id: PackageId,
    identity: PackageIdentity,
}
impl Package {
    pub(super) const fn new(id: PackageId, identity: PackageIdentity) -> Self {
        Self { id, identity }
    }
    /// 返回本次索引内的 package identity。
    #[must_use]
    pub const fn id(&self) -> PackageId {
        self.id
    }
    /// 返回完整身份，不把未完成头部伪装为默认包。
    #[must_use]
    pub const fn identity(&self) -> &PackageIdentity {
        &self.identity
    }
    /// 只返回真实完整的 package name。
    #[must_use]
    pub const fn name(&self) -> Option<&PackageName> {
        match &self.identity {
            PackageIdentity::Named(name) => Some(name),
            PackageIdentity::UnresolvedHeader(_) => None,
        }
    }
}

/// 一个规范排序并已关联 package 的源码单元。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceUnit {
    id: SourceUnitId,
    key: SourceUnitKey,
    source_id: SourceId,
    package: PackageId,
    direct_dependencies: BTreeSet<String>,
}
impl SourceUnit {
    pub(super) const fn new(
        id: SourceUnitId,
        key: SourceUnitKey,
        source_id: SourceId,
        package: PackageId,
        direct_dependencies: BTreeSet<String>,
    ) -> Self {
        Self {
            direct_dependencies,
            id,
            key,
            source_id,
            package,
        }
    }
    /// 返回宿主提供的项目身份；未分配项目的标准源码或旧式输入返回 None。
    #[must_use]
    pub fn project_name(&self) -> Option<&str> {
        self.key.root().and_then(SourceRootIdentity::project_name)
    }
    /// 检查导出声明所属项目是否在当前源的直接可见域内。
    #[must_use]
    pub fn can_name_project(&self, target: &Self) -> bool {
        match (self.project_name(), target.project_name()) {
            (Some(caller), Some(owner)) => {
                caller == owner || self.direct_dependencies.contains(owner)
            }
            _ => true,
        }
    }
    /// 项目边界与 private 的词法条件分别检查。
    #[must_use]
    pub fn can_access(
        &self,
        target: &Self,
        visibility: DeclarationVisibility,
        private_allowed: bool,
    ) -> bool {
        match visibility {
            DeclarationVisibility::Public => self.can_name_project(target),
            DeclarationVisibility::Internal => self.project_name() == target.project_name(),
            DeclarationVisibility::Private => private_allowed,
        }
    }
    /// 返回本次索引内的 source-unit identity。
    #[must_use]
    pub const fn id(&self) -> SourceUnitId {
        self.id
    }
    /// 返回稳定 source key。
    #[must_use]
    pub const fn key(&self) -> &SourceUnitKey {
        &self.key
    }
    /// 返回共同 SourceMap 中的 source identity。
    #[must_use]
    pub const fn source_id(&self) -> SourceId {
        self.source_id
    }
    /// 返回所属 package identity。
    #[must_use]
    pub const fn package(&self) -> PackageId {
        self.package
    }
}

/// 顶层声明的有效可见性；省略修饰符时为 `Public`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeclarationVisibility {
    /// 其他 package 可见。
    Public,
    /// 当前模块内可见；无项目输入沿用 compilation unit。
    Internal,
    /// 仅声明 source unit 内可见。
    Private,
}

/// Stage 1 顶层声明；Stage 2 才将它映射到真实文件局部 `SymbolId`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitDeclaration {
    id: DeclarationId,
    source_unit: SourceUnitId,
    root: ItemId,
    package: PackageId,
    name: String,
    name_span: Span,
    namespace: Namespace,
    kind: SymbolKind,
    visibility: DeclarationVisibility,
}
impl UnitDeclaration {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        id: DeclarationId,
        source_unit: SourceUnitId,
        root: ItemId,
        package: PackageId,
        name: String,
        name_span: Span,
        namespace: Namespace,
        kind: SymbolKind,
        visibility: DeclarationVisibility,
    ) -> Self {
        Self {
            id,
            source_unit,
            root,
            package,
            name,
            name_span,
            namespace,
            kind,
            visibility,
        }
    }
    /// 返回规范 declaration identity。
    #[must_use]
    pub const fn id(&self) -> DeclarationId {
        self.id
    }
    /// 返回声明所属 source unit。
    #[must_use]
    pub const fn source_unit(&self) -> SourceUnitId {
        self.source_unit
    }
    /// 返回声明在所属 ParsedFile 中的 root ItemId。
    #[must_use]
    pub const fn root(&self) -> ItemId {
        self.root
    }
    /// 返回声明所属 package。
    #[must_use]
    pub const fn package(&self) -> PackageId {
        self.package
    }
    /// 返回声明名称。
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
    /// 返回声明名称的精确源码范围。
    #[must_use]
    pub const fn name_span(&self) -> Span {
        self.name_span
    }
    /// 返回声明所在的独立命名空间。
    #[must_use]
    pub const fn namespace(&self) -> Namespace {
        self.namespace
    }
    /// 返回与单文件 resolver 一致的声明类别。
    #[must_use]
    pub const fn kind(&self) -> SymbolKind {
        self.kind
    }
    /// 返回声明的有效顶层可见性。
    #[must_use]
    pub const fn visibility(&self) -> DeclarationVisibility {
        self.visibility
    }
    /// 同一 package 的两个顶层声明能否被同一文件看见；不同文件的 `private` 声明互不可见。
    pub(crate) fn visible_together_with(&self, other: &Self) -> bool {
        self.source_unit == other.source_unit
            || self.visibility != DeclarationVisibility::Private
            || other.visibility != DeclarationVisibility::Private
    }
}

/// L0146 构造所需的 package/path 不一致事实。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackagePathMismatch {
    source_unit: SourceUnitId,
    expected: PackageName,
    declared: Option<PackageName>,
    primary_span: Span,
}
impl PackagePathMismatch {
    pub(super) const fn new(
        source_unit: SourceUnitId,
        expected: PackageName,
        declared: Option<PackageName>,
        primary_span: Span,
    ) -> Self {
        Self {
            source_unit,
            expected,
            declared,
            primary_span,
        }
    }
    /// 返回发生不匹配的 source unit。
    #[must_use]
    pub const fn source_unit(&self) -> SourceUnitId {
        self.source_unit
    }
    /// 返回由逻辑父目录确定的 package。
    #[must_use]
    pub const fn expected(&self) -> &PackageName {
        &self.expected
    }
    /// 返回源码声明的 package；省略 directive 时为 None。
    #[must_use]
    pub const fn declared(&self) -> Option<&PackageName> {
        self.declared.as_ref()
    }
    /// 返回 L0146 的主范围。
    #[must_use]
    pub const fn primary_span(&self) -> Span {
        self.primary_span
    }
}

/// Stage 1 recovery product：稳定 unit/package/declaration index 与 L0146/L0147 诊断。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompilationUnitIndex {
    packages: Vec<Package>,
    source_units: Vec<SourceUnit>,
    declarations: Vec<UnitDeclaration>,
    package_path_mismatches: Vec<PackagePathMismatch>,
    diagnostics: Vec<Diagnostic>,
}
impl CompilationUnitIndex {
    pub(super) fn new(
        packages: Vec<Package>,
        source_units: Vec<SourceUnit>,
        declarations: Vec<UnitDeclaration>,
        package_path_mismatches: Vec<PackagePathMismatch>,
        diagnostics: Vec<Diagnostic>,
    ) -> Self {
        Self {
            packages,
            source_units,
            declarations,
            package_path_mismatches,
            diagnostics,
        }
    }
    /// 返回按 package name 排序的 package 表。
    #[must_use]
    pub fn packages(&self) -> &[Package] {
        &self.packages
    }
    /// 返回按稳定 source key 排序的 source-unit 表。
    #[must_use]
    pub fn source_units(&self) -> &[SourceUnit] {
        &self.source_units
    }
    /// 返回规范 source-unit/源码顺序下的顶层声明。
    #[must_use]
    pub fn declarations(&self) -> &[UnitDeclaration] {
        &self.declarations
    }
    /// 返回用于解释 L0146 的结构化事实。
    #[must_use]
    pub fn package_path_mismatches(&self) -> &[PackagePathMismatch] {
        &self.package_path_mismatches
    }
    /// 返回聚合 parser 与 unit 阶段后的稳定诊断全序。
    #[must_use]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// 只证明 parser、package/path 和跨文件顶层冲突检查无 error；不代表 import/body 已解析。
    pub fn validate(self) -> Result<ValidatedCompilationUnitIndex, Box<Self>> {
        let has_errors = self
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.severity() == Severity::Error);
        if has_errors || self.packages.iter().any(|package| package.name().is_none()) {
            Err(Box::new(self))
        } else {
            Ok(ValidatedCompilationUnitIndex(self))
        }
    }
}

/// 不可伪造的无错误 Stage 1 index；不得当作完整名称解析产物。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidatedCompilationUnitIndex(CompilationUnitIndex);
impl ValidatedCompilationUnitIndex {
    /// 返回只读 Stage 1 index。
    #[must_use]
    pub const fn index(&self) -> &CompilationUnitIndex {
        &self.0
    }
    /// 解包为 recovery product。
    #[must_use]
    pub fn into_index(self) -> CompilationUnitIndex {
        self.0
    }
}
