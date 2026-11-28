//! Shared zero-allocation pure kernels for the Phase 1 Lexer (`SPEC-0529`).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LexerModeTag {
    Normal,
    String,
    Interpolation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum InterpolationBraceAction {
    CloseInterpolation,
    DecrementBrace(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StringEscapeAction {
    ValidEscape,
    TerminalAtEof,
    TerminateOnNewline,
    InvalidInPlace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EofDiagnosticKind {
    UnterminatedString,
    UnterminatedInterpolation,
}

pub(super) const fn interpolation_close_brace_action(
    brace_depth: usize,
) -> InterpolationBraceAction {
    if brace_depth == 0 {
        InterpolationBraceAction::CloseInterpolation
    } else {
        InterpolationBraceAction::DecrementBrace(brace_depth - 1)
    }
}

pub(super) const fn eof_mode_diagnostic(
    mode: LexerModeTag,
    terminal_error_at_eof: bool,
) -> Option<EofDiagnosticKind> {
    if terminal_error_at_eof {
        return None;
    }
    match mode {
        LexerModeTag::Normal => None,
        LexerModeTag::String => Some(EofDiagnosticKind::UnterminatedString),
        LexerModeTag::Interpolation => Some(EofDiagnosticKind::UnterminatedInterpolation),
    }
}

pub(super) const fn is_common_escape(character: char) -> bool {
    matches!(character, '\\' | '\'' | '"' | 'n' | 'r' | 't' | '0')
}

pub(super) const fn is_string_escape(character: char) -> bool {
    is_common_escape(character) || character == '$'
}

pub(super) const fn classify_string_escape(escaped: Option<char>) -> StringEscapeAction {
    match escaped {
        None => StringEscapeAction::TerminalAtEof,
        Some('\r' | '\n') => StringEscapeAction::TerminateOnNewline,
        Some(ch) if is_string_escape(ch) => StringEscapeAction::ValidEscape,
        Some(_) => StringEscapeAction::InvalidInPlace,
    }
}

pub(super) const fn is_valid_char_literal_finish(
    closed: bool,
    valid: bool,
    scalar_count: usize,
) -> bool {
    closed && valid && scalar_count == 1
}

pub(super) const fn char_literal_sets_terminal_eof(closed: bool, at_eof: bool) -> bool {
    !closed && at_eof
}
