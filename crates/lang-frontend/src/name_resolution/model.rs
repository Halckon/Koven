mod file_handle;
mod net;

use std::{collections::BTreeMap, sync::Arc};

use crate::{
    diagnostic::Diagnostic,
    source::{SourceError, SourceId, SourceMap, Span},
};

macro_rules! define_id {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub(crate) usize);

        impl $name {
            /// 返回本次解析产物内的稳定下标。
            #[must_use]
            pub const fn index(self) -> usize {
                self.0
            }
        }
    };
}

define_id!(ScopeId, "词法作用域在单次名称解析产物中的身份。");
define_id!(SymbolId, "源码 symbol 在单次名称解析产物中的身份。");
define_id!(EnumCaseId, "enum case 在单次名称解析产物中的身份。");
define_id!(ExternalSymbolId, "显式名称环境中预声明 symbol 的身份。");

/// 名称所属的独立命名空间。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Namespace {
    /// classifier、类型参数和 TypeRef 首段。
    Type,
    /// 变量、常量、参数、函数和普通名称表达式。
    Value,
}

/// 外部环境中预声明名称的类别。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExternalSymbolKind {
    /// 预声明类型。
    Type,
    /// 预声明非函数值。
    Value,
    /// 可形成 overload set 的预声明函数。
    Function,
}

/// 一个显式外部预声明。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalSymbol {
    id: ExternalSymbolId,
    name: String,
    kind: ExternalSymbolKind,
}

impl ExternalSymbol {
    /// 返回环境内身份。
    #[must_use]
    pub const fn id(&self) -> ExternalSymbolId {
        self.id
    }
    /// 返回精确名称。
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
    /// 返回预声明类别。
    #[must_use]
    pub const fn kind(&self) -> ExternalSymbolKind {
        self.kind
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ExternalBinding {
    Single(ExternalSymbolId),
    Functions(Vec<ExternalSymbolId>),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ExternalDeclarations {
    owner: Arc<()>,
    symbols: Arc<Vec<ExternalSymbol>>,
}

impl ExternalDeclarations {
    pub(crate) fn owner(&self) -> &Arc<()> {
        &self.owner
    }

    pub(crate) fn symbol(&self, id: ExternalSymbolId) -> Option<&ExternalSymbol> {
        self.symbols.get(id.index())
    }

    pub(crate) fn has_compatible_ids(&self, other: &Self) -> bool {
        if !Arc::ptr_eq(&self.owner, &other.owner) {
            return false;
        }
        if Arc::ptr_eq(&self.symbols, &other.symbols) {
            return true;
        }
        // An append on either side is safe while every shared ID still denotes
        // the same declaration.
        let shared = self.symbols.len().min(other.symbols.len());
        self.symbols[..shared] == other.symbols[..shared]
    }
}

/// SPEC-0915/0917：`koven.concurrent` 的编译器符号，由标准环境绑定到内建类型与可调用。
#[derive(Clone, Copy, Debug)]
pub(crate) struct ConcurrentSymbols {
    pub(crate) thread: ExternalSymbolId,
    pub(crate) spawn: ExternalSymbolId,
    pub(crate) sender: ExternalSymbolId,
    pub(crate) receiver: ExternalSymbolId,
    pub(crate) channel_open: ExternalSymbolId,
    pub(crate) send: ExternalSymbolId,
    pub(crate) clone: ExternalSymbolId,
    pub(crate) receive: ExternalSymbolId,
}

/// 显式传给名称解析器的不可变预声明集合。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NameEnvironment {
    declarations: ExternalDeclarations,
    types: BTreeMap<String, ExternalBinding>,
    values: BTreeMap<String, ExternalBinding>,
    builtin_source: Option<SourceId>,
    display_source: Option<SourceId>,
    pair_source: Option<SourceId>,
    path_text_source: Option<SourceId>,
    path_text_primitives: Vec<ExternalSymbolId>,
    stdout_source: Option<SourceId>,
    stdout_write_primitive: Option<ExternalSymbolId>,
    stdout_bytes_primitive: Option<ExternalSymbolId>,
    stderr_source: Option<SourceId>,
    stderr_write_primitive: Option<ExternalSymbolId>,
    stderr_bytes_primitive: Option<ExternalSymbolId>,
    concurrent_source: Option<SourceId>,
    concurrent_exports: Vec<ExternalSymbolId>,
    concurrent_spawn_primitive: Option<ExternalSymbolId>,
    concurrent_channel_primitive: Option<ExternalSymbolId>,
    net_source: Option<SourceId>,
    net_private: Vec<ExternalSymbolId>,
    file_handle_source: Option<SourceId>,
    file_handle: Option<ExternalSymbolId>,
}

/// 外部环境声明冲突。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameEnvironmentError {
    name: String,
    namespace: Namespace,
}

impl std::fmt::Display for NameEnvironmentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "external name {:?} conflicts in the {:?} namespace",
            self.name, self.namespace
        )
    }
}
impl std::error::Error for NameEnvironmentError {}

