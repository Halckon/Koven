//! 内置类型（`String`）与内建泛型类型（`Array`/`List`/`MutableList`/`View`/`Map`/`MutableMap`/`Box`/`Rc`/`Thread`/`Sender`/`Receiver`）
//! 的成员目录，供补全、签名帮助与悬停共享。

use std::collections::{BTreeMap, BTreeSet};

use lang_frontend::{
    name_resolution::{CompilationUnitNames, DeclarationId, UnitSymbolId},
    type_checking::{
        BuiltinType, Capability, CompilationUnitTypes, IntrinsicTypeConstructor, NominalKind,
        UnitTypeId, UnitTypeKind, UnitTypeParameterBound,
    },
};
use lsp_types::{CompletionItem, CompletionItemKind};

use crate::ide_features::format_unit_type;

/// 内置或内建泛型类型成员的结构化描述。
pub(crate) struct IntrinsicMemberSpec {
    pub(crate) name: &'static str,
    pub(crate) is_method: bool,
    pub(crate) params: Vec<String>,
    pub(crate) result_type: String,
}

impl IntrinsicMemberSpec {
    fn field(name: &'static str, result_type: impl Into<String>) -> Self {
        Self {
            name,
            is_method: false,
            params: Vec::new(),
            result_type: result_type.into(),
        }
    }

    fn method(name: &'static str, params: Vec<String>, result_type: impl Into<String>) -> Self {
        Self {
            name,
            is_method: true,
            params,
            result_type: result_type.into(),
        }
    }

    pub(crate) fn completion_detail(&self) -> String {
        if self.is_method {
            format!("({}) -> {}", self.params.join(", "), self.result_type)
        } else {
            self.result_type.clone()
        }
    }
}

fn format_nullable(ty_str: &str) -> String {
    if ty_str.ends_with('?') {
        ty_str.to_owned()
    } else {
        format!("{ty_str}?")
    }
}

/// 返回给定类型（解包可空/`StaticSelf`/接口上界后）的内建/内置成员列表；名义类型返回空列表。
pub(crate) fn intrinsic_members_for_type(
    mut ty_id: UnitTypeId,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
) -> Vec<IntrinsicMemberSpec> {
    for _ in 0..8 {
        match typed.types().get(ty_id) {
            Some(
                UnitTypeKind::Nullable(inner)
                | UnitTypeKind::EnumCase { root: inner, .. }
                | UnitTypeKind::StaticSelf(inner),
            ) => ty_id = *inner,
            Some(UnitTypeKind::TypeParameter(sym)) => {
                if let Some(desc) = typed.signatures().type_parameter(*sym)
                    && let UnitTypeParameterBound::Interface(iface_ty) = desc.bound()
                {
                    ty_id = iface_ty;
                } else {
                    return Vec::new();
                }
            }
            Some(UnitTypeKind::Builtin(BuiltinType::String)) => {
                return vec![IntrinsicMemberSpec::method("clone", Vec::new(), "String")];
            }
            Some(UnitTypeKind::Intrinsic {
                constructor,
                arguments,
            }) => {
                return members_for_intrinsic(*constructor, arguments, typed, names);
            }
            _ => return Vec::new(),
        }
    }
    Vec::new()
}

/// Guide 12：顺序容器与 View 的首尾查询，仅元素 `Copyable` 时可用。
fn first_last_or_null(element: &str) -> [IntrinsicMemberSpec; 2] {
    ["firstOrNull", "lastOrNull"]
        .map(|name| IntrinsicMemberSpec::method(name, Vec::new(), format_nullable(element)))
}

