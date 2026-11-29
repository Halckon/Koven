use super::numeric_and_words::{
    DigitScanState, FIXED_SYMBOLS, classify_decimal_numeric_kind, classify_radix_integer_suffix,
    compound_word_symbol, fixed_symbol, is_identifier_continue, is_identifier_start, keyword,
    reserved_word,
};
use super::{
    FloatLiteralSuffix, IntegerLiteralSuffix, InvalidKind, LexemeKind, Symbol, TokenKind, lex,
};
use crate::source::SourceMap;

#[test]
fn digit_scan_state_and_suffix_classifiers_match_contract() {
    let valid = DigitScanState::INITIAL
        .step_digit()
        .step_underscore()
        .step_digit();
    assert!(valid.finish_valid());

    let leading_us = DigitScanState::INITIAL.step_underscore().step_digit();
    assert!(!leading_us.finish_valid());

    let trailing_us = DigitScanState::INITIAL.step_digit().step_underscore();
    assert!(!trailing_us.finish_valid());

    let double_us = DigitScanState::INITIAL
        .step_digit()
        .step_underscore()
        .step_underscore()
        .step_digit();
    assert!(!double_us.finish_valid());

    assert_eq!(
        classify_radix_integer_suffix(Some(b'u'), Some(b'L')),
        (IntegerLiteralSuffix::UnsignedLong, 2)
    );
    assert_eq!(
        classify_radix_integer_suffix(Some(b'U'), Some(b'x')),
        (IntegerLiteralSuffix::Unsigned, 1)
    );
    assert_eq!(
        classify_decimal_numeric_kind(true, Some(b'f'), None),
        (TokenKind::FloatLiteral(FloatLiteralSuffix::Float), 1)
    );
    assert_eq!(
        classify_decimal_numeric_kind(true, Some(b'L'), None),
        (TokenKind::FloatLiteral(FloatLiteralSuffix::None), 0)
    );
    assert_eq!(
        classify_decimal_numeric_kind(false, Some(b'F'), None),
        (TokenKind::FloatLiteral(FloatLiteralSuffix::Float), 1)
    );
}

#[test]
fn fixed_symbols_longest_match_and_compound_word_boundaries_hold() {
    assert_eq!(FIXED_SYMBOLS.len(), 40);
    for &(spelling, expected) in FIXED_SYMBOLS {
        assert_eq!(fixed_symbol(spelling), Some((expected, spelling.len())));
    }
    assert_eq!(compound_word_symbol("!in x"), Some((Symbol::BangIn, 3)));
    assert_eq!(compound_word_symbol("!is T"), Some((Symbol::BangIs, 3)));
    assert_eq!(compound_word_symbol("!index"), None);
    assert_eq!(compound_word_symbol("!isolated"), None);

    assert!(is_identifier_start(b'_'));
    assert!(!is_identifier_start(b'0'));
    assert!(is_identifier_continue(b'0'));
    assert!(keyword("fun").is_some() && reserved_word("fun").is_none());
    assert!(reserved_word("async").is_some() && keyword("async").is_none());
}

#[test]
fn production_lexer_scans_underscored_numbers_suffixes_and_longest_symbols() {
    let mut sources = SourceMap::new();
    let source_id = sources
        .add_source("nums_syms.ko", "0xFF_00uL 1_000.5f 1__2 a ..< b !index")
        .expect("source should register");
    let lexed = lex(&sources, source_id).expect("lex should succeed");
    assert_eq!(lexed.diagnostics().len(), 1);
    let kinds: Vec<_> = lexed.lexemes().iter().map(|l| l.kind()).collect();
    assert!(kinds.contains(&LexemeKind::Token(TokenKind::IntegerLiteral(
        IntegerLiteralSuffix::UnsignedLong
    ))));
    assert!(kinds.contains(&LexemeKind::Token(TokenKind::FloatLiteral(
        FloatLiteralSuffix::Float
    ))));
    assert!(kinds.contains(&LexemeKind::Invalid(InvalidKind::InvalidNumericLiteral)));
    assert!(kinds.contains(&LexemeKind::Token(TokenKind::Symbol(Symbol::DotDotLess))));
    assert!(kinds.contains(&LexemeKind::Token(TokenKind::Symbol(Symbol::Bang))));
}