impl NameEnvironment {
    /// 创建空环境。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 声明外部类型。
    pub fn declare_type(
        &mut self,
        name: impl Into<String>,
    ) -> Result<ExternalSymbolId, NameEnvironmentError> {
        self.declare(name.into(), ExternalSymbolKind::Type)
    }
    /// 声明外部非函数值。
    pub fn declare_value(
        &mut self,
        name: impl Into<String>,
    ) -> Result<ExternalSymbolId, NameEnvironmentError> {
        self.declare(name.into(), ExternalSymbolKind::Value)
    }
    /// 声明外部函数；同名函数按插入顺序形成 overload set。
    pub fn declare_function(
        &mut self,
        name: impl Into<String>,
    ) -> Result<ExternalSymbolId, NameEnvironmentError> {
        self.declare(name.into(), ExternalSymbolKind::Function)
    }
    /// 返回按声明顺序排列的外部 symbol。
    #[must_use]
    pub fn symbols(&self) -> &[ExternalSymbol] {
        &self.declarations.symbols
    }

    /// 按环境内身份读取外部 symbol。
    #[must_use]
    pub fn symbol(&self, id: ExternalSymbolId) -> Option<&ExternalSymbol> {
        self.declarations.symbol(id)
    }

    pub(crate) fn declarations(&self) -> &ExternalDeclarations {
        &self.declarations
    }

    /// 授权宿主加载的标准来源提供内建环境 `Result`/`Ok`/`Err`（Guide 02）。
    /// SourceId 包含 SourceMap 身份；同名文件或声明 `package koven.core` 的用户源不能冒充。
    pub fn authorize_builtin_source(
        &mut self,
        sources: &SourceMap,
        source: SourceId,
    ) -> Result<(), SourceError> {
        sources.source_text(source)?;
        self.builtin_source = Some(source);
        Ok(())
    }

    /// 返回宿主授权的内建环境来源；未授权时内建名称不参与解析。
    #[must_use]
    pub const fn builtin_source(&self) -> Option<SourceId> {
        self.builtin_source
    }

    /// Authorizes the standard source providing the predeclared Display interface.
    pub(crate) fn authorize_display_source(
        &mut self,
        sources: &SourceMap,
        source: SourceId,
    ) -> Result<(), SourceError> {
        sources.source_text(source)?;
        self.display_source = Some(source);
        Ok(())
    }

    pub(super) const fn display_source(&self) -> Option<SourceId> {
        self.display_source
    }

    /// Authorizes the standard source providing the canonical Pair value class.
    pub fn authorize_pair_source(
        &mut self,
        sources: &SourceMap,
        source: SourceId,
    ) -> Result<(), SourceError> {
        sources.source_text(source)?;
        self.pair_source = Some(source);
        Ok(())
    }

    pub(super) const fn pair_source(&self) -> Option<SourceId> {
        self.pair_source
    }

