//! Kani 有界模型检验 harness：验证 `symbols_kernel` 的去重保留策略、最外层 span 严格偏序与种类投影。

use lang_frontend::name_resolution::{Namespace, SymbolKind as FrontSymbolKind};
use lsp_types::SymbolKind;

use super::symbols_kernel::{
    is_workspace_fallback_member_kind, map_symbol_kind, should_replace_declaration,
    should_replace_member_span,
};

#[kani::proof]
fn verify_lsp_symbols_dedup_prefers_type_namespace() {
    assert!(should_replace_declaration(None));
    assert!(should_replace_declaration(Some(Namespace::Value)));
    assert!(!should_replace_declaration(Some(Namespace::Type)));
}

#[kani::proof]
fn verify_lsp_symbols_member_span_strict_order_full_usize() {
    let a: usize = kani::any();
    let b: usize = kani::any();
    let c: usize = kani::any();

    assert!(should_replace_member_span(None, a));
    // Irreflexive
    assert!(!should_replace_member_span(Some(a), a));
    // Asymmetric & transitive
    if should_replace_member_span(Some(a), b) {
        assert!(!should_replace_member_span(Some(b), a));
        if should_replace_member_span(Some(b), c) {
            assert!(should_replace_member_span(Some(a), c));
        }
    }
}

#[kani::proof]
fn verify_lsp_symbols_kind_projection_and_fallback_filter() {
    let tag: u8 = kani::any();
    let front = match tag % 9 {
        0 => FrontSymbolKind::Function,
        1 => FrontSymbolKind::Constant,
        2 => FrontSymbolKind::Variable,
        3 => FrontSymbolKind::Field,
        4 => FrontSymbolKind::EnumVariant,
        5 => FrontSymbolKind::Classifier,
        6 => FrontSymbolKind::TypeParameter,
        7 => FrontSymbolKind::ValueParameter,
        _ => FrontSymbolKind::LambdaParameter,
    };
    let lsp = map_symbol_kind(front);
    match front {
        FrontSymbolKind::Function => assert_eq!(lsp, SymbolKind::FUNCTION),
        FrontSymbolKind::Constant => assert_eq!(lsp, SymbolKind::CONSTANT),
        FrontSymbolKind::Variable => assert_eq!(lsp, SymbolKind::VARIABLE),
        FrontSymbolKind::Field => assert_eq!(lsp, SymbolKind::FIELD),
        FrontSymbolKind::EnumVariant => assert_eq!(lsp, SymbolKind::ENUM_MEMBER),
        FrontSymbolKind::Classifier => assert_eq!(lsp, SymbolKind::CLASS),
        FrontSymbolKind::TypeParameter => assert_eq!(lsp, SymbolKind::TYPE_PARAMETER),
        _ => assert_eq!(lsp, SymbolKind::OBJECT),
    }

    assert!(is_workspace_fallback_member_kind(SymbolKind::METHOD));
    assert!(is_workspace_fallback_member_kind(SymbolKind::ENUM_MEMBER));
    assert!(!is_workspace_fallback_member_kind(SymbolKind::FIELD));
    assert!(!is_workspace_fallback_member_kind(SymbolKind::CONSTANT));
}