fn members_for_intrinsic(
    constructor: IntrinsicTypeConstructor,
    arguments: &[UnitTypeId],
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
) -> Vec<IntrinsicMemberSpec> {
    let arg0 = || {
        arguments
            .first()
            .and_then(|&id| format_unit_type(id, typed, names))
            .unwrap_or_else(|| "T".to_owned())
    };
    let arg1 = || {
        arguments
            .get(1)
            .and_then(|&id| format_unit_type(id, typed, names))
            .unwrap_or_else(|| "V".to_owned())
    };

    let elem_is_copyable = arguments
        .first()
        .is_some_and(|&id| is_copyable_type(id, typed));
    let map_val_allows_get = arguments.get(1).is_some_and(|&id| {
        !matches!(typed.types().get(id), Some(UnitTypeKind::Nullable(_)))
            && is_copyable_type(id, typed)
    });

    match constructor {
        IntrinsicTypeConstructor::Array | IntrinsicTypeConstructor::List => {
            let elem = arg0();
            let mut members = vec![IntrinsicMemberSpec::field("size", "Int")];
            if elem_is_copyable {
                members.push(IntrinsicMemberSpec::method(
                    "getOrNull",
                    vec!["index: Int".to_owned()],
                    format_nullable(&elem),
                ));
                members.extend(first_last_or_null(&elem));
            }
            members
        }
        IntrinsicTypeConstructor::MutableList => {
            let elem = arg0();
            let mut members = vec![IntrinsicMemberSpec::field("size", "Int")];
            if elem_is_copyable {
                members.push(IntrinsicMemberSpec::method(
                    "getOrNull",
                    vec!["index: Int".to_owned()],
                    format_nullable(&elem),
                ));
                members.extend(first_last_or_null(&elem));
            }
            members.extend([
                IntrinsicMemberSpec::method("add", vec![format!("element: {elem}")], "Unit"),
                IntrinsicMemberSpec::method("clear", Vec::new(), "Unit"),
                IntrinsicMemberSpec::method(
                    "removeAt",
                    vec!["index: Int".to_owned()],
                    elem.clone(),
                ),
                IntrinsicMemberSpec::method("removeLast", Vec::new(), elem.clone()),
                IntrinsicMemberSpec::method("removeFirst", Vec::new(), elem.clone()),
                IntrinsicMemberSpec::method(
                    "insertAt",
                    vec!["index: Int".to_owned(), format!("element: {elem}")],
                    "Unit",
                ),
            ]);
            members
        }
        IntrinsicTypeConstructor::View => {
            let mut members = vec![IntrinsicMemberSpec::field("size", "Int")];
            if elem_is_copyable {
                members.extend(first_last_or_null(&arg0()));
            }
            members
        }
        IntrinsicTypeConstructor::Map | IntrinsicTypeConstructor::MutableMap => {
            let key = arg0();
            let val = arg1();
            let val_nullable = format_nullable(&val);
            let mut members = vec![IntrinsicMemberSpec::field("size", "Int")];
            if map_val_allows_get {
                members.push(IntrinsicMemberSpec::method(
                    "get",
                    vec![format!("key: {key}")],
                    val_nullable.clone(),
                ));
            }
            members.extend([
                IntrinsicMemberSpec::method("contains", vec![format!("key: {key}")], "Boolean"),
                IntrinsicMemberSpec::method(
                    "requireValue",
                    vec![format!("key: {key}")],
                    format!("borrow {val} from this"),
                ),
                IntrinsicMemberSpec::method(
                    "withValue",
                    vec![
                        format!("key: {key}"),
                        format!("action: (borrow {val}) -> Unit"),
                    ],
                    "Boolean",
                ),
            ]);
            if constructor == IntrinsicTypeConstructor::MutableMap {
                members.push(IntrinsicMemberSpec::method(
                    "put",
                    vec![format!("key: {key}"), format!("value: {val}")],
                    "Unit",
                ));
                members.push(IntrinsicMemberSpec::method(
                    "remove",
                    vec![format!("key: {key}")],
                    val_nullable,
                ));
                members.push(IntrinsicMemberSpec::method(
                    "consume",
                    Vec::new(),
                    format!("Map<{key}, {val}>"),
                ));
            }
            members
        }
        IntrinsicTypeConstructor::Box => {
            let elem = arg0();
            vec![
                IntrinsicMemberSpec::field("value", elem.clone()),
                IntrinsicMemberSpec::method("unbox", Vec::new(), elem),
            ]
        }
        IntrinsicTypeConstructor::Rc => {
            let elem = arg0();
            vec![
                IntrinsicMemberSpec::field("value", elem.clone()),
                IntrinsicMemberSpec::method("share", Vec::new(), format!("Rc<{elem}>")),
            ]
        }
        IntrinsicTypeConstructor::Thread => {
            let elem = arg0();
            vec![IntrinsicMemberSpec::method("join", Vec::new(), elem)]
        }
        IntrinsicTypeConstructor::Sender => {
            let elem = arg0();
            vec![
                IntrinsicMemberSpec::method("send", vec![format!("own value: {elem}")], "Boolean"),
                IntrinsicMemberSpec::method("clone", Vec::new(), format!("Sender<{elem}>")),
            ]
        }
        IntrinsicTypeConstructor::Receiver => {
            let elem = arg0();
            vec![IntrinsicMemberSpec::method(
                "receive",
                Vec::new(),
                format_nullable(&elem),
            )]
        }
        // SPEC-0927：release token 只在授权 net 源内可见，没有成员。
        IntrinsicTypeConstructor::NetHandle | IntrinsicTypeConstructor::FileHandle => Vec::new(),
    }
}

