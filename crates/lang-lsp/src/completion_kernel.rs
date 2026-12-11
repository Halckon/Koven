//! `completion` 共享纯内核：符号补全种类映射、Snippet 插入决策、成员可见性门禁与同包排序权重。
//!
//! 本模块仅包含零堆分配纯函数，供 `completion.rs` 生产路径、单元测试与 Kani 有界验证共享。

use lang_frontend::name_resolution::{DeclarationVisibility, SymbolKind as FrontSymbolKind};
use lsp_types::CompletionItemKind;

/// 补全项 Snippet 插入决策。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CompletionSnippetAction {
    /// 不改写为 Snippet。
    KeepPlain,
    /// 无参调用：`name()`。
    EmptyParens,
    /// 带参调用：`name($1)`。
    PlaceholderArg,
}

/// 在启用 `snippet_support` 时，判定是否应为补全项生成 Snippet 文本。
#[inline]
pub(crate) const fn classify_completion_snippet(
    kind: Option<CompletionItemKind>,
    has_insert_text: bool,
    empty_params: bool,
) -> CompletionSnippetAction {
    if has_insert_text {
        return CompletionSnippetAction::KeepPlain;
    }
    match kind {
        Some(CompletionItemKind::FUNCTION | CompletionItemKind::METHOD) => {
            if empty_params {
                CompletionSnippetAction::EmptyParens
            } else {
                CompletionSnippetAction::PlaceholderArg
            }
        }
        _ => CompletionSnippetAction::KeepPlain,
    }
}

/// 判断成员在当前位置是否可见（声明内部全部可见，外部拒绝 `Private`）。
#[inline]
pub(crate) const fn member_accessible(
    inside_decl: bool,
    visibility: DeclarationVisibility,
) -> bool {
    inside_decl || !matches!(visibility, DeclarationVisibility::Private)
}

/// 判断顶层声明在当前文件是否可访问（同文件全可见，跨文件仅 `Public | Internal`）。
#[inline]
pub(crate) const fn top_level_accessible(
    same_unit: bool,
    visibility: DeclarationVisibility,
) -> bool {
    same_unit
        || matches!(
            visibility,
            DeclarationVisibility::Public | DeclarationVisibility::Internal
        )
}

/// 顶层声明排序前缀：同包 `"1"` 优先于跨包 `"2"`。
#[inline]
pub(crate) const fn declaration_rank_tag(same_package: bool) -> &'static str {
    if same_package { "1" } else { "2" }
}

/// 将前端 `FrontSymbolKind` 投影为 LSP `CompletionItemKind`。
#[inline]
pub(crate) const fn map_completion_kind(kind: FrontSymbolKind) -> CompletionItemKind {
    match kind {
        FrontSymbolKind::Function => CompletionItemKind::FUNCTION,
        FrontSymbolKind::Constant => CompletionItemKind::CONSTANT,
        FrontSymbolKind::Variable
        | FrontSymbolKind::ValueParameter
        | FrontSymbolKind::ForBinding
        | FrontSymbolKind::LambdaParameter
        | FrontSymbolKind::DestructuringBinding => CompletionItemKind::VARIABLE,
        FrontSymbolKind::Field => CompletionItemKind::FIELD,
        FrontSymbolKind::EnumVariant => CompletionItemKind::ENUM_MEMBER,
        FrontSymbolKind::Classifier | FrontSymbolKind::ObjectValue => CompletionItemKind::CLASS,
        FrontSymbolKind::TypeParameter => CompletionItemKind::TYPE_PARAMETER,
        _ => CompletionItemKind::TEXT,
    }
}

/// 除 `BuiltinType::ALL` 外，由 `standard_environments()` 预声明的能力与内建泛型类型构造器。
pub(crate) const BUILTIN_CAPABILITIES_AND_INTRINSICS: &[&str] = &[
    "Array",
    "Box",
    "Copyable",
    "Equatable",
    "Comparable",
    "Hashable",
    "List",
    "Map",
    "MutableList",
    "MutableMap",
    "Rc",
    "Transferable",
    "View",
];

pub(crate) const BUILTIN_FUNCTIONS: &[(&str, &str)] = &[
    ("println", "(value: String) -> Unit"),
    ("error", "(message: String) -> Nothing"),
    ("listOf", "(vararg elements: T) -> List<T>"),
    ("mutableListOf", "(vararg elements: T) -> MutableList<T>"),
    ("mapOf", "(vararg entries: Pair<K, V>) -> Map<K, V>"),
    (
        "mutableMapOf",
        "(vararg entries: Pair<K, V>) -> MutableMap<K, V>",
    ),
    ("arrayOf", "(vararg elements: T) -> Array<T>"),
    ("replace", "(inout place: T, own value: T) -> T"),
    ("swap", "(inout a: T, inout b: T) -> Unit"),
    ("rangeView", "(range: IntRange) -> View<Int>"),
    ("textByteLength", "(text: String) -> Int"),
    ("textByteAt", "(text: String, index: Int) -> UByte"),
    ("textUtf8ErrorOffset", "(bytes: Array<UByte>) -> Int"),
    ("textCopyBytes", "(bytes: Array<UByte>) -> String"),
    (
        "textCopySlice",
        "(text: String, start: Int, end: Int) -> String",
    ),
];
