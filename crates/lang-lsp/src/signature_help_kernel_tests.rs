use lang_frontend::lexer::{LexemeKind, Symbol, TokenKind};

use super::signature_help_kernel::{
    ParenStepKind, SignatureScanOutcome, SignatureScanState, SignatureScanToken,
    classify_paren_step, classify_signature_scan_token, is_dot_call_separator,
    is_named_argument_prefix, step_signature_scan, unclosed_paren_step,
};

#[test]
fn signature_scan_tracks_nested_delimiters_and_top_level_commas() {
    let mut state = SignatureScanState::default();
    assert_eq!(
        step_signature_scan(&mut state, SignatureScanToken::Comma),
        SignatureScanOutcome::TopLevelComma
    );
    assert_eq!(state.comma_count, 1);

    // Nested `(...)` hides inner commas and `(`.
    assert_eq!(
        step_signature_scan(&mut state, SignatureScanToken::RightParen),
        SignatureScanOutcome::Continue
    );
    assert_eq!(
        step_signature_scan(&mut state, SignatureScanToken::Comma),
        SignatureScanOutcome::Continue
    );
    assert_eq!(state.comma_count, 1);
    assert_eq!(
        step_signature_scan(&mut state, SignatureScanToken::LeftParen),
        SignatureScanOutcome::Continue
    );
    assert!(state.is_top_level());

    // Now top-level `(` is found.
    assert_eq!(
        step_signature_scan(&mut state, SignatureScanToken::LeftParen),
        SignatureScanOutcome::FoundOpenParen
    );
}

#[test]
fn unclosed_paren_and_predicates_match_expected_tokens() {
    let mut u = 0usize;
    for kind in [
        LexemeKind::Token(TokenKind::Symbol(Symbol::RightParen)),
        LexemeKind::Token(TokenKind::Symbol(Symbol::LeftParen)),
        LexemeKind::Token(TokenKind::Symbol(Symbol::LeftParen)),
        LexemeKind::Token(TokenKind::Symbol(Symbol::RightParen)),
    ] {
        u = unclosed_paren_step(u, classify_paren_step(kind));
    }
    assert_eq!(u, 1);
    assert_eq!(
        classify_signature_scan_token(LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBrace))),
        SignatureScanToken::LeftBrace
    );
    assert_eq!(unclosed_paren_step(0, ParenStepKind::RightParen), 0);
    assert!(is_dot_call_separator(LexemeKind::Token(TokenKind::Symbol(
        Symbol::QuestionDot
    ))));
    assert!(is_named_argument_prefix(
        LexemeKind::Token(TokenKind::Identifier),
        LexemeKind::Token(TokenKind::Symbol(Symbol::Equal))
    ));
}
