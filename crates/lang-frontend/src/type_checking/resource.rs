//! Typed deinit contracts and resource classification; no backend lifetime inference.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    sync::OnceLock,
};

use crate::{
    ast::{ItemId, StatementId},
    name_resolution::{DeclarationId, SymbolId, UnitSymbolId},
};

use super::{
    BuiltinType, CompilationUnitTypes, NominalId, NominalKind, ParameterMode, TypeId, TypeKind,
    TypedFile, UnitItemId, UnitStatementId, UnitTypeId, UnitTypeKind,
};

/// 一个源码 class 的隐式析构入口；不属于用户可调用的 member 集合。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeinitDescriptor {
    owner: NominalId,
    item: ItemId,
    body: StatementId,
    receiver_type: TypeId,
}

impl DeinitDescriptor {
    #[cfg(test)]
    pub(crate) const fn new(
        owner: NominalId,
        item: ItemId,
        body: StatementId,
        receiver_type: TypeId,
    ) -> Self {
        Self {
            owner,
            item,
            body,
            receiver_type,
        }
    }

    /// 返回声明此析构入口的 nominal。
    #[must_use]
    pub const fn owner(self) -> NominalId {
        self.owner
    }

    /// 返回不可作为普通 callable 调用的 deinit 声明。
    #[must_use]
    pub const fn item(self) -> ItemId {
        self.item
    }

    /// 返回必须先于字段清理执行的用户 body。
    #[must_use]
    pub const fn body(self) -> StatementId {
        self.body
    }

    /// 返回隐藏 receiver 的声明类型模板。
    #[must_use]
    pub const fn receiver_type(self) -> TypeId {
        self.receiver_type
    }

    /// 析构 body 的 this 始终只读；不得再次消费当前 owner。
    #[must_use]
    pub const fn receiver_mode(self) -> ParameterMode {
        ParameterMode::Borrow
    }
}

/// compilation unit 中带 source-unit 身份的隐式析构入口。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitDeinitDescriptor {
    owner: DeclarationId,
    item: UnitItemId,
    body: UnitStatementId,
    receiver_type: UnitTypeId,
}

impl UnitDeinitDescriptor {
    pub(crate) const fn new(
        owner: DeclarationId,
        item: UnitItemId,
        body: UnitStatementId,
        receiver_type: UnitTypeId,
    ) -> Self {
        Self {
            owner,
            item,
            body,
            receiver_type,
        }
    }

    /// 返回声明此析构入口的 source-qualified nominal。
    #[must_use]
    pub const fn owner(self) -> DeclarationId {
        self.owner
    }

    /// 返回带 source-unit 身份的 deinit 声明。
    #[must_use]
    pub const fn item(self) -> UnitItemId {
        self.item
    }

    /// 返回带 source-unit 身份的用户 body。
    #[must_use]
    pub const fn body(self) -> UnitStatementId {
        self.body
    }

    /// 返回隐藏 receiver 的声明类型模板。
    #[must_use]
    pub const fn receiver_type(self) -> UnitTypeId {
        self.receiver_type
    }

    /// 析构 body 的 this 始终只读；不得再次消费当前 owner。
    #[must_use]
    pub const fn receiver_mode(self) -> ParameterMode {
        ParameterMode::Borrow
    }
}

impl TypedFile {
    /// 查询是否持有用户析构义务，包括已替换类型实参的递归字段与 enum payload。
    ///
    /// `None` 表示未实例化类型参数、closure capture 或错误/deferred 类型尚不能证明；
    /// 消费者不得把它当成允许提前析构的纯内存证明。查询不改变类型表，也不重读 AST。
    #[must_use]
    pub fn is_resource_type(&self, ty: TypeId) -> Option<bool> {
        self.resource_classifications
            .get_or_init(|| {
                let nominals = self
                    .nominals()
                    .iter()
                    .map(|nominal| {
                        let fields = nominal
                            .fields()
                            .iter()
                            .map(|field| self.symbol_type(*field))
                            .chain(
                                self.enum_cases()
                                    .iter()
                                    .filter(|case| case.root() == nominal.id())
                                    .flat_map(|case| case.payloads())
                                    .map(|(_, ty)| Some(*ty)),
                            )
                            .collect();
                        (
                            nominal.id(),
                            ResourceNominal {
                                parameters: nominal.type_parameters().to_vec(),
                                fields,
                                resource: nominal.has_deinit(),
                                unknown: nominal.kind() == NominalKind::Interface,
                            },
                        )
                    })
                    .collect();
                ResourceClassifier::new(nominals, |ty| self.resource_kind(ty))
            })
            .summary(ty, |ty| self.resource_kind(ty))
            .classification()
    }