    /// 锁定宿主 Path 源中已绑定的 Text 字节读取原语；同包用户声明仍使用普通查找。
    pub fn authorize_path_text_source(
        &mut self,
        sources: &SourceMap,
        source: SourceId,
    ) -> Result<(), SourceError> {
        sources.source_text(source)?;
        self.path_text_source = Some(source);
        Ok(())
    }

    pub(crate) fn register_path_text_primitive(&mut self, primitive: ExternalSymbolId) {
        self.path_text_primitives.push(primitive);
    }

    pub(super) fn path_text_primitive(
        &self,
        reference: &NameReference,
    ) -> Option<ExternalSymbolId> {
        if self.path_text_source != Some(reference.span().source_id()) {
            return None;
        }
        let candidates = match reference.target() {
            ReferenceTarget::External(id) => std::slice::from_ref(id),
            ReferenceTarget::ExternalOverloadSet(ids) => ids.as_slice(),
            _ => return None,
        };
        candidates
            .iter()
            .copied()
            .find(|id| self.path_text_primitives.contains(id))
    }

    /// Install the host identity without exposing the primitive in global lookup.
    pub(crate) fn register_stdout_write_primitive(&mut self) -> ExternalSymbolId {
        let id = self.register_hidden_function("stdOutputWrite");
        self.stdout_write_primitive = Some(id);
        id
    }

    /// SPEC-0878：stderr 原语与 stdout 对称，同样不进入全局查找。
    pub(crate) fn register_stderr_write_primitive(&mut self) -> ExternalSymbolId {
        let id = self.register_hidden_function("stdErrorWrite");
        self.stderr_write_primitive = Some(id);
        id
    }

    /// Keep byte writes private to each trusted stream source.
    pub(crate) fn register_stream_byte_writes(&mut self) -> (ExternalSymbolId, ExternalSymbolId) {
        let stdout = self.register_hidden_function("stdOutputWriteBytes");
        let stderr = self.register_hidden_function("stdErrorWriteBytes");
        self.stdout_bytes_primitive = Some(stdout);
        self.stderr_bytes_primitive = Some(stderr);
        (stdout, stderr)
    }

    fn register_hidden_function(&mut self, name: &str) -> ExternalSymbolId {
        self.register_hidden(name, ExternalSymbolKind::Function)
    }

    fn register_hidden(&mut self, name: &str, kind: ExternalSymbolKind) -> ExternalSymbolId {
        let symbols = Arc::make_mut(&mut self.declarations.symbols);
        let id = ExternalSymbolId(symbols.len());
        symbols.push(ExternalSymbol {
            id,
            name: name.to_owned(),
            kind,
        });
        id
    }

    /// SPEC-0915/0917：登记 `koven.concurrent` 的编译器类型、源私有原语与端点成员。
    /// 都不进入全局查找：类型只经授权源所在 package 的 import 可见，原语只在授权源内可见，
    /// 成员符号（名含 `.`）只由类型检查按接收者类型选择。
    pub(crate) fn register_concurrent_names(&mut self) -> ConcurrentSymbols {
        let thread = self.register_hidden("Thread", ExternalSymbolKind::Type);
        self.concurrent_exports.push(thread);
        let spawn = self.register_hidden_function("concurrentThreadSpawn");
        self.concurrent_spawn_primitive = Some(spawn);
        let sender = self.register_hidden("Sender", ExternalSymbolKind::Type);
        let receiver = self.register_hidden("Receiver", ExternalSymbolKind::Type);
        self.concurrent_exports.extend([sender, receiver]);
        let channel_open = self.register_hidden_function("concurrentChannelOpen");
        self.concurrent_channel_primitive = Some(channel_open);
        ConcurrentSymbols {
            thread,
            spawn,
            sender,
            receiver,
            channel_open,
            send: self.register_hidden_function("Sender.send"),
            clone: self.register_hidden_function("Sender.clone"),
            receive: self.register_hidden_function("Receiver.receive"),
        }
    }

