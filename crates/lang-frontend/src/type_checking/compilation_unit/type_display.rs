//! 用户诊断中的类型拼写：只用源码名称，不输出内部编号或 Debug 结构（SPEC-1335）。

use std::collections::{BTreeMap, BTreeSet};

use super::{UnitTypeId, UnitTypeKind, UnitTypeTable};
use crate::{
    name_resolution::{
        CompilationUnitNames, DeclarationId, PackageIdentity, SourceUnitId, UnitDeclaration,
        UnitSymbolId,
    },
    type_checking::{Capability, IntrinsicTypeConstructor, ParameterMode},
};

/// 单个类型最多展开的节点数。类型表按结构共享，完整展开可随嵌套指数增长。
const MAX_TYPE_NODES: usize = 64;

/// 拼写同一条诊断里的一组类型；组内有不同类型重名时才加包名限定，同包重名（不同文件的
/// `private` 类型）再附逻辑路径。
///
/// 判定只看这一组类型，所以增删无关源码不会改变诊断文本。
pub(super) fn type_names<const N: usize>(
    types: &UnitTypeTable,
    names: &CompilationUnitNames,
    group: [UnitTypeId; N],
) -> [String; N] {
    let mut speller = TypeSpeller::new(types, names);
    // 第一遍只登记名称归属，第二遍才知道哪些名称需要限定。
    for ty in group {
        speller.spell_root(ty);
    }
    group.map(|ty| speller.spell_root(ty))
}

/// 与 [`type_names`] 相同的限定规则，用于只涉及声明本身的诊断。
pub(super) fn declaration_names(
    types: &UnitTypeTable,
    names: &CompilationUnitNames,
    group: &[DeclarationId],
) -> Vec<String> {
    let mut speller = TypeSpeller::new(types, names);
    for &declaration in group {
        speller.declaration(declaration);
    }
    group
        .iter()
        .map(|&declaration| {
            let (name, file) = speller.declaration(declaration);
            name + &file
        })
        .collect()
}

/// 拼写接口上界不满足（L0093）的 `(实际类型, 期望接口上界)`；
/// 除 `actual` 与 `expected` 本身外，还把 `actual` 已实现的接口以及出错文件内的同名声明登记为对照，
/// 避免同包不同文件的同名 `private interface` 在诊断中看不出区别。
pub(super) fn interface_bound_names(
    types: &UnitTypeTable,
    names: &CompilationUnitNames,
    actual: UnitTypeId,
    expected: UnitTypeId,
    actual_interfaces: &[UnitTypeId],
    primary: crate::source::Span,
) -> [String; 2] {
    let mut speller = TypeSpeller::new(types, names);
    speller.spell_root(actual);
    speller.spell_root(expected);
    for &interface in actual_interfaces {
        speller.spell_root(interface);
    }
    if let Some(primary_source) = names
        .index()
        .source_units()
        .iter()
        .find(|unit| unit.source_id() == primary.source_id())
        .map(|unit| unit.id())
    {
        let local_namesakes = names
            .index()
            .declarations()
            .iter()
            .filter(|decl| {
                decl.source_unit() == primary_source && speller.owners.contains_key(decl.name())
            })
            .map(|decl| (decl.name().to_owned(), decl.id()))
            .collect::<Vec<_>>();
        for (name, id) in local_namesakes {
            speller.note(&name, NameOwner::Declaration(id));
        }
    }
    [speller.spell_root(actual), speller.spell_root(expected)]
}

/// 一个源码名称实际指向的类型来源。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum NameOwner {
    BuiltIn,
    Declaration(DeclarationId),
    TypeParameter(UnitSymbolId),
}

struct TypeSpeller<'a> {
    types: &'a UnitTypeTable,
    names: &'a CompilationUnitNames,
    owners: BTreeMap<String, BTreeSet<NameOwner>>,
    remaining_nodes: usize,
}

impl<'a> TypeSpeller<'a> {
    fn new(types: &'a UnitTypeTable, names: &'a CompilationUnitNames) -> Self {
        Self {
            types,
            names,
            owners: BTreeMap::new(),
            remaining_nodes: 0,
        }
    }

    fn spell_root(&mut self, ty: UnitTypeId) -> String {
        self.remaining_nodes = MAX_TYPE_NODES;
        self.spell(ty)
    }

