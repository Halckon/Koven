//! Kani 有界模型检验 harness：验证 `semantic_tokens_kernel` 的 delta 编码、差异窗口与符号分类。

use lang_frontend::{name_resolution::SymbolKind as FrontSymbolKind, type_checking::NominalKind};

use super::semantic_tokens_kernel::{
    MOD_READONLY, MOD_STATIC, TT_CLASS, TT_ENUM, TT_ENUM_MEMBER, TT_INTERFACE, TT_PARAMETER,
    TT_PROPERTY, TT_TYPE_PARAMETER, TT_VARIABLE, delta_encode_step, diff_token_window,
    local_symbol_token_class, nominal_kind_token_type,
};

#[kani::proof]
fn verify_lsp_semantic_delta_encode_step_full_u32() {
    let has_prev: bool = kani::any();
    let prev_line: u32 = kani::any();
    let prev_col: u32 = kani::any();
    let prev_end: u32 = kani::any();
    let prev = has_prev.then_some((prev_line, prev_col, prev_end));
    let line: u32 = kani::any();
    let col: u32 = kani::any();
    let length: u32 = kani::any();

    let res = delta_encode_step(prev, line, col, length);
    if length == 0 || col.checked_add(length).is_none() {
        assert_eq!(res, None);
    } else if let Some((pl, pc, pe)) = prev {
        if line < pl || (line == pl && (col < pe || col < pc)) {
            assert_eq!(res, None);
        } else if line == pl {
            assert_eq!(res, Some((0, col - pc, (line, col, col + length))));
        } else {
            assert_eq!(res, Some((line - pl, col, (line, col, col + length))));
        }
    } else {
        assert_eq!(res, Some((line, col, (line, col, col + length))));
    }
}

#[kani::proof]
fn verify_lsp_semantic_diff_token_window_full_usize() {
    let prev_len: usize = kani::any();
    let next_len: usize = kani::any();
    let prefix: usize = kani::any();
    let suffix: usize = kani::any();
    kani::assume(prev_len <= usize::MAX / 5);
    kani::assume(next_len <= usize::MAX / 5);

    let res = diff_token_window(prev_len, next_len, prefix, suffix);
    if prefix <= prev_len
        && prefix <= next_len
        && suffix <= prev_len - prefix
        && suffix <= next_len - prefix
    {
        let (start_slot, delete_slots, ins_start, ins_end) = res.expect("valid window");
        assert_eq!(start_slot, prefix * 5);
        assert_eq!(delete_slots, (prev_len - prefix - suffix) * 5);
        assert_eq!(ins_start, prefix);
        assert_eq!(ins_end, next_len - suffix);
        assert!(ins_start <= ins_end);
        assert!(ins_end <= next_len);
    } else {
        assert_eq!(res, None);
    }
}

#[kani::proof]
fn verify_lsp_semantic_nominal_and_local_symbol_exhaustive() {
    let nominal_tag: u8 = kani::any();
    kani::assume(nominal_tag < 5);
    let nominal = match nominal_tag {
        0 => NominalKind::Class,
        1 => NominalKind::ValueClass,
        2 => NominalKind::Interface,
        3 => NominalKind::EnumClass,
        _ => NominalKind::Object,
    };
    let tt = nominal_kind_token_type(nominal);
    #[deny(unreachable_patterns)]
    let expected_tt = match nominal {
        NominalKind::Interface => TT_INTERFACE,
        NominalKind::EnumClass => TT_ENUM,
        NominalKind::Class | NominalKind::ValueClass | NominalKind::Object => TT_CLASS,
    };
    assert_eq!(tt, expected_tt);

    let sym_tag: u8 = kani::any();
    kani::assume(sym_tag < 11);
    let is_mutable: bool = kani::any();
    let sym = match sym_tag {
        0 => FrontSymbolKind::Function,
        1 => FrontSymbolKind::Classifier,
        2 => FrontSymbolKind::Constant,
        3 => FrontSymbolKind::Variable,
        4 => FrontSymbolKind::ValueParameter,
        5 => FrontSymbolKind::LambdaParameter,
        6 => FrontSymbolKind::TypeParameter,
        7 => FrontSymbolKind::ForBinding,
        8 => FrontSymbolKind::Field,
        9 => FrontSymbolKind::EnumVariant,
        _ => FrontSymbolKind::DestructuringBinding,
    };
    let actual = local_symbol_token_class(sym, is_mutable);
    let expected = match sym {
        FrontSymbolKind::ValueParameter | FrontSymbolKind::LambdaParameter => {
            Some((TT_PARAMETER, 0))
        }
        FrontSymbolKind::TypeParameter => Some((TT_TYPE_PARAMETER, 0)),
        FrontSymbolKind::ForBinding
        | FrontSymbolKind::DestructuringBinding
        | FrontSymbolKind::Constant => Some((TT_VARIABLE, MOD_READONLY)),
        FrontSymbolKind::Variable => Some((TT_VARIABLE, if is_mutable { 0 } else { MOD_READONLY })),
        FrontSymbolKind::Field => Some((TT_PROPERTY, if is_mutable { 0 } else { MOD_READONLY })),
        FrontSymbolKind::EnumVariant => Some((TT_ENUM_MEMBER, MOD_STATIC)),
        FrontSymbolKind::Function | FrontSymbolKind::Classifier => None,
        _ => None,
    };
    assert_eq!(actual, expected);
}