    /// SPEC-0915：授权宿主加载的 `koven.concurrent` 标准源；包名相同的用户源不获得授权。
    pub fn authorize_concurrent_source(
        &mut self,
        sources: &SourceMap,
        source: SourceId,
    ) -> Result<(), SourceError> {
        sources.source_text(source)?;
        self.concurrent_source = Some(source);
        Ok(())
    }

    pub(super) const fn concurrent_source(&self) -> Option<SourceId> {
        self.concurrent_source
    }

    /// 授权源所在 package 按名导出的编译器类型。
    pub(super) fn concurrent_export(
        &self,
        namespace: Namespace,
        name: &str,
    ) -> Option<ExternalSymbolId> {
        if namespace != Namespace::Type || self.concurrent_source.is_none() {
            return None;
        }
        self.concurrent_exports
            .iter()
            .copied()
            .find(|id| self.symbol(*id).is_some_and(|symbol| symbol.name() == name))
    }

    /// Grant the primitive only to the host-loaded stdout source.
    pub fn authorize_stdout_source(
        &mut self,
        sources: &SourceMap,
        source: SourceId,
    ) -> Result<(), SourceError> {
        sources.source_text(source)?;
        self.stdout_source = Some(source);
        Ok(())
    }

    /// Grant the stderr primitive only to the host-loaded stderr source.
    pub fn authorize_stderr_source(
        &mut self,
        sources: &SourceMap,
        source: SourceId,
    ) -> Result<(), SourceError> {
        sources.source_text(source)?;
        self.stderr_source = Some(source);
        Ok(())
    }

    /// 只在对应标准源内按原语名解析源私有原语：stdout/stderr 写入与 SPEC-0915 的线程 spawn。
    pub(super) fn stream_write_primitive(
        &self,
        source: SourceId,
        name: &str,
    ) -> Option<ExternalSymbolId> {
        [
            (self.stdout_source, self.stdout_write_primitive),
            (self.stdout_source, self.stdout_bytes_primitive),
            (self.stderr_source, self.stderr_write_primitive),
            (self.stderr_source, self.stderr_bytes_primitive),
            (self.concurrent_source, self.concurrent_spawn_primitive),
            (self.concurrent_source, self.concurrent_channel_primitive),
        ]
        .into_iter()
        .find_map(|(authorized, primitive)| {
            let primitive = primitive?;
            (authorized == Some(source)
                && self
                    .symbol(primitive)
                    .is_some_and(|symbol| symbol.name() == name))
            .then_some(primitive)
        })
    }

    fn declare(
        &mut self,
        name: String,
        kind: ExternalSymbolKind,
    ) -> Result<ExternalSymbolId, NameEnvironmentError> {
        let namespace = super::kernel::external_namespace(kind);
        let table = if namespace == Namespace::Type {
            &mut self.types
        } else {
            &mut self.values
        };
        let existing_kind = table.get(&name).map(|binding| match binding {
            ExternalBinding::Single(_) => super::kernel::ExistingBindingKind::Single,
            ExternalBinding::Functions(_) => super::kernel::ExistingBindingKind::Functions,
        });
        match super::kernel::decide_external_declare(existing_kind, kind) {
            super::kernel::ExternalDeclareAction::Conflict => {
                Err(NameEnvironmentError { name, namespace })
            }
            super::kernel::ExternalDeclareAction::AppendOverload => {
                let symbols = Arc::make_mut(&mut self.declarations.symbols);
                let id = ExternalSymbolId(symbols.len());
                symbols.push(ExternalSymbol {
                    id,
                    name: name.clone(),
                    kind,
                });
                if let Some(ExternalBinding::Functions(ids)) = table.get_mut(&name) {
                    ids.push(id);
                }
                Ok(id)
            }
            super::kernel::ExternalDeclareAction::InsertSingle => {
                let symbols = Arc::make_mut(&mut self.declarations.symbols);
                let id = ExternalSymbolId(symbols.len());
                symbols.push(ExternalSymbol {
                    id,
                    name: name.clone(),
                    kind,
                });
                table.insert(name, ExternalBinding::Single(id));
                Ok(id)
            }
            super::kernel::ExternalDeclareAction::InsertFunctions => {
                let symbols = Arc::make_mut(&mut self.declarations.symbols);
                let id = ExternalSymbolId(symbols.len());
                symbols.push(ExternalSymbol {
                    id,
                    name: name.clone(),
                    kind,
                });
                table.insert(name, ExternalBinding::Functions(vec![id]));
                Ok(id)
            }
        }
    }

