use crate::{
    diagnostic::{Diagnostic, DiagnosticCodeCatalog, Severity, codes, ordered_diagnostics},
    source::{SourceId, SourceMap},
};

use super::kernel::{
    EofDiagnosticKind, InterpolationBraceAction, LexerModeTag, StringEscapeAction,
    char_literal_sets_terminal_eof, classify_string_escape, eof_mode_diagnostic,
    interpolation_close_brace_action, is_common_escape, is_valid_char_literal_finish,
};
use super::numeric_and_words::{
    DigitScanState, classify_decimal_numeric_kind, classify_radix_integer_suffix,
    compound_word_symbol, fixed_symbol, is_identifier_continue, is_identifier_start, keyword,
    reserved_word,
};
use super::{
    IntegerLiteralSuffix, InvalidKind, LexedFile, Lexeme, LexemeKind, LexerInternalError, Symbol,
    TokenKind, TriviaKind,
};

#[derive(Clone, Copy)]
enum Mode {
    Normal,
    String { start: usize },
    Interpolation { start: usize, brace_depth: usize },
}

#[derive(Clone, Copy)]
enum LexicalError {
    UnexpectedCharacter,
    ReservedWord,
    UnterminatedBlockComment,
    UnterminatedString,
    UnterminatedInterpolation,
    InvalidStringEscape,
    InvalidCharLiteral,
    InvalidNumericLiteral,
}

impl LexicalError {
    const fn code(self) -> &'static str {
        match self {
            Self::UnexpectedCharacter => codes::UNEXPECTED_CHARACTER,
            Self::ReservedWord => codes::RESERVED_WORD,
            Self::UnterminatedBlockComment => codes::UNTERMINATED_BLOCK_COMMENT,
            Self::UnterminatedString => codes::UNTERMINATED_STRING,
            Self::UnterminatedInterpolation => codes::UNTERMINATED_INTERPOLATION,
            Self::InvalidStringEscape => codes::INVALID_STRING_ESCAPE,
            Self::InvalidCharLiteral => codes::INVALID_CHAR_LITERAL,
            Self::InvalidNumericLiteral => codes::INVALID_NUMERIC_LITERAL,
        }
    }

    const fn message(self) -> &'static str {
        match self {
            Self::UnexpectedCharacter => "unexpected character",
            Self::ReservedWord => "reserved word is not available in Koven v1",
            Self::UnterminatedBlockComment => "unterminated block comment",
            Self::UnterminatedString => "unterminated string literal",
            Self::UnterminatedInterpolation => "unterminated string interpolation",
            Self::InvalidStringEscape => "invalid escape in string literal",
            Self::InvalidCharLiteral => "invalid character literal",
            Self::InvalidNumericLiteral => "invalid numeric literal",
        }
    }
}

pub(super) fn scan(
    sources: &SourceMap,
    source_id: SourceId,
) -> Result<LexedFile, LexerInternalError> {
    let text = sources.source_text(source_id)?;
    let catalog = codes::catalog()?;
    let mut scanner = Scanner {
        sources,
        source_id,
        text,
        catalog,
        offset: 0,
        modes: vec![Mode::Normal],
        lexemes: Vec::new(),
        diagnostics: Vec::new(),
        terminal_error_at_eof: false,
    };
    scanner.run()?;

    let diagnostics = ordered_diagnostics(sources, &scanner.diagnostics)?
        .into_iter()
        .cloned()
        .collect();
    Ok(LexedFile {
        source_id,
        lexemes: scanner.lexemes,
        diagnostics,
    })
}

struct Scanner<'source> {
    sources: &'source SourceMap,
    source_id: SourceId,
    text: &'source str,
    catalog: DiagnosticCodeCatalog,
    offset: usize,
    modes: Vec<Mode>,
    lexemes: Vec<Lexeme>,
    diagnostics: Vec<Diagnostic>,
    terminal_error_at_eof: bool,
}