/// 将内置/内建泛型类型的成员添加到点补全候选集中。
pub(crate) fn add_intrinsic_member_completions(
    ty_id: UnitTypeId,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    prefix_lower: &str,
    items: &mut BTreeMap<String, CompletionItem>,
) {
    for member in intrinsic_members_for_type(ty_id, typed, names) {
        if !prefix_lower.is_empty() && !member.name.to_ascii_lowercase().starts_with(prefix_lower) {
            continue;
        }
        let (kind, rank) = if member.is_method {
            (CompletionItemKind::METHOD, "1")
        } else {
            (CompletionItemKind::FIELD, "0")
        };
        let detail = member.completion_detail();
        items
            .entry(member.name.to_owned())
            .or_insert_with(|| CompletionItem {
                label: member.name.to_owned(),
                kind: Some(kind),
                detail: Some(detail),
                sort_text: Some(format!("{rank}_{}", member.name)),
                ..CompletionItem::default()
            });
    }
}

/// 按前端 `CapabilityQuery::copyability_of` 规则判定给定类型是否为 `Copyable`。
pub(crate) fn is_copyable_type(ty_id: UnitTypeId, typed: &CompilationUnitTypes) -> bool {
    is_copyable_with(ty_id, typed, &BTreeMap::new(), &mut BTreeSet::new(), 0)
}

/// 在给定名义类型参数替换表下判定类型是否为 `Copyable`（供安全调用 `?.` 成员补全过滤复用）。
pub(crate) fn is_copyable_type_with_subst(
    ty_id: UnitTypeId,
    typed: &CompilationUnitTypes,
    subst: &BTreeMap<UnitSymbolId, UnitTypeId>,
) -> bool {
    is_copyable_with(ty_id, typed, subst, &mut BTreeSet::new(), 0)
}

fn is_copyable_with(
    ty_id: UnitTypeId,
    typed: &CompilationUnitTypes,
    subst: &BTreeMap<UnitSymbolId, UnitTypeId>,
    visiting: &mut BTreeSet<DeclarationId>,
    depth: usize,
) -> bool {
    if depth > 16 {
        return false;
    }
    match typed.types().get(ty_id) {
        Some(
            UnitTypeKind::Builtin(
                BuiltinType::Byte
                | BuiltinType::Short
                | BuiltinType::Int
                | BuiltinType::Long
                | BuiltinType::UByte
                | BuiltinType::UShort
                | BuiltinType::UInt
                | BuiltinType::ULong
                | BuiltinType::Float
                | BuiltinType::Double
                | BuiltinType::Boolean
                | BuiltinType::Char
                | BuiltinType::Unit
                | BuiltinType::Nothing
                | BuiltinType::IntRange
                | BuiltinType::LongRange,
            )
            | UnitTypeKind::IntegerLiteral(_),
        ) => true,
        Some(UnitTypeKind::Nullable(inner) | UnitTypeKind::EnumCase { root: inner, .. }) => {
            is_copyable_with(*inner, typed, subst, visiting, depth + 1)
        }
        Some(UnitTypeKind::TypeParameter(sym)) => {
            if let Some(&actual) = subst.get(sym) {
                return is_copyable_with(actual, typed, &BTreeMap::new(), visiting, depth + 1);
            }
            matches!(
                typed.signatures().type_parameter(*sym).map(|d| d.bound()),
                Some(UnitTypeParameterBound::Capability(Capability::Copyable))
            )
        }
        Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) => {
            if typed
                .signatures()
                .invalid_inline_nominals()
                .contains(declaration)
                || !visiting.insert(*declaration)
            {
                return false;
            }
            let res = typed
                .signatures()
                .declaration(*declaration)
                .and_then(|s| s.nominal())
                .is_some_and(|nominal| match nominal.kind() {
                    NominalKind::Class | NominalKind::Object | NominalKind::Interface => false,
                    NominalKind::ValueClass => {
                        let next_subst: BTreeMap<UnitSymbolId, UnitTypeId> = nominal
                            .type_parameters()
                            .iter()
                            .copied()
                            .zip(arguments.iter().copied())
                            .collect();
                        nominal.fields().iter().all(|f| {
                            is_copyable_with(f.ty(), typed, &next_subst, visiting, depth + 1)
                        })
                    }
                    NominalKind::EnumClass => {
                        let next_subst: BTreeMap<UnitSymbolId, UnitTypeId> = nominal
                            .type_parameters()
                            .iter()
                            .copied()
                            .zip(arguments.iter().copied())
                            .collect();
                        nominal.enum_cases().iter().all(|c| {
                            c.payloads().iter().all(|f| {
                                is_copyable_with(f.ty(), typed, &next_subst, visiting, depth + 1)
                            })
                        })
                    }
                });
            visiting.remove(declaration);
            res
        }
        _ => false,
    }
}