    pub(crate) fn lookup(&self, namespace: Namespace, name: &str) -> Option<&ExternalBinding> {
        match namespace {
            Namespace::Type => self.types.get(name),
            Namespace::Value => self.values.get(name),
        }
    }
}

/// 词法作用域类别。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeKind {
    /// 文件根作用域。
    File,
    /// classifier 实例成员作用域。
    Classifier,
    /// companion 类型级作用域。
    Companion,
    /// 具名函数作用域。
    Function,
    /// lambda 参数与 body 作用域。
    Lambda,
    /// 普通 block 作用域。
    Block,
    /// if/when 分支 body 作用域。
    ControlBody,
    /// loop/for binding 作用域。
    Loop,
    /// enum 变体关联数据参数作用域。
    EnumVariant,
}

/// 一个公开只读词法作用域。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scope {
    id: ScopeId,
    parent: Option<ScopeId>,
    kind: ScopeKind,
    span: Option<Span>,
}
impl Scope {
    /// 返回作用域身份。
    #[must_use]
    pub const fn id(&self) -> ScopeId {
        self.id
    }
    /// 返回词法父作用域。
    #[must_use]
    pub const fn parent(&self) -> Option<ScopeId> {
        self.parent
    }
    /// 返回作用域类别。
    #[must_use]
    pub const fn kind(&self) -> ScopeKind {
        self.kind
    }
    /// 返回拥有该作用域的源码范围。
    #[must_use]
    pub const fn span(&self) -> Option<Span> {
        self.span
    }
    pub(crate) const fn new(
        id: ScopeId,
        parent: Option<ScopeId>,
        kind: ScopeKind,
        span: Option<Span>,
    ) -> Self {
        Self {
            id,
            parent,
            kind,
            span,
        }
    }
}

/// 源码 symbol 类别。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SymbolKind {
    /// classifier 类型声明。
    Classifier,
    /// 具名 object 的 singleton value。
    ObjectValue,
    /// 泛型类型参数。
    TypeParameter,
    /// val/var 声明。
    Variable,
    /// const val 声明。
    Constant,
    /// 具名函数。
    Function,
    /// 主构造器字段。
    Field,
    /// enum 变体。
    EnumVariant,
    /// 仅供 type-test 使用的 enum case type。
    EnumCaseType,
    /// 具名函数或变体值参数。
    ValueParameter,
    /// lambda 参数。
    LambdaParameter,
    /// for binding。
    ForBinding,
    /// 局部解构 binding。
    DestructuringBinding,
}

/// 同时关联值构造器、type-test 身份与 payload 参数的 enum case。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumCase {
    id: EnumCaseId,
    root: SymbolId,
    value_symbol: SymbolId,
    type_symbol: SymbolId,
    span: Span,
    payloads: Vec<SymbolId>,
}

