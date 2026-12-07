//! `symbols` 共享纯内核：声明命名空间去重策略、LSP 符号种类投影与成员外层 span 选择。
//!
//! 本模块仅包含零堆分配纯函数，供 `symbols.rs` 生产路径、单元测试与 Kani 有界验证共享。

use lang_frontend::name_resolution::{Namespace, SymbolKind as FrontSymbolKind};
use lsp_types::SymbolKind;

/// 同一 `(source_unit, start, end)` 声明去重规则：
/// 已有条目处于 `Namespace::Type` 时保留不替换（以保留成员树），否则替换。
#[inline]
pub(crate) const fn should_replace_declaration(existing_namespace: Option<Namespace>) -> bool {
    !matches!(existing_namespace, Some(Namespace::Type))
}

/// 在 `find_member_item_span` 中优先选择严格更长的外层声明 span（如 `Item::Modified`）。
#[inline]
pub(crate) const fn should_replace_member_span(
    best_len: Option<usize>,
    candidate_len: usize,
) -> bool {
    match best_len {
        None => true,
        Some(best) => candidate_len > best,
    }
}

/// 将前端 `FrontSymbolKind` 投影为 LSP `SymbolKind`。
#[inline]
pub(crate) const fn map_symbol_kind(kind: FrontSymbolKind) -> SymbolKind {
    match kind {
        FrontSymbolKind::Function => SymbolKind::FUNCTION,
        FrontSymbolKind::Constant => SymbolKind::CONSTANT,
        FrontSymbolKind::Variable => SymbolKind::VARIABLE,
        FrontSymbolKind::Field => SymbolKind::FIELD,
        FrontSymbolKind::EnumVariant => SymbolKind::ENUM_MEMBER,
        FrontSymbolKind::Classifier => SymbolKind::CLASS,
        FrontSymbolKind::TypeParameter => SymbolKind::TYPE_PARAMETER,
        _ => SymbolKind::OBJECT,
    }
}

/// 判断 AST 回退成员种类是否应纳入 `workspace/symbol` 结果（方法、枚举变体与伴生常量）。
#[inline]
pub(crate) const fn is_workspace_fallback_member_kind(kind: SymbolKind) -> bool {
    matches!(
        kind,
        SymbolKind::METHOD | SymbolKind::ENUM_MEMBER | SymbolKind::CONSTANT
    )
}
