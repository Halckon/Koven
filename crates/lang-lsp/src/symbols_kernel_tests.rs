use lang_frontend::name_resolution::{Namespace, SymbolKind as FrontSymbolKind};
use lsp_types::SymbolKind;

use super::symbols_kernel::{
    is_workspace_fallback_member_kind, map_symbol_kind, should_replace_declaration,
    should_replace_member_span,
};

#[test]
fn symbols_dedup_and_span_selection_behave_as_specified() {
    assert!(should_replace_declaration(None));
    assert!(should_replace_declaration(Some(Namespace::Value)));
    assert!(!should_replace_declaration(Some(Namespace::Type)));

    assert!(should_replace_member_span(None, 0));
    assert!(should_replace_member_span(Some(5), 6));
    assert!(!should_replace_member_span(Some(5), 5));
    assert!(!should_replace_member_span(Some(5), 4));
}

#[test]
fn symbols_kind_mapping_and_fallback_filter_match_contract() {
    assert_eq!(
        map_symbol_kind(FrontSymbolKind::Function),
        SymbolKind::FUNCTION
    );
    assert_eq!(
        map_symbol_kind(FrontSymbolKind::EnumVariant),
        SymbolKind::ENUM_MEMBER
    );
    assert_eq!(
        map_symbol_kind(FrontSymbolKind::Classifier),
        SymbolKind::CLASS
    );
    assert_eq!(
        map_symbol_kind(FrontSymbolKind::ValueParameter),
        SymbolKind::OBJECT
    );

    assert!(is_workspace_fallback_member_kind(SymbolKind::METHOD));
    assert!(is_workspace_fallback_member_kind(SymbolKind::ENUM_MEMBER));
    assert!(is_workspace_fallback_member_kind(SymbolKind::CONSTANT));
    assert!(!is_workspace_fallback_member_kind(SymbolKind::FIELD));
}