impl EnumCase {
    /// 返回源码顺序的 case 身份。
    #[must_use]
    pub const fn id(&self) -> EnumCaseId {
        self.id
    }
    /// 返回所属 root enum classifier symbol。
    #[must_use]
    pub const fn root(&self) -> SymbolId {
        self.root
    }
    /// 返回值命名空间中的 case value/constructor symbol。
    #[must_use]
    pub const fn value_symbol(&self) -> SymbolId {
        self.value_symbol
    }
    /// 返回类型命名空间中的 case type symbol。
    #[must_use]
    pub const fn type_symbol(&self) -> SymbolId {
        self.type_symbol
    }
    /// 返回完整 case 声明范围。
    #[must_use]
    pub const fn span(&self) -> Span {
        self.span
    }
    /// 返回源码顺序的 payload 参数 symbol。
    #[must_use]
    pub fn payloads(&self) -> &[SymbolId] {
        &self.payloads
    }
    pub(crate) const fn new(
        id: EnumCaseId,
        root: SymbolId,
        value_symbol: SymbolId,
        type_symbol: SymbolId,
        span: Span,
    ) -> Self {
        Self {
            id,
            root,
            value_symbol,
            type_symbol,
            span,
            payloads: Vec::new(),
        }
    }
    pub(crate) fn set_payloads(&mut self, payloads: Vec<SymbolId>) {
        self.payloads = payloads;
    }
}

/// 一个已收集源码 symbol。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    id: SymbolId,
    name: String,
    span: Span,
    scope: ScopeId,
    namespace: Namespace,
    kind: SymbolKind,
    synthetic: bool,
}
impl Symbol {
    /// 返回 symbol 身份。
    #[must_use]
    pub const fn id(&self) -> SymbolId {
        self.id
    }
    /// 返回精确源码名称。
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
    /// 返回声明名称范围。
    #[must_use]
    pub const fn span(&self) -> Span {
        self.span
    }
    /// 返回所属作用域。
    #[must_use]
    pub const fn scope(&self) -> ScopeId {
        self.scope
    }
    /// 返回所属命名空间。
    #[must_use]
    pub const fn namespace(&self) -> Namespace {
        self.namespace
    }
    /// 返回 symbol 类别。
    #[must_use]
    pub const fn kind(&self) -> SymbolKind {
        self.kind
    }
    /// 是否为没有源码 Identifier 的编译器合成 symbol。
    #[must_use]
    pub const fn is_synthetic(&self) -> bool {
        self.synthetic
    }
    pub(crate) fn new(
        id: SymbolId,
        name: String,
        span: Span,
        scope: ScopeId,
        namespace: Namespace,
        kind: SymbolKind,
    ) -> Self {
        Self {
            id,
            name,
            span,
            scope,
            namespace,
            kind,
            synthetic: false,
        }
    }

    pub(crate) fn synthetic_receiver(id: SymbolId, anchor: Span, scope: ScopeId) -> Self {
        Self {
            id,
            name: "this".to_owned(),
            span: anchor,
            scope,
            namespace: Namespace::Value,
            kind: SymbolKind::ValueParameter,
            synthetic: true,
        }
    }

    pub(crate) fn synthetic_lambda_parameter(
        id: SymbolId,
        name: String,
        anchor: Span,
        scope: ScopeId,
    ) -> Self {
        Self {
            id,
            name,
            span: anchor,
            scope,
            namespace: Namespace::Value,
            kind: SymbolKind::LambdaParameter,
            synthetic: true,
        }
    }
}

/// 名称引用的解析结果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReferenceTarget {
    /// 唯一源码 symbol。
    Symbol(SymbolId),
    /// 源码有序函数 overload set。
    OverloadSet(Vec<SymbolId>),
    /// 唯一外部 symbol。
    External(ExternalSymbolId),
    /// 外部环境中的有序函数 overload set。
    ExternalOverloadSet(Vec<ExternalSymbolId>),
    /// 等待 smart-cast facts 唯一选择的 enum case payload symbols。
    EnumCasePayloadCandidates(Vec<SymbolId>),
    /// 当前环境中未解析。
    Unresolved,
    /// 同一顺序作用域稍后出现的 local 声明范围。
    LaterLocal(Span),
}