    fn resource_kind(&self, ty: TypeId) -> ResourceType<'_, TypeId, NominalId, SymbolId> {
        match self.types().get(ty) {
            Some(TypeKind::TypeParameter(parameter)) => ResourceType::Parameter(*parameter),
            Some(TypeKind::Nominal { nominal, arguments }) => {
                ResourceType::Nominal(*nominal, arguments)
            }
            Some(TypeKind::Intrinsic {
                constructor:
                    super::IntrinsicTypeConstructor::View
                    | super::IntrinsicTypeConstructor::Sender
                    | super::IntrinsicTypeConstructor::Receiver,
                ..
            }) => ResourceType::Pure,
            Some(TypeKind::Intrinsic {
                constructor:
                    super::IntrinsicTypeConstructor::Thread
                    | super::IntrinsicTypeConstructor::NetHandle
                    | super::IntrinsicTypeConstructor::FileHandle,
                ..
            }) => ResourceType::Resource,
            Some(TypeKind::Intrinsic {
                constructor:
                    super::IntrinsicTypeConstructor::Box
                    | super::IntrinsicTypeConstructor::Rc
                    | super::IntrinsicTypeConstructor::Array
                    | super::IntrinsicTypeConstructor::List
                    | super::IntrinsicTypeConstructor::MutableList
                    | super::IntrinsicTypeConstructor::Map
                    | super::IntrinsicTypeConstructor::MutableMap,
                arguments,
            }) => ResourceType::Aggregate(arguments),
            Some(TypeKind::Nullable(inner) | TypeKind::EnumCase { root: inner, .. }) => {
                ResourceType::Inner(*inner)
            }
            Some(
                TypeKind::Builtin(BuiltinType::Any)
                | TypeKind::StaticSelf(_)
                | TypeKind::Capability(_)
                | TypeKind::Error
                | TypeKind::Deferred(_),
            )
            | None => ResourceType::Unknown,
            Some(TypeKind::Function { move_only, .. }) => ResourceType::Function {
                move_only: *move_only,
            },
            Some(TypeKind::Builtin(_) | TypeKind::IntegerLiteral(_)) => ResourceType::Pure,
        }
    }
}

impl CompilationUnitTypes {
    /// 查询 unit-global 类型是否递归持有用户析构义务，含具体泛型实参替换。
    ///
    /// `None` 是尚未证明的类型，不是允许 ASAP 的纯内存证明；语义与单文件入口相同。
    #[must_use]
    pub fn is_resource_type(&self, ty: UnitTypeId) -> Option<bool> {
        self.resource_storage(ty).0
    }

    /// 同一份字段依赖摘要同时给出资源分类和是否实际存储函数值，避免把 phantom 实参当作字段。
    pub(crate) fn resource_storage(&self, ty: UnitTypeId) -> (Option<bool>, bool) {
        let summary = self
            .resource_classifications
            .get_or_init(|| {
                let nominals = self
                    .signatures()
                    .declarations()
                    .iter()
                    .filter_map(|declaration| declaration.nominal())
                    .map(|nominal| {
                        (
                            nominal.declaration(),
                            ResourceNominal {
                                parameters: nominal.type_parameters().to_vec(),
                                fields: nominal
                                    .fields()
                                    .iter()
                                    .chain(
                                        nominal
                                            .enum_cases()
                                            .iter()
                                            .flat_map(|case| case.payloads()),
                                    )
                                    .map(|field| Some(field.ty()))
                                    .collect(),
                                resource: nominal.has_deinit(),
                                unknown: nominal.kind() == NominalKind::Interface,
                            },
                        )
                    })
                    .collect();
                ResourceClassifier::new(nominals, |ty| self.resource_kind(ty))
            })
            .summary(ty, |ty| self.resource_kind(ty));
        (summary.classification(), summary.stores_function)
    }

