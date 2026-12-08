use lang_frontend::name_resolution::SymbolKind;

use super::ide_features_kernel::{
    DeclHeaderScanState, DeclHeaderToken, is_inlay_hint_symbol_kind, position_in_range_coords,
    step_decl_header_scan, type_format_depth_exceeded,
};

#[test]
fn position_in_range_and_depth_guard_cover_boundaries() {
    assert!(position_in_range_coords((1, 0), (1, 0), (2, 5)));
    assert!(position_in_range_coords((2, 5), (1, 0), (2, 5)));
    assert!(!position_in_range_coords((2, 6), (1, 0), (2, 5)));
    assert!(!position_in_range_coords((1, 3), (2, 0), (1, 0)));

    assert!(!type_format_depth_exceeded(16));
    assert!(type_format_depth_exceeded(17));
    assert!(is_inlay_hint_symbol_kind(SymbolKind::Variable));
    assert!(is_inlay_hint_symbol_kind(SymbolKind::Constant));
    assert!(is_inlay_hint_symbol_kind(SymbolKind::DestructuringBinding));
    assert!(!is_inlay_hint_symbol_kind(SymbolKind::Function));
}

#[test]
fn decl_header_scan_stops_only_at_top_level_delimiters() {
    let mut s = DeclHeaderScanState::default();
    assert!(!step_decl_header_scan(
        &mut s,
        DeclHeaderToken::CallableOrTypeDeclKw
    ));
    assert!(!step_decl_header_scan(&mut s, DeclHeaderToken::LeftParen));
    assert!(!step_decl_header_scan(&mut s, DeclHeaderToken::Equal));
    assert!(!step_decl_header_scan(&mut s, DeclHeaderToken::RightParen));
    assert!(step_decl_header_scan(&mut s, DeclHeaderToken::Equal));

    let mut val_state = DeclHeaderScanState::default();
    assert!(!step_decl_header_scan(
        &mut val_state,
        DeclHeaderToken::ValueDeclKw
    ));
    assert!(!step_decl_header_scan(
        &mut val_state,
        DeclHeaderToken::Equal
    ));
    assert!(step_decl_header_scan(
        &mut val_state,
        DeclHeaderToken::NewlineTrivia
    ));
}
