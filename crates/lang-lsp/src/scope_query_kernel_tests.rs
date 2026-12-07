use lang_frontend::{
    lexer::{LexemeKind, Symbol, TokenKind},
    name_resolution::SymbolKind as FrontSymbolKind,
};

use super::scope_query_kernel::{
    AngleScanToken, classify_angle_scan_token, is_visible_local_symbol_kind,
    replace_span_bounds_valid, should_replace_best_expr, span_contains_offset,
    step_angle_brackets_backwards,
};

#[test]
fn best_expr_order_prefers_exact_start_then_longer_span() {
    assert!(should_replace_best_expr(None, false, 1));
    assert!(should_replace_best_expr(Some((false, 100)), true, 1));
    assert!(!should_replace_best_expr(Some((true, 1)), false, 100));
    assert!(should_replace_best_expr(Some((true, 4)), true, 5));
    assert!(!should_replace_best_expr(Some((true, 4)), true, 4));
}

#[test]
fn angle_brackets_and_bounds_match_expected_rules() {
    assert!(replace_span_bounds_valid(2, 5, 5));
    assert!(!replace_span_bounds_valid(6, 5, 10));
    assert!(span_contains_offset(2, 5, 2));
    assert!(span_contains_offset(2, 5, 5));
    assert!(!span_contains_offset(2, 5, 6));

    assert_eq!(
        classify_angle_scan_token(LexemeKind::Token(TokenKind::Symbol(Symbol::Greater))),
        AngleScanToken::Greater
    );
    assert_eq!(
        classify_angle_scan_token(LexemeKind::Token(TokenKind::Symbol(Symbol::Semicolon))),
        AngleScanToken::Disallowed
    );
    assert_eq!(
        step_angle_brackets_backwards(1, AngleScanToken::Less),
        Some(0)
    );
    assert_eq!(
        step_angle_brackets_backwards(1, AngleScanToken::Disallowed),
        None
    );
    assert!(is_visible_local_symbol_kind(FrontSymbolKind::Variable));
    assert!(is_visible_local_symbol_kind(
        FrontSymbolKind::DestructuringBinding
    ));
    assert!(!is_visible_local_symbol_kind(FrontSymbolKind::Field));
}