    fn spell(&mut self, ty: UnitTypeId) -> String {
        let Some(remaining) = self.remaining_nodes.checked_sub(1) else {
            return "...".to_owned();
        };
        self.remaining_nodes = remaining;
        let types = self.types;
        match types.get(ty) {
            Some(UnitTypeKind::Builtin(builtin)) => self.built_in(builtin.name()),
            Some(UnitTypeKind::Nullable(inner)) => {
                let text = self.spell(*inner);
                if matches!(types.get(*inner), Some(UnitTypeKind::Function { .. })) {
                    format!("({text})?")
                } else {
                    format!("{text}?")
                }
            }
            Some(UnitTypeKind::Function {
                move_only,
                parameters,
                return_type,
            }) => {
                let parameters = parameters
                    .iter()
                    .map(|parameter| {
                        let mode = match parameter.mode() {
                            ParameterMode::Value => "own ",
                            ParameterMode::Borrow => "",
                            ParameterMode::Inout => "inout ",
                        };
                        format!("{mode}{}", self.spell(parameter.ty()))
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                let prefix = if *move_only { "move " } else { "" };
                format!("{prefix}({parameters}) -> {}", self.spell(*return_type))
            }
            Some(UnitTypeKind::Nominal {
                declaration,
                arguments,
            }) => {
                let (base, file) = self.declaration(*declaration);
                self.with_arguments(base, arguments) + &file
            }
            Some(UnitTypeKind::Intrinsic {
                constructor,
                arguments,
            }) => {
                let base = self.built_in(intrinsic_name(*constructor));
                self.with_arguments(base, arguments)
            }
            // case type 的源码写法是 `Root.Case<...>`；只写 root 会得到自相矛盾的 label。
            Some(UnitTypeKind::EnumCase { case, root }) => match types.get(*root) {
                Some(UnitTypeKind::Nominal {
                    declaration,
                    arguments,
                }) => {
                    let (base, file) = self.declaration(*declaration);
                    let base = format!("{base}.{}", self.symbol(*case));
                    self.with_arguments(base, arguments) + &file
                }
                _ => self.symbol(*case),
            },
            Some(UnitTypeKind::TypeParameter(symbol)) => {
                let name = self.symbol(*symbol);
                self.note(&name, NameOwner::TypeParameter(*symbol));
                name
            }
            Some(UnitTypeKind::StaticSelf(_)) => "Self".to_owned(),
            Some(UnitTypeKind::Capability(capability)) => {
                self.built_in(capability_name(*capability))
            }
            Some(UnitTypeKind::IntegerLiteral(_)) => "integer literal".to_owned(),
            Some(UnitTypeKind::Deferred(_)) => "<unresolved>".to_owned(),
            Some(UnitTypeKind::Error) | None => "<error>".to_owned(),
        }
    }

    fn with_arguments(&mut self, base: String, arguments: &[UnitTypeId]) -> String {
        if arguments.is_empty() {
            return base;
        }
        let arguments = arguments
            .iter()
            .map(|&argument| self.spell(argument))
            .collect::<Vec<_>>()
            .join(", ");
        format!("{base}<{arguments}>")
    }

    /// 登记名称归属，返回该名称目前是否指向多个类型。
    fn note(&mut self, name: &str, owner: NameOwner) -> bool {
        let owners = self.owners.entry(name.to_owned()).or_default();
        owners.insert(owner);
        owners.len() > 1
    }

    /// 用户类型可以遮蔽内建类型名；内建类型没有包名，重名时直接注明。
    fn built_in(&mut self, name: &str) -> String {
        if self.note(name, NameOwner::BuiltIn) {
            format!("built-in {name}")
        } else {
            name.to_owned()
        }
    }

    /// 返回 `(限定名, 文件后缀)`；后缀写在类型实参之后，仅同包重名时非空。
    fn declaration(&mut self, declaration: DeclarationId) -> (String, String) {
        let index = self.names.index();
        let Some(record) = index.declarations().get(declaration.index()) else {
            return ("<error>".to_owned(), String::new());
        };
        let ambiguous = self.note(record.name(), NameOwner::Declaration(declaration));
        let package = index
            .packages()
            .iter()
            .find(|package| package.id() == record.package())
            .map(|package| package.identity());
        let name = match package {
            Some(PackageIdentity::Named(package)) if ambiguous && !package.is_default() => {
                format!("{}.{}", package.segments().join("."), record.name())
            }
            _ => record.name().to_owned(),
        };
        (name, self.file_suffix(record))
    }

    /// 同包重名的类型来自不同文件，用逻辑路径区分；不同 root 的逻辑路径相同时再加 root。
    fn file_suffix(&self, record: &UnitDeclaration) -> String {
        let index = self.names.index();
        let key = |unit: SourceUnitId| index.source_units()[unit.index()].key();
        let namesakes = self
            .owners
            .get(record.name())
            .into_iter()
            .flatten()
            .filter_map(|owner| match owner {
                NameOwner::Declaration(id) => index.declarations().get(id.index()),
                NameOwner::BuiltIn | NameOwner::TypeParameter(_) => None,
            })
            .filter(|other| {
                other.package() == record.package() && other.source_unit() != record.source_unit()
            })
            .map(|other| key(other.source_unit()).logical_path())
            .collect::<Vec<_>>();
        let own = key(record.source_unit());
        let (false, Some(path)) = (namesakes.is_empty(), own.logical_path()) else {
            return String::new();
        };
        match own.root() {
            Some(root) if namesakes.contains(&Some(path)) => {
                format!(" ({}:{})", root.as_str(), path.as_str())
            }
            _ => format!(" ({})", path.as_str()),
        }
    }

    fn symbol(&self, symbol: UnitSymbolId) -> String {
        self.names
            .source_units()
            .get(symbol.source_unit().index())
            .and_then(|unit| unit.resolution().symbols().get(symbol.symbol().index()))
            .map_or_else(|| "<error>".to_owned(), |symbol| symbol.name().to_owned())
    }
}

const fn intrinsic_name(constructor: IntrinsicTypeConstructor) -> &'static str {
    match constructor {
        IntrinsicTypeConstructor::Box => "Box",
        IntrinsicTypeConstructor::Rc => "Rc",
        IntrinsicTypeConstructor::Array => "Array",
        IntrinsicTypeConstructor::List => "List",
        IntrinsicTypeConstructor::MutableList => "MutableList",
        IntrinsicTypeConstructor::Map => "Map",
        IntrinsicTypeConstructor::MutableMap => "MutableMap",
        IntrinsicTypeConstructor::View => "View",
        IntrinsicTypeConstructor::Thread => "Thread",
        IntrinsicTypeConstructor::Sender => "Sender",
        IntrinsicTypeConstructor::Receiver => "Receiver",
        IntrinsicTypeConstructor::NetHandle => "NetHandle",
        IntrinsicTypeConstructor::FileHandle => "FileHandle",
    }
}

const fn capability_name(capability: Capability) -> &'static str {
    match capability {
        Capability::Copyable => "Copyable",
        Capability::Transferable => "Transferable",
        Capability::Hashable => "Hashable",
        Capability::Equatable => "Equatable",
        Capability::Comparable => "Comparable",
    }
}
