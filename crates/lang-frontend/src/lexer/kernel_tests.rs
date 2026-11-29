use super::kernel::{
    EofDiagnosticKind, InterpolationBraceAction, LexerModeTag, StringEscapeAction,
    char_literal_sets_terminal_eof, classify_string_escape, eof_mode_diagnostic,
    interpolation_close_brace_action, is_common_escape, is_string_escape,
    is_valid_char_literal_finish,
};
use super::{InvalidKind, LexemeKind, TokenKind, lex};
use crate::source::SourceMap;

#[test]
fn lexer_mode_and_escape_kernels_match_contract() {
    assert_eq!(
        interpolation_close_brace_action(0),
        InterpolationBraceAction::CloseInterpolation
    );
    assert_eq!(
        interpolation_close_brace_action(3),
        InterpolationBraceAction::DecrementBrace(2)
    );

    assert_eq!(eof_mode_diagnostic(LexerModeTag::Normal, false), None);
    assert_eq!(
        eof_mode_diagnostic(LexerModeTag::String, false),
        Some(EofDiagnosticKind::UnterminatedString)
    );
    assert_eq!(
        eof_mode_diagnostic(LexerModeTag::Interpolation, false),
        Some(EofDiagnosticKind::UnterminatedInterpolation)
    );
    assert_eq!(eof_mode_diagnostic(LexerModeTag::String, true), None);
    assert_eq!(eof_mode_diagnostic(LexerModeTag::Interpolation, true), None);

    assert!(is_common_escape('n'));
    assert!(!is_common_escape('$'));
    assert!(is_string_escape('$'));
    assert_eq!(
        classify_string_escape(None),
        StringEscapeAction::TerminalAtEof
    );
    assert_eq!(
        classify_string_escape(Some('\n')),
        StringEscapeAction::TerminateOnNewline
    );
    assert_eq!(
        classify_string_escape(Some('$')),
        StringEscapeAction::ValidEscape
    );
    assert_eq!(
        classify_string_escape(Some('q')),
        StringEscapeAction::InvalidInPlace
    );

    assert!(is_valid_char_literal_finish(true, true, 1));
    assert!(!is_valid_char_literal_finish(true, true, 0));
    assert!(!is_valid_char_literal_finish(true, true, 2));
    assert!(!is_valid_char_literal_finish(false, true, 1));
    assert!(char_literal_sets_terminal_eof(false, true));
    assert!(!char_literal_sets_terminal_eof(true, true));
}

#[test]
fn production_lexer_handles_nested_interpolation_braces_and_escapes() {
    let mut sources = SourceMap::new();
    let source_id = sources
        .add_source("nested_interp.ko", "\"a ${ { \"b \\$c\" } } d\"")
        .expect("source should register");
    let lexed = lex(&sources, source_id).expect("lex should succeed");
    assert!(lexed.diagnostics().is_empty());
    let kinds: Vec<_> = lexed.lexemes().iter().map(|l| l.kind()).collect();
    assert!(kinds.contains(&LexemeKind::Token(TokenKind::InterpolationStart)));
    assert!(kinds.contains(&LexemeKind::Token(TokenKind::InterpolationEnd)));
    assert_eq!(
        kinds
            .iter()
            .filter(|k| **k == LexemeKind::Token(TokenKind::StringStart))
            .count(),
        2
    );
    assert_eq!(
        kinds
            .iter()
            .filter(|k| **k == LexemeKind::Token(TokenKind::StringEnd))
            .count(),
        2
    );

    let bad_id = sources
        .add_source("bad_escape_eof.ko", "\"hello\\")
        .expect("source should register");
    let bad_lexed = lex(&sources, bad_id).expect("lex should succeed");
    assert_eq!(bad_lexed.diagnostics().len(), 1);
    assert!(
        bad_lexed
            .lexemes()
            .iter()
            .any(|l| l.kind() == LexemeKind::Invalid(InvalidKind::InvalidStringEscape))
    );
}