    fn resource_kind(
        &self,
        ty: UnitTypeId,
    ) -> ResourceType<'_, UnitTypeId, DeclarationId, UnitSymbolId> {
        match self.types().get(ty) {
            Some(UnitTypeKind::TypeParameter(parameter)) => ResourceType::Parameter(*parameter),
            Some(UnitTypeKind::Nominal {
                declaration,
                arguments,
            }) => ResourceType::Nominal(*declaration, arguments),
            Some(UnitTypeKind::Intrinsic {
                constructor:
                    super::IntrinsicTypeConstructor::View
                    | super::IntrinsicTypeConstructor::Sender
                    | super::IntrinsicTypeConstructor::Receiver,
                ..
            }) => ResourceType::Pure,
            Some(UnitTypeKind::Intrinsic {
                constructor:
                    super::IntrinsicTypeConstructor::Thread
                    | super::IntrinsicTypeConstructor::NetHandle
                    | super::IntrinsicTypeConstructor::FileHandle,
                ..
            }) => ResourceType::Resource,
            Some(UnitTypeKind::Intrinsic {
                constructor:
                    super::IntrinsicTypeConstructor::Box
                    | super::IntrinsicTypeConstructor::Rc
                    | super::IntrinsicTypeConstructor::Array
                    | super::IntrinsicTypeConstructor::List
                    | super::IntrinsicTypeConstructor::MutableList
                    | super::IntrinsicTypeConstructor::Map
                    | super::IntrinsicTypeConstructor::MutableMap,
                arguments,
            }) => ResourceType::Aggregate(arguments),
            Some(UnitTypeKind::Nullable(inner) | UnitTypeKind::EnumCase { root: inner, .. }) => {
                ResourceType::Inner(*inner)
            }
            Some(
                UnitTypeKind::Builtin(BuiltinType::Any)
                | UnitTypeKind::StaticSelf(_)
                | UnitTypeKind::Capability(_)
                | UnitTypeKind::Error
                | UnitTypeKind::Deferred(_),
            )
            | None => ResourceType::Unknown,
            Some(UnitTypeKind::Function { move_only, .. }) => ResourceType::Function {
                move_only: *move_only,
            },
            Some(UnitTypeKind::Builtin(_) | UnitTypeKind::IntegerLiteral(_)) => ResourceType::Pure,
        }
    }
}

/// A declaration's storage depends only on these finite parameter identities and storage facts.
/// Substitution composes dependencies, rather than creating potentially unbounded types such
/// as `Node<List<List<...>>>` for `Node<T>(next: Node<List<T>>?, item: T)`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ResourceSummary<P> {
    resource: bool,
    unknown: bool,
    stores_function: bool,
    parameters: BTreeSet<P>,
}

impl<P: Ord> ResourceSummary<P> {
    fn new(resource: bool, unknown: bool) -> Self {
        Self {
            resource,
            unknown,
            stores_function: false,
            parameters: BTreeSet::new(),
        }
    }

    fn merge(&mut self, other: Self) {
        self.resource |= other.resource;
        self.unknown |= other.unknown;
        self.stores_function |= other.stores_function;
        self.parameters.extend(other.parameters);
    }

    fn classification(&self) -> Option<bool> {
        if self.resource {
            Some(true)
        } else if self.unknown || !self.parameters.is_empty() {
            None
        } else {
            Some(false)
        }
    }
}

#[derive(Clone, Debug)]
struct ResourceNominal<T, P> {
    parameters: Vec<P>,
    fields: Vec<Option<T>>,
    resource: bool,
    unknown: bool,
}

enum ResourceType<'a, T, N, P> {
    Pure,
    /// SPEC-0915：编译器拥有的资源类型（`Thread<T>`），按词法作用域析构。
    Resource,
    Unknown,
    Function {
        move_only: bool,
    },
    Parameter(P),
    Inner(T),
    Aggregate(&'a [T]),
    Nominal(N, &'a [T]),
}

/// Memoized derived facts must not affect the immutable product's equality or debug output.
#[derive(Clone)]
pub(super) struct ResourceCache<T>(OnceLock<T>);

impl<T> ResourceCache<T> {
    pub(super) const fn new() -> Self {
        Self(OnceLock::new())
    }

    fn get_or_init(&self, initialize: impl FnOnce() -> T) -> &T {
        self.0.get_or_init(initialize)
    }
}

impl<T> PartialEq for ResourceCache<T> {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl<T> Eq for ResourceCache<T> {}

impl<T> fmt::Debug for ResourceCache<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ResourceCache")
    }
}

pub(super) type FileResourceClassifier = ResourceClassifier<TypeId, NominalId, SymbolId>;
pub(super) type UnitResourceClassifier =
    ResourceClassifier<UnitTypeId, DeclarationId, UnitSymbolId>;