impl Scanner<'_> {
    fn run(&mut self) -> Result<(), LexerInternalError> {
        while self.offset < self.text.len() {
            match self.current_mode() {
                Mode::Normal | Mode::Interpolation { .. } => self.scan_normal()?,
                Mode::String { .. } => self.scan_string()?,
            }
        }

        let (mode_tag, mode_start) = match self.current_mode() {
            Mode::Normal => (LexerModeTag::Normal, self.offset),
            Mode::String { start } => (LexerModeTag::String, start),
            Mode::Interpolation { start, .. } => (LexerModeTag::Interpolation, start),
        };
        if let Some(eof_diag) = eof_mode_diagnostic(mode_tag, self.terminal_error_at_eof) {
            let error = match eof_diag {
                EofDiagnosticKind::UnterminatedString => LexicalError::UnterminatedString,
                EofDiagnosticKind::UnterminatedInterpolation => {
                    LexicalError::UnterminatedInterpolation
                }
            };
            self.add_diagnostic(error, mode_start, self.offset)?;
        }
        self.emit(LexemeKind::Eof, self.offset, self.offset)
    }

    fn current_mode(&self) -> Mode {
        self.modes.last().copied().unwrap_or(Mode::Normal)
    }

    fn scan_normal(&mut self) -> Result<(), LexerInternalError> {
        let start = self.offset;
        let rest = &self.text[start..];

        if rest.starts_with("\r\n") {
            self.offset += 2;
            return self.emit_trivia(TriviaKind::Newline, start);
        }
        if rest.starts_with('\n') {
            self.offset += 1;
            return self.emit_trivia(TriviaKind::Newline, start);
        }
        if rest.starts_with([' ', '\t']) {
            self.offset += rest
                .bytes()
                .take_while(|byte| matches!(byte, b' ' | b'\t'))
                .count();
            return self.emit_trivia(TriviaKind::Whitespace, start);
        }
        if rest.starts_with("//") {
            self.offset += rest.find(['\r', '\n']).unwrap_or(rest.len());
            return self.emit_trivia(TriviaKind::LineComment, start);
        }
        if let Some(comment_body) = rest.strip_prefix("/*") {
            if let Some(relative_end) = comment_body.find("*/") {
                self.offset += 2 + relative_end + 2;
                return self.emit_trivia(TriviaKind::BlockComment, start);
            }
            self.offset = self.text.len();
            self.terminal_error_at_eof = true;
            self.emit_invalid(InvalidKind::UnterminatedBlockComment, start)?;
            return self.add_diagnostic(LexicalError::UnterminatedBlockComment, start, self.offset);
        }

        if self.in_interpolation() && rest.starts_with('}') {
            let depth = self.interpolation_depth();
            self.offset += 1;
            return match interpolation_close_brace_action(depth) {
                InterpolationBraceAction::CloseInterpolation => {
                    self.modes.pop();
                    self.emit_token(TokenKind::InterpolationEnd, start)
                }
                InterpolationBraceAction::DecrementBrace(next_depth) => {
                    self.set_interpolation_depth(next_depth);
                    self.emit_symbol(Symbol::RightBrace, start)
                }
            };
        }
        if self.in_interpolation() && rest.starts_with('{') {
            let depth = self.interpolation_depth();
            self.set_interpolation_depth(depth + 1);
            self.offset += 1;
            return self.emit_symbol(Symbol::LeftBrace, start);
        }
        if rest.starts_with('"') {
            self.offset += 1;
            self.emit_token(TokenKind::StringStart, start)?;
            self.modes.push(Mode::String { start });
            return Ok(());
        }
        if rest.starts_with('\'') {
            return self.scan_char();
        }
        if rest.as_bytes()[0].is_ascii_digit() {
            return self.scan_number();
        }
        if is_identifier_start(rest.as_bytes()[0]) {
            return self.scan_identifier();
        }
        if let Some((kind, len)) = compound_word_symbol(rest) {
            self.offset += len;
            return self.emit_token(TokenKind::Symbol(kind), start);
        }
        if let Some((kind, len)) = fixed_symbol(rest) {
            self.offset += len;
            return self.emit_token(TokenKind::Symbol(kind), start);
        }

        let character =
            rest.chars()
                .next()
                .ok_or(crate::source::SourceError::OffsetOutOfBounds {
                    source_id: self.source_id,
                    offset: start,
                    source_len: self.text.len(),
                })?;
        self.offset += character.len_utf8();
        self.emit_invalid(InvalidKind::UnexpectedCharacter, start)?;
        self.add_diagnostic(LexicalError::UnexpectedCharacter, start, self.offset)
    }

    fn scan_identifier(&mut self) -> Result<(), LexerInternalError> {
        let start = self.offset;
        self.offset += self.text[start..]
            .bytes()
            .take_while(|byte| is_identifier_continue(*byte))
            .count();
        let word = &self.text[start..self.offset];

        if word == "as" && self.text[self.offset..].starts_with('?') {
            self.offset += 1;
            return self.emit_token(TokenKind::Symbol(Symbol::AsQuestion), start);
        }
        if let Some(keyword) = keyword(word) {
            return self.emit_token(TokenKind::Keyword(keyword), start);
        }
        if let Some(reserved) = reserved_word(word) {
            self.emit_token(TokenKind::ReservedWord(reserved), start)?;
            return self.add_diagnostic(LexicalError::ReservedWord, start, self.offset);
        }
        self.emit_token(TokenKind::Identifier, start)
    }

    fn scan_number(&mut self) -> Result<(), LexerInternalError> {
        let start = self.offset;
        let rest = &self.text[self.offset..];
        let is_hex = rest.starts_with("0x") || rest.starts_with("0X");
        let is_bin = rest.starts_with("0b") || rest.starts_with("0B");
        if is_hex || is_bin {
            self.offset += 2;
            let mut digits = DigitScanState::INITIAL;
            while self.offset < self.text.len() {
                let byte = self.text.as_bytes()[self.offset];
                let is_digit = if is_hex {
                    byte.is_ascii_hexdigit()
                } else {
                    matches!(byte, b'0' | b'1')
                };
                if is_digit {
                    digits = digits.step_digit();
                    self.offset += 1;
                } else if byte == b'_' {
                    digits = digits.step_underscore();
                    self.offset += 1;
                } else {
                    break;
                }
            }

            let mut valid = digits.finish_valid();
            let suffix = if valid {
                let first = self.text.as_bytes().get(self.offset).copied();
                let second = self.text.as_bytes().get(self.offset + 1).copied();
                let (suffix, consumed) = classify_radix_integer_suffix(first, second);
                self.offset += consumed;
                suffix
            } else {
                IntegerLiteralSuffix::None
            };

            if self
                .text
                .as_bytes()
                .get(self.offset)
                .is_some_and(|byte| is_identifier_continue(*byte))
            {
                valid = false;
                self.offset += self.text[self.offset..]
                    .bytes()
                    .take_while(|byte| is_identifier_continue(*byte))
                    .count();
            }

            if !valid {
                self.emit_invalid(InvalidKind::InvalidNumericLiteral, start)?;
                return self.add_diagnostic(
                    LexicalError::InvalidNumericLiteral,
                    start,
                    self.offset,
                );
            }
            return self.emit_token(TokenKind::IntegerLiteral(suffix), start);
        }

        let mut int_digits = DigitScanState::INITIAL;
        while self.offset < self.text.len() {
            let byte = self.text.as_bytes()[self.offset];
            if byte.is_ascii_digit() {
                int_digits = int_digits.step_digit();
                self.offset += 1;
            } else if byte == b'_' {
                int_digits = int_digits.step_underscore();
                self.offset += 1;
            } else {
                break;
            }
        }
        let mut invalid_underscore = !int_digits.finish_valid();

        let mut has_fraction = false;
        let rest = &self.text[self.offset..];
        if rest.starts_with('.') && !rest.starts_with("..") {
            let next_byte = rest.as_bytes().get(1).copied();
            if next_byte.is_some_and(|b| b.is_ascii_digit() || b == b'_') {
                self.offset += 1;
                has_fraction = true;
                let mut frac_digits = DigitScanState::INITIAL;
                while self.offset < self.text.len() {
                    let byte = self.text.as_bytes()[self.offset];
                    if byte.is_ascii_digit() {
                        frac_digits = frac_digits.step_digit();
                        self.offset += 1;
                    } else if byte == b'_' {
                        frac_digits = frac_digits.step_underscore();
                        self.offset += 1;
                    } else {
                        break;
                    }
                }
                if !frac_digits.finish_valid() {
                    invalid_underscore = true;
                }
            }
        }

        let first = self.text.as_bytes().get(self.offset).copied();
        let second = self.text.as_bytes().get(self.offset + 1).copied();
        let (kind, consumed) = classify_decimal_numeric_kind(has_fraction, first, second);
        self.offset += consumed;

        if invalid_underscore
            || self
                .text
                .as_bytes()
                .get(self.offset)
                .is_some_and(|byte| is_identifier_continue(*byte))
        {
            self.offset += self.text[self.offset..]
                .bytes()
                .take_while(|byte| is_identifier_continue(*byte))
                .count();
            self.emit_invalid(InvalidKind::InvalidNumericLiteral, start)?;
            return self.add_diagnostic(LexicalError::InvalidNumericLiteral, start, self.offset);
        }
        self.emit_token(kind, start)
    }

    fn scan_char(&mut self) -> Result<(), LexerInternalError> {
        let start = self.offset;
        self.offset += 1;
        let mut scalar_count = 0_usize;
        let mut valid = true;
        let mut closed = false;

        while self.offset < self.text.len() {
            let character = self.next_char()?;
            match character {
                '\'' => {
                    self.offset += 1;
                    closed = true;
                    break;
                }
                '\r' | '\n' => break,
                '\\' => {
                    self.offset += 1;
                    if self.offset == self.text.len() {
                        valid = false;
                        break;
                    }
                    let escaped = self.next_char()?;
                    if matches!(escaped, '\r' | '\n') {
                        valid = false;
                        break;
                    }
                    valid &= is_common_escape(escaped);
                    scalar_count += 1;
                    self.offset += escaped.len_utf8();
                }
                _ => {
                    scalar_count += 1;
                    self.offset += character.len_utf8();
                }
            }
        }

        if is_valid_char_literal_finish(closed, valid, scalar_count) {
            return self.emit_token(TokenKind::CharLiteral, start);
        }
        if char_literal_sets_terminal_eof(closed, self.offset == self.text.len()) {
            self.terminal_error_at_eof = true;
        }
        self.emit_invalid(InvalidKind::InvalidCharLiteral, start)?;
        self.add_diagnostic(LexicalError::InvalidCharLiteral, start, self.offset)
    }

    fn scan_string(&mut self) -> Result<(), LexerInternalError> {
        let text_start = self.offset;
        while self.offset < self.text.len() {
            let rest = &self.text[self.offset..];
            if rest.starts_with('"') || rest.starts_with("${") || rest.starts_with(['\r', '\n']) {
                break;
            }
            let character = self.next_char()?;
            if character != '\\' {
                self.offset += character.len_utf8();
                continue;
            }

            let escape_start = self.offset;
            let after_slash = self.offset + 1;
            let escaped = self.text[after_slash..].chars().next();
            match classify_string_escape(escaped) {
                StringEscapeAction::TerminalAtEof => {
                    self.emit_string_text(text_start, escape_start)?;
                    self.offset = after_slash;
                    self.emit_invalid(InvalidKind::InvalidStringEscape, escape_start)?;
                    self.add_diagnostic(
                        LexicalError::InvalidStringEscape,
                        escape_start,
                        self.offset,
                    )?;
                    self.modes.pop();
                    self.terminal_error_at_eof = true;
                    return Ok(());
                }
                StringEscapeAction::TerminateOnNewline => {
                    self.emit_string_text(text_start, escape_start)?;
                    self.offset = after_slash;
                    self.emit_invalid(InvalidKind::InvalidStringEscape, escape_start)?;
                    self.add_diagnostic(
                        LexicalError::InvalidStringEscape,
                        escape_start,
                        self.offset,
                    )?;
                    self.modes.pop();
                    return Ok(());
                }
                StringEscapeAction::ValidEscape => {
                    let Some(escaped) = escaped else {
                        unreachable!();
                    };
                    self.offset = after_slash + escaped.len_utf8();
                    continue;
                }
                StringEscapeAction::InvalidInPlace => {
                    let Some(escaped) = escaped else {
                        unreachable!();
                    };
                    self.emit_string_text(text_start, escape_start)?;
                    self.offset = after_slash + escaped.len_utf8();
                    self.emit_invalid(InvalidKind::InvalidStringEscape, escape_start)?;
                    self.add_diagnostic(
                        LexicalError::InvalidStringEscape,
                        escape_start,
                        self.offset,
                    )?;
                    return Ok(());
                }
            }
        }

        if self.offset > text_start {
            return self.emit_token_range(TokenKind::StringText, text_start, self.offset);
        }
        let start = self.offset;
        let rest = &self.text[start..];
        if rest.starts_with('"') {
            self.offset += 1;
            self.modes.pop();
            return self.emit_token(TokenKind::StringEnd, start);
        }
        if rest.starts_with("${") {
            self.offset += 2;
            self.emit_token(TokenKind::InterpolationStart, start)?;
            self.modes.push(Mode::Interpolation {
                start,
                brace_depth: 0,
            });
            return Ok(());
        }
        if rest.starts_with(['\r', '\n']) {
            let string_start = match self.current_mode() {
                Mode::String { start } => start,
                _ => start,
            };
            self.add_diagnostic(LexicalError::UnterminatedString, string_start, self.offset)?;
            self.modes.pop();
        }
        Ok(())
    }

    fn emit_string_text(&mut self, start: usize, end: usize) -> Result<(), LexerInternalError> {
        if start == end {
            return Ok(());
        }
        self.emit_token_range(TokenKind::StringText, start, end)
    }

    fn next_char(&self) -> Result<char, LexerInternalError> {
        self.text[self.offset..].chars().next().ok_or_else(|| {
            crate::source::SourceError::OffsetOutOfBounds {
                source_id: self.source_id,
                offset: self.offset,
                source_len: self.text.len(),
            }
            .into()
        })
    }

    fn in_interpolation(&self) -> bool {
        matches!(self.current_mode(), Mode::Interpolation { .. })
    }

    fn interpolation_depth(&self) -> usize {
        match self.current_mode() {
            Mode::Interpolation { brace_depth, .. } => brace_depth,
            _ => 0,
        }
    }

    fn set_interpolation_depth(&mut self, depth: usize) {
        if let Some(Mode::Interpolation { brace_depth, .. }) = self.modes.last_mut() {
            *brace_depth = depth;
        }
    }

    fn emit_token(&mut self, kind: TokenKind, start: usize) -> Result<(), LexerInternalError> {
        self.emit_token_range(kind, start, self.offset)
    }

    fn emit_token_range(
        &mut self,
        kind: TokenKind,
        start: usize,
        end: usize,
    ) -> Result<(), LexerInternalError> {
        self.emit(LexemeKind::Token(kind), start, end)
    }

    fn emit_symbol(&mut self, kind: Symbol, start: usize) -> Result<(), LexerInternalError> {
        self.emit_token(TokenKind::Symbol(kind), start)
    }

    fn emit_trivia(&mut self, kind: TriviaKind, start: usize) -> Result<(), LexerInternalError> {
        self.emit(LexemeKind::Trivia(kind), start, self.offset)
    }

    fn emit_invalid(&mut self, kind: InvalidKind, start: usize) -> Result<(), LexerInternalError> {
        self.emit(LexemeKind::Invalid(kind), start, self.offset)
    }

    fn emit(
        &mut self,
        kind: LexemeKind,
        start: usize,
        end: usize,
    ) -> Result<(), LexerInternalError> {
        let span = self.sources.span(self.source_id, start, end)?;
        self.lexemes.push(Lexeme { kind, span });
        Ok(())
    }

    fn add_diagnostic(
        &mut self,
        error: LexicalError,
        start: usize,
        end: usize,
    ) -> Result<(), LexerInternalError> {
        let span = self.sources.span(self.source_id, start, end)?;
        let code = self.catalog.resolve(error.code())?;
        self.diagnostics.push(Diagnostic::new(
            self.sources,
            Severity::Error,
            code,
            error.message(),
            span,
        )?);
        Ok(())
    }
}
