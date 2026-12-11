//! 内置类型（`String`）与内建泛型类型（`Array`/`List`/`MutableList`/`View`/`Map`/`MutableMap`/`Box`/`Rc`/`Thread`/`Sender`/`Receiver`）
//! 的成员目录，供补全、签名帮助与悬停共享。

use std::collections::BTreeMap;

use lang_frontend::{
    name_resolution::CompilationUnitNames,
    type_checking::{
        BuiltinType, CompilationUnitTypes, IntrinsicTypeConstructor, UnitTypeId, UnitTypeKind,
        UnitTypeParameterBound,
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

    match constructor {
        IntrinsicTypeConstructor::Array | IntrinsicTypeConstructor::List => {
            let elem = arg0();
            vec![
                IntrinsicMemberSpec::field("size", "Int"),
                IntrinsicMemberSpec::method(
                    "getOrNull",
                    vec!["index: Int".to_owned()],
                    format_nullable(&elem),
                ),
            ]
        }
        IntrinsicTypeConstructor::MutableList => {
            let elem = arg0();
            vec![
                IntrinsicMemberSpec::field("size", "Int"),
                IntrinsicMemberSpec::method(
                    "getOrNull",
                    vec!["index: Int".to_owned()],
                    format_nullable(&elem),
                ),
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
            ]
        }
        IntrinsicTypeConstructor::View => vec![IntrinsicMemberSpec::field("size", "Int")],
        IntrinsicTypeConstructor::Map | IntrinsicTypeConstructor::MutableMap => {
            let key = arg0();
            let val = arg1();
            let val_nullable = format_nullable(&val);
            let mut members = vec![
                IntrinsicMemberSpec::field("size", "Int"),
                IntrinsicMemberSpec::method(
                    "get",
                    vec![format!("key: {key}")],
                    val_nullable.clone(),
                ),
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
                        format!("body: ({val_nullable}) -> R"),
                    ],
                    "R",
                ),
            ];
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