/// AST 中一个需要名称解析的真实 Identifier。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameReference {
    span: Span,
    scope: ScopeId,
    namespace: Namespace,
    target: ReferenceTarget,
}
impl NameReference {
    /// 返回引用 Identifier 范围。
    #[must_use]
    pub const fn span(&self) -> Span {
        self.span
    }
    /// 返回引用发生的作用域。
    #[must_use]
    pub const fn scope(&self) -> ScopeId {
        self.scope
    }
    /// 返回查询的命名空间。
    #[must_use]
    pub const fn namespace(&self) -> Namespace {
        self.namespace
    }
    /// 返回解析目标。
    #[must_use]
    pub const fn target(&self) -> &ReferenceTarget {
        &self.target
    }
    pub(crate) const fn new(
        span: Span,
        scope: ScopeId,
        namespace: Namespace,
        target: ReferenceTarget,
    ) -> Self {
        Self {
            span,
            scope,
            namespace,
            target,
        }
    }
}

/// 一份单文件名称解析产物。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameResolution {
    source_id: SourceId,
    external_declarations: ExternalDeclarations,
    analysis_owner: Arc<()>,
    scopes: Vec<Scope>,
    symbols: Vec<Symbol>,
    enum_cases: Vec<EnumCase>,
    references: Vec<NameReference>,
    value_lookup_hints: Vec<NameReference>,
    receiver_symbols: BTreeMap<(usize, usize), SymbolId>,
    diagnostics: Vec<Diagnostic>,
}
impl NameResolution {
    pub(crate) fn new(
        source_id: SourceId,
        external_declarations: ExternalDeclarations,
        scopes: Vec<Scope>,
        symbols: Vec<Symbol>,
        enum_cases: Vec<EnumCase>,
        references: Vec<NameReference>,
        diagnostics: Vec<Diagnostic>,
    ) -> Self {
        Self {
            source_id,
            external_declarations,
            analysis_owner: Arc::new(()),
            scopes,
            symbols,
            enum_cases,
            references,
            value_lookup_hints: Vec::new(),
            receiver_symbols: BTreeMap::new(),
            diagnostics,
        }
    }
    pub(crate) fn with_value_lookup_hints(mut self, hints: Vec<NameReference>) -> Self {
        self.value_lookup_hints = hints;
        self
    }
    pub(crate) fn with_receiver_symbols(
        mut self,
        symbols: BTreeMap<(usize, usize), SymbolId>,
    ) -> Self {
        self.receiver_symbols = symbols;
        self
    }
    pub(crate) fn receiver_symbols(&self) -> &BTreeMap<(usize, usize), SymbolId> {
        &self.receiver_symbols
    }
    /// 返回同一来源中扩展 receiver 类型区间锚定的真实合成参数身份。
    #[must_use]
    pub(crate) fn receiver_symbol(&self, span: Span) -> Option<SymbolId> {
        (span.source_id() == self.source_id)
            .then(|| {
                self.receiver_symbols
                    .get(&(span.start(), span.end()))
                    .copied()
            })
            .flatten()
    }
    pub(crate) fn value_lookup_hints(&self) -> &[NameReference] {
        &self.value_lookup_hints
    }

    /// 返回输入源码身份。
    #[must_use]
    pub const fn source_id(&self) -> SourceId {
        self.source_id
    }
    /// 返回按分配顺序排列的作用域。
    #[must_use]
    pub fn scopes(&self) -> &[Scope] {
        &self.scopes
    }
    /// 返回按分配顺序排列的源码 symbol。
    #[must_use]
    pub fn symbols(&self) -> &[Symbol] {
        &self.symbols
    }
    /// 返回源码顺序的 enum case 身份与双命名空间关联。
    #[must_use]
    pub fn enum_cases(&self) -> &[EnumCase] {
        &self.enum_cases
    }
    /// 返回按 AST 遍历顺序记录的名称引用。
    #[must_use]
    pub fn references(&self) -> &[NameReference] {
        &self.references
    }
    /// 返回确定性全序下的名称诊断。
    #[must_use]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    pub(crate) fn environment_owner(&self) -> &Arc<()> {
        self.external_declarations.owner()
    }

    pub(crate) fn external_declarations(&self) -> &ExternalDeclarations {
        &self.external_declarations
    }

    pub(crate) fn analysis_owner(&self) -> &Arc<()> {
        &self.analysis_owner
    }
}
