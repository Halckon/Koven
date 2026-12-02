//! Kani 有界模型检验 harness：验证 `signature_help_kernel` 的反向扫描转移、未闭合括号计数与前缀判定。

use lang_frontend::lexer::{LexemeKind, Symbol, TokenKind};

use super::signature_help_kernel::{
    ParenStepKind, SignatureScanOutcome, SignatureScanState, SignatureScanToken,
    is_dot_call_separator, is_named_argument_prefix, step_signature_scan, unclosed_paren_step,
};

fn any_scan_token() -> SignatureScanToken {
    match kani::any::<u8>() % 8 {
        0 => SignatureScanToken::RightParen,
        1 => SignatureScanToken::LeftParen,
        2 => SignatureScanToken::RightBracket,
        3 => SignatureScanToken::LeftBracket,
        4 => SignatureScanToken::RightBrace,
        5 => SignatureScanToken::LeftBrace,
        6 => SignatureScanToken::Comma,
        _ => SignatureScanToken::Other,
    }
}

#[kani::proof]
fn verify_lsp_signature_scan_step_top_level_and_nested() {
    let paren_depth: usize = kani::any();
    let bracket_depth: usize = kani::any();
    let brace_depth: usize = kani::any();
    let comma_count: u32 = kani::any();
    kani::assume(paren_depth < usize::MAX);
    kani::assume(bracket_depth < usize::MAX);
    kani::assume(brace_depth < usize::MAX);
    kani::assume(comma_count < u32::MAX);

    let mut state = SignatureScanState {
        paren_depth,
        bracket_depth,
        brace_depth,
        comma_count,
    };
    let was_top = state.is_top_level();
    let tok = any_scan_token();
    let outcome = step_signature_scan(&mut state, tok);

    assert_eq!(
        outcome == SignatureScanOutcome::FoundOpenParen,
        was_top && tok == SignatureScanToken::LeftParen
    );
    assert_eq!(
        outcome == SignatureScanOutcome::TopLevelComma,
        was_top && tok == SignatureScanToken::Comma
    );
    if outcome == SignatureScanOutcome::TopLevelComma {
        assert_eq!(state.comma_count, comma_count + 1);
        assert!(state.is_top_level());
    } else {
        assert_eq!(state.comma_count, comma_count);
    }
}

#[kani::proof]
fn verify_lsp_unclosed_paren_step_cancel_and_saturate() {
    let n: usize = kani::any();
    kani::assume(n < usize::MAX);
    assert_eq!(
        unclosed_paren_step(
            unclosed_paren_step(n, ParenStepKind::LeftParen),
            ParenStepKind::RightParen
        ),
        n
    );
    assert_eq!(unclosed_paren_step(0, ParenStepKind::RightParen), 0);
    assert_eq!(unclosed_paren_step(n, ParenStepKind::Other), n);
}

#[kani::proof]
fn verify_lsp_signature_dot_separator_and_named_arg_prefix() {
    assert!(is_dot_call_separator(LexemeKind::Token(TokenKind::Symbol(
        Symbol::Dot
    ))));
    assert!(is_dot_call_separator(LexemeKind::Token(TokenKind::Symbol(
        Symbol::QuestionDot
    ))));
    assert!(!is_dot_call_separator(LexemeKind::Token(
        TokenKind::Symbol(Symbol::Comma)
    )));
    assert!(!is_dot_call_separator(LexemeKind::Token(
        TokenKind::Identifier
    )));

    assert!(is_named_argument_prefix(
        LexemeKind::Token(TokenKind::Identifier),
        LexemeKind::Token(TokenKind::Symbol(Symbol::Equal))
    ));
    assert!(!is_named_argument_prefix(
        LexemeKind::Token(TokenKind::Identifier),
        LexemeKind::Token(TokenKind::Symbol(Symbol::Comma))
    ));
    assert!(!is_named_argument_prefix(
        LexemeKind::Token(TokenKind::Symbol(Symbol::Equal)),
        LexemeKind::Token(TokenKind::Symbol(Symbol::Equal))
    ));
}