#[derive(Clone, Debug)]
pub(super) struct ResourceClassifier<T, N, P> {
    nominals: BTreeMap<N, ResourceNominal<T, P>>,
    summaries: BTreeMap<N, ResourceSummary<P>>,
}

impl<T: Copy, N: Copy + Ord, P: Copy + Ord> ResourceClassifier<T, N, P> {
    fn new<'a>(
        nominals: BTreeMap<N, ResourceNominal<T, P>>,
        kind: impl Fn(T) -> ResourceType<'a, T, N, P>,
    ) -> Self
    where
        T: 'a,
    {
        let mut summaries = nominals
            .iter()
            .map(|(id, nominal)| (*id, ResourceSummary::new(nominal.resource, nominal.unknown)))
            .collect::<BTreeMap<_, _>>();
        // Every update adds a resource/unknown fact or a parameter dependency from the finite
        // source declarations. No generic environment expansion or recursion-depth budget is used.
        loop {
            let mut changed = false;
            for (id, nominal) in &nominals {
                let mut next = ResourceSummary::new(nominal.resource, nominal.unknown);
                for field in &nominal.fields {
                    next.merge(field.map_or_else(
                        || ResourceSummary::new(false, true),
                        |ty| summarize_resource(ty, &nominals, &summaries, &kind),
                    ));
                }
                if summaries.get(id) != Some(&next) {
                    summaries.insert(*id, next);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        Self {
            nominals,
            summaries,
        }
    }

    fn summary<'a>(
        &self,
        ty: T,
        kind: impl Fn(T) -> ResourceType<'a, T, N, P>,
    ) -> ResourceSummary<P>
    where
        T: 'a,
    {
        summarize_resource(ty, &self.nominals, &self.summaries, &kind)
    }
}

fn summarize_resource<'a, T: Copy + 'a, N: Copy + Ord, P: Copy + Ord>(
    ty: T,
    nominals: &BTreeMap<N, ResourceNominal<T, P>>,
    summaries: &BTreeMap<N, ResourceSummary<P>>,
    kind: &impl Fn(T) -> ResourceType<'a, T, N, P>,
) -> ResourceSummary<P> {
    match kind(ty) {
        ResourceType::Pure => ResourceSummary::new(false, false),
        ResourceType::Resource => ResourceSummary::new(true, false),
        ResourceType::Unknown => ResourceSummary::new(false, true),
        ResourceType::Function { move_only } => ResourceSummary {
            stores_function: true,
            ..ResourceSummary::new(false, move_only)
        },
        ResourceType::Parameter(parameter) => {
            let mut result = ResourceSummary::new(false, false);
            result.parameters.insert(parameter);
            result
        }
        ResourceType::Inner(inner) => summarize_resource(inner, nominals, summaries, kind),
        ResourceType::Aggregate(arguments) => {
            let mut result = ResourceSummary::new(false, false);
            for ty in arguments {
                result.merge(summarize_resource(*ty, nominals, summaries, kind));
            }
            result
        }
        ResourceType::Nominal(id, arguments) => {
            let (Some(nominal), Some(summary)) = (nominals.get(&id), summaries.get(&id)) else {
                return ResourceSummary::new(false, true);
            };
            let mut result = ResourceSummary::new(summary.resource, summary.unknown);
            result.stores_function = summary.stores_function;
            for parameter in &summary.parameters {
                let argument = nominal
                    .parameters
                    .iter()
                    .position(|formal| formal == parameter)
                    .and_then(|index| arguments.get(index));
                result.merge(argument.map_or_else(
                    || ResourceSummary::new(false, true),
                    |ty| summarize_resource(*ty, nominals, summaries, kind),
                ));
            }
            result
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        lexer::lex,
        name_resolution::{NameEnvironment, SymbolKind, resolve_names},
        parser::parse_file,
        source::SourceMap,
        type_checking::{BuiltinType, IntrinsicTypeConstructor, TypeEnvironment, check_types},
    };

    #[test]
    fn single_file_typed_resource_classification_marks_channel_endpoints_pure() {
        let source_text = "\
class Res(val id: Int) { deinit() { val seen: Int = id } }
value class BoxedRes(val item: Res)
class TxInt(val tx: Sender<Int>)
class RxInt(val rx: Receiver<Int>)
class TxRes(val tx: Sender<Res>)
class RxRes(val rx: Receiver<Res>)
class GenericTx<T>(val tx: Sender<T>)
class GenericRx<T>(val rx: Receiver<T>)
class ThreadInt(val worker: Thread<Int>)
class ThreadRes(val worker: Thread<Res>)
class BoxResOwner(val item: Box<BoxedRes>)
class RcResOwner(val item: Rc<Res>)
class ArrayResOwner(val item: Array<Res>)
class ListResOwner(val item: List<Res>)
class MutableListResOwner(val item: MutableList<Res>)
class MapResOwner(val item: Map<String, Res>)
class MutableMapResOwner(val item: MutableMap<String, Res>)
fun inspectView(view: View<Res>): Unit {}
";
        let mut sources = SourceMap::new();
        let source = sources
            .add_source("single-channel-resource.ko", source_text)
            .expect("source");
        let lexed = lex(&sources, source).expect("lex");
        let parsed = parse_file(&sources, &lexed).expect("parse");
        assert!(
            parsed.diagnostics().is_empty(),
            "{:?}",
            parsed.diagnostics()
        );

        let mut name_env = NameEnvironment::new();
        let builtins = [
            ("Int", BuiltinType::Int),
            ("String", BuiltinType::String),
            ("Unit", BuiltinType::Unit),
        ]
        .map(|(name, builtin)| (name_env.declare_type(name).expect("builtin"), builtin));
        let intrinsics = [
            ("Box", IntrinsicTypeConstructor::Box),
            ("Rc", IntrinsicTypeConstructor::Rc),
            ("Array", IntrinsicTypeConstructor::Array),
            ("List", IntrinsicTypeConstructor::List),
            ("MutableList", IntrinsicTypeConstructor::MutableList),
            ("Map", IntrinsicTypeConstructor::Map),
            ("MutableMap", IntrinsicTypeConstructor::MutableMap),
            ("View", IntrinsicTypeConstructor::View),
            ("Thread", IntrinsicTypeConstructor::Thread),
            ("Sender", IntrinsicTypeConstructor::Sender),
            ("Receiver", IntrinsicTypeConstructor::Receiver),
        ]
        .map(|(name, constructor)| (name_env.declare_type(name).expect("intrinsic"), constructor));
        let mut type_env = TypeEnvironment::new(&name_env);
        for (symbol, builtin) in builtins {
            type_env
                .bind_builtin(symbol, builtin)
                .expect("bind builtin");
        }
        for (symbol, constructor) in intrinsics {
            type_env
                .bind_intrinsic(symbol, constructor)
                .expect("bind intrinsic");
        }
        let resolution = resolve_names(&sources, &parsed, &name_env).expect("resolve");
        assert!(
            resolution.diagnostics().is_empty(),
            "{:?}",
            resolution.diagnostics()
        );
        let typed = check_types(&sources, &parsed, &resolution, &type_env).expect("check_types");
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());

        let expected: &[(&str, Option<bool>)] = &[
            ("Res", Some(true)),
            ("BoxedRes", Some(true)),
            ("TxInt", Some(false)),
            ("RxInt", Some(false)),
            ("TxRes", Some(false)),
            ("RxRes", Some(false)),
            ("GenericTx", Some(false)),
            ("GenericRx", Some(false)),
            ("ThreadInt", Some(true)),
            ("ThreadRes", Some(true)),
            ("BoxResOwner", Some(true)),
            ("RcResOwner", Some(true)),
            ("ArrayResOwner", Some(true)),
            ("ListResOwner", Some(true)),
            ("MutableListResOwner", Some(true)),
            ("MapResOwner", Some(true)),
            ("MutableMapResOwner", Some(true)),
        ];

        for &(name, expected_resource) in expected {
            let symbol = resolution
                .symbols()
                .iter()
                .find(|symbol| symbol.name() == name && symbol.kind() == SymbolKind::Classifier)
                .unwrap_or_else(|| panic!("missing nominal symbol {name}"))
                .id();
            let ty = typed
                .symbol_type(symbol)
                .unwrap_or_else(|| panic!("missing nominal type {name}"));
            assert_eq!(typed.is_resource_type(ty), expected_resource, "{name}");
        }
        let view_symbol = resolution
            .symbols()
            .iter()
            .find(|symbol| symbol.name() == "view" && symbol.kind() == SymbolKind::ValueParameter)
            .expect("missing view parameter")
            .id();
        let view_ty = typed.symbol_type(view_symbol).expect("missing view type");
        assert_eq!(typed.is_resource_type(view_ty), Some(false), "View<Res>");
    }
}
