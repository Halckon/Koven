use super::format_source;
use super::kernel::{
    DelimiterAction, classify_delimiter_action, delimiters_match, indent_for_top, is_closing,
    is_contextual_spacing, is_opening, is_operator, space_between_tokens,
};
use crate::lexer::{Keyword, Symbol, TokenKind};
use crate::source::SourceMap;

#[test]
fn delimiter_matching_and_indent_kernels_match_contract() {
    for (open, close) in [
        (Symbol::LeftParen, Symbol::RightParen),
        (Symbol::LeftBracket, Symbol::RightBracket),
        (Symbol::LeftBrace, Symbol::RightBrace),
    ] {
        assert!(is_opening(open) && !is_closing(open));
        assert!(is_closing(close) && !is_opening(close));
        assert!(delimiters_match(open, close));
        assert_eq!(
            classify_delimiter_action(TokenKind::Symbol(open)),
            DelimiterAction::Push(open)
        );
        assert_eq!(
            classify_delimiter_action(TokenKind::Symbol(close)),
            DelimiterAction::PopMatching(close)
        );
        assert_eq!(indent_for_top(3, Some(open), TokenKind::Symbol(close)), 2);
    }

    // Mismatched closer or empty stack keeps current depth.
    assert!(!delimiters_match(Symbol::LeftParen, Symbol::RightBrace));
    assert_eq!(
        indent_for_top(
            3,
            Some(Symbol::LeftParen),
            TokenKind::Symbol(Symbol::RightBrace)
        ),
        3
    );
    assert_eq!(
        indent_for_top(0, None, TokenKind::Symbol(Symbol::RightBrace)),
        0
    );
}

#[test]
fn spacing_priority_and_contextual_operator_hierarchy_hold() {
    // Hard suppression overrides pending horizontal space and needs_space.
    assert!(!space_between_tokens(
        TokenKind::StringStart,
        TokenKind::StringText,
        None,
        false,
        false,
        true
    ));
    assert!(!space_between_tokens(
        TokenKind::Identifier,
        TokenKind::Symbol(Symbol::LeftParen),
        None,
        false,
        false,
        true
    ));
    // 会粘连成另一 token 的相邻对优先于全部抑制规则。
    for (previous, current) in [
        (Symbol::Bang, Symbol::Bang),
        (Symbol::Plus, Symbol::Plus),
        (Symbol::Minus, Symbol::Minus),
        (Symbol::Question, Symbol::Dot),
        (Symbol::Question, Symbol::ColonColon),
    ] {
        assert!(space_between_tokens(
            TokenKind::Symbol(previous),
            TokenKind::Symbol(current),
            None,
            true,
            true,
            false
        ));
    }
    // Unary minus suppresses space after `-` even when pending space is true.
    assert!(!space_between_tokens(
        TokenKind::Symbol(Symbol::Minus),
        TokenKind::Identifier,
        Some(TokenKind::Symbol(Symbol::Equal)),
        false,
        false,
        true
    ));
    // Binary minus inserts space via needs_space when not compact.
    assert!(space_between_tokens(
        TokenKind::Symbol(Symbol::Minus),
        TokenKind::Identifier,
        Some(TokenKind::Identifier),
        false,
        false,
        false
    ));
    // Contextual spacing subset of operators.
    for sym in [Symbol::Less, Symbol::Greater, Symbol::Plus, Symbol::Minus] {
        let tok = TokenKind::Symbol(sym);
        assert!(is_contextual_spacing(tok) && is_operator(tok));
    }
    assert!(is_operator(TokenKind::Keyword(Keyword::In)));
}

#[test]
fn production_formatter_preserves_nested_delimiters_and_unary_spacing() {
    let mut sources = SourceMap::new();
    let id = sources
        .add_source(
            "fmt_kernel.ko",
            "fun f(a:Int):Int {\nval x = -a\nreturn (x + 1)\n}\n",
        )
        .unwrap();
    let out = format_source(&sources, id).unwrap();
    assert_eq!(
        out,
        "fun f(a: Int): Int {\n    val x = -a\n    return (x + 1)\n}\n"
    );
    // Idempotence check.
    let id2 = sources.add_source("fmt_kernel2.ko", &out).unwrap();
    assert_eq!(format_source(&sources, id2).unwrap(), out);
}
