use lang_frontend::{name_resolution::SymbolKind as FrontSymbolKind, type_checking::NominalKind};

use super::semantic_tokens_kernel::{
    MOD_READONLY, MOD_STATIC, TT_CLASS, TT_ENUM, TT_ENUM_MEMBER, TT_INTERFACE, TT_PARAMETER,
    TT_PROPERTY, TT_VARIABLE, delta_encode_step, diff_token_window, local_symbol_token_class,
    nominal_kind_token_type,
};

#[test]
fn delta_encode_step_handles_first_same_line_new_line_and_overlap() {
    assert_eq!(delta_encode_step(None, 2, 4, 3), Some((2, 4, (2, 4, 7))));
    assert_eq!(delta_encode_step(None, 2, 4, 0), None);
    assert_eq!(
        delta_encode_step(Some((2, 4, 7)), 2, 6, 2),
        None,
        "overlapping same-line token must be skipped"
    );
    assert_eq!(
        delta_encode_step(Some((2, 4, 7)), 2, 7, 2),
        Some((0, 3, (2, 7, 9)))
    );
    assert_eq!(
        delta_encode_step(Some((2, 4, 7)), 5, 1, 4),
        Some((3, 1, (5, 1, 5)))
    );
}

#[test]
fn diff_token_window_and_classifications_match_contract() {
    assert_eq!(diff_token_window(5, 7, 2, 1), Some((10, 10, 2, 6)));
    assert_eq!(diff_token_window(3, 3, 2, 2), None);
    assert_eq!(
        nominal_kind_token_type(NominalKind::Interface),
        TT_INTERFACE
    );
    assert_eq!(nominal_kind_token_type(NominalKind::EnumClass), TT_ENUM);
    assert_eq!(nominal_kind_token_type(NominalKind::Object), TT_CLASS);
    assert_eq!(
        local_symbol_token_class(FrontSymbolKind::Variable, false),
        Some((TT_VARIABLE, MOD_READONLY))
    );
    assert_eq!(
        local_symbol_token_class(FrontSymbolKind::Variable, true),
        Some((TT_VARIABLE, 0))
    );
    assert_eq!(
        local_symbol_token_class(FrontSymbolKind::DestructuringBinding, false),
        Some((TT_VARIABLE, MOD_READONLY))
    );
    assert_eq!(
        local_symbol_token_class(FrontSymbolKind::Field, false),
        Some((TT_PROPERTY, MOD_READONLY))
    );
    assert_eq!(
        local_symbol_token_class(FrontSymbolKind::Field, true),
        Some((TT_PROPERTY, 0))
    );
    assert_eq!(
        local_symbol_token_class(FrontSymbolKind::EnumVariant, false),
        Some((TT_ENUM_MEMBER, MOD_STATIC))
    );
    assert_eq!(
        local_symbol_token_class(FrontSymbolKind::LambdaParameter, false),
        Some((TT_PARAMETER, 0))
    );
}
