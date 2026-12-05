//! Kani 有界模型检验 harness：验证 `ide_features_kernel` 的范围包含、深度守卫与声明头扫描状态机。

use super::ide_features_kernel::{
    DeclHeaderScanState, DeclHeaderToken, position_in_range_coords, step_decl_header_scan,
    type_format_depth_exceeded,
};

fn any_decl_header_token() -> DeclHeaderToken {
    match kani::any::<u8>() % 11 {
        0 => DeclHeaderToken::ValueDeclKw,
        1 => DeclHeaderToken::CallableOrTypeDeclKw,
        2 => DeclHeaderToken::LeftParen,
        3 => DeclHeaderToken::RightParen,
        4 => DeclHeaderToken::Less,
        5 => DeclHeaderToken::Greater,
        6 => DeclHeaderToken::LeftBrace,
        7 => DeclHeaderToken::Equal,
        8 => DeclHeaderToken::Semicolon,
        9 => DeclHeaderToken::NewlineTrivia,
        _ => DeclHeaderToken::Other,
    }
}

#[kani::proof]
fn verify_lsp_ide_position_in_range_endpoints_and_inverted() {
    let pos: (u32, u32) = (kani::any(), kani::any());
    let start: (u32, u32) = (kani::any(), kani::any());
    let end: (u32, u32) = (kani::any(), kani::any());

    if start <= end {
        assert!(position_in_range_coords(start, start, end));
        assert!(position_in_range_coords(end, start, end));
    } else {
        assert!(!position_in_range_coords(pos, start, end));
    }
}

#[kani::proof]
fn verify_lsp_ide_type_format_depth_guard_full_usize() {
    let depth: usize = kani::any();
    assert_eq!(type_format_depth_exceeded(depth), depth > 16);
}

#[kani::proof]
fn verify_lsp_ide_decl_header_scan_nested_never_stops() {
    let paren: usize = kani::any();
    let angle: usize = kani::any();
    let is_value_decl: bool = kani::any();
    let seen_decl_kw: bool = kani::any();
    kani::assume(paren < usize::MAX);
    kani::assume(angle < usize::MAX);

    let mut state = DeclHeaderScanState {
        paren,
        angle,
        is_value_decl,
        seen_decl_kw,
    };
    let tok = any_decl_header_token();
    let top = state.at_top_level();
    let stopped = step_decl_header_scan(&mut state, tok);

    if !top {
        assert!(!stopped);
    }
    if tok == DeclHeaderToken::LeftBrace && top {
        assert!(stopped);
    }
    if tok == DeclHeaderToken::Equal && top {
        assert_eq!(stopped, !is_value_decl);
    }
    if tok == DeclHeaderToken::NewlineTrivia && top {
        assert_eq!(stopped, is_value_decl);
    }
}
