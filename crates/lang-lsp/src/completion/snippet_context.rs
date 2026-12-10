//! 补全调用括号片段的上下文抑制判定（独立拆分以保持 `completion.rs` 精简）。

use lang_frontend::{
    lexer::{Keyword, Lexeme, LexemeKind, Symbol, TokenKind, lex},
    source::SourceId,
};

use crate::unit_analysis_snapshot::UnitAnalysisSnapshot;

/// 判断光标是否位于 `package` 或 `import` 头部声明内（已解析范围或以 `package`/`import` 开头的行）。
pub(super) fn is_inside_package_or_import_header(
    snapshot: &UnitAnalysisSnapshot,
    source_id: SourceId,
    offset: usize,
) -> bool {
    let Ok(text) = snapshot.name_snapshot().sources().source_text(source_id) else {
        return false;
    };
    let clamped = offset.min(text.len());
    if let Some(parsed) = snapshot
        .name_snapshot()
        .parsed_files()
        .iter()
        .find(|p| p.source_id() == source_id)
    {
        if let Some(pkg) = parsed.package()
            && pkg.span.start() <= clamped
            && clamped <= pkg.span.end()
        {
            return true;
        }
        if parsed
            .imports()
            .iter()
            .any(|imp| imp.span.start() <= clamped && clamped <= imp.span.end())
        {
            return true;
        }
    }
    let line_start = text[..clamped].rfind('\n').map_or(0, |i| i + 1);
    let trimmed_line = text[line_start..clamped].trim_start();
    trimmed_line.starts_with("import ")
        || trimmed_line.starts_with("import\t")
        || trimmed_line.starts_with("package ")
        || trimmed_line.starts_with("package\t")
}

/// 判断光标是否位于声明名称位置（紧跟 `fun`/`val`/`var`/`class`/`interface`/`object`/`typealias`）。
pub(super) fn is_declaration_name_position(
    snapshot: &UnitAnalysisSnapshot,
    source_id: SourceId,
    offset: usize,
) -> bool {
    let sources = snapshot.name_snapshot().sources();
    let Ok(text) = sources.source_text(source_id) else {
        return false;
    };
    let Ok(lexed) = lex(sources, source_id) else {
        return false;
    };
    let clamped = offset.min(text.len());
    let bytes = text.as_bytes();
    let mut before = clamped;
    while before > 0 && (bytes[before - 1].is_ascii_alphanumeric() || bytes[before - 1] == b'_') {
        before -= 1;
    }
    prev_same_line_token(lexed.lexemes(), text, before).is_some_and(|tok| {
        matches!(
            tok.kind(),
            LexemeKind::Token(TokenKind::Keyword(
                Keyword::Fun
                    | Keyword::Val
                    | Keyword::Var
                    | Keyword::Class
                    | Keyword::Interface
                    | Keyword::Object
                    | Keyword::Typealias
            ))
        )
    })
}

/// 在 `package`/`import` 语句、声明名称、`::` 可调用引用或已有 `(` / `<...>(` 之前抑制函数调用括号片段，避免插入非法或重复括号。
pub(super) fn should_suppress_call_snippet(
    snapshot: &UnitAnalysisSnapshot,
    source_id: SourceId,
    offset: usize,
) -> bool {
    // 1. Inside a `package` or `import` header, or at a declaration name position.
    if is_inside_package_or_import_header(snapshot, source_id, offset)
        || is_declaration_name_position(snapshot, source_id, offset)
    {
        return true;
    }
    let sources = snapshot.name_snapshot().sources();
    let Ok(text) = sources.source_text(source_id) else {
        return false;
    };
    let clamped = offset.min(text.len());
    let bytes = text.as_bytes();
    let Ok(lexed) = lex(sources, source_id) else {
        return false;
    };
    let lexemes = lexed.lexemes();

    // 2. Immediately followed (allowing inline whitespace & block comments) by `(` or `<...>(`.
    let mut after = clamped;
    while after < bytes.len() && (bytes[after].is_ascii_alphanumeric() || bytes[after] == b'_') {
        after += 1;
    }
    if let Some(next_idx) = next_same_line_token_index(lexemes, text, after) {
        match lexemes[next_idx].kind() {
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftParen)) => return true,
            LexemeKind::Token(TokenKind::Symbol(Symbol::Less))
                if followed_by_generic_call_args(lexemes, text, next_idx) =>
            {
                return true;
            }
            _ => {}
        }
    }

    // 3. Callable reference (`::member`), allowing inline whitespace & block comments.
    let mut before = clamped;
    while before > 0 && (bytes[before - 1].is_ascii_alphanumeric() || bytes[before - 1] == b'_') {
        before -= 1;
    }
    prev_same_line_token(lexemes, text, before).is_some_and(|tok| {
        matches!(
            tok.kind(),
            LexemeKind::Token(TokenKind::Symbol(Symbol::ColonColon))
        )
    })
}

fn is_inline_skippable_trivia(tok: Lexeme, text: &str) -> bool {
    if !matches!(tok.kind(), LexemeKind::Trivia(_)) {
        return false;
    }
    let slice = &text[tok.span().start()..tok.span().end()];
    slice.starts_with("/*") || !slice.contains(['\n', '\r'])
}

fn next_same_line_token_index(lexemes: &[Lexeme], text: &str, start_byte: usize) -> Option<usize> {
    let mut idx = lexemes.partition_point(|l| l.span().start() < start_byte);
    while let Some(&tok) = lexemes.get(idx) {
        if matches!(tok.kind(), LexemeKind::Eof) {
            return None;
        }
        if matches!(tok.kind(), LexemeKind::Trivia(_)) {
            if is_inline_skippable_trivia(tok, text) {
                idx += 1;
                continue;
            }
            return None;
        }
        return Some(idx);
    }
    None
}

fn prev_same_line_token(lexemes: &[Lexeme], text: &str, end_byte: usize) -> Option<Lexeme> {
    let mut idx = lexemes.partition_point(|l| l.span().end() <= end_byte);
    while idx > 0 {
        idx -= 1;
        let tok = lexemes[idx];
        if matches!(tok.kind(), LexemeKind::Eof) {
            continue;
        }
        if matches!(tok.kind(), LexemeKind::Trivia(_)) {
            if is_inline_skippable_trivia(tok, text) {
                continue;
            }
            return None;
        }
        return Some(tok);
    }
    None
}

fn followed_by_generic_call_args(lexemes: &[Lexeme], text: &str, lt_idx: usize) -> bool {
    let mut depth = 0usize;
    let mut idx = lt_idx;
    while let Some(&tok) = lexemes.get(idx) {
        match tok.kind() {
            LexemeKind::Eof => return false,
            LexemeKind::Trivia(_) => {
                if !is_inline_skippable_trivia(tok, text) {
                    return false;
                }
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::Less)) => depth += 1,
            LexemeKind::Token(TokenKind::Symbol(Symbol::Greater)) => {
                depth -= 1;
                if depth == 0 {
                    return next_same_line_token_index(lexemes, text, tok.span().end())
                        .is_some_and(|next| {
                            matches!(
                                lexemes[next].kind(),
                                LexemeKind::Token(TokenKind::Symbol(Symbol::LeftParen))
                            )
                        });
                }
            }
            LexemeKind::Token(TokenKind::Symbol(
                Symbol::Semicolon | Symbol::LeftBrace | Symbol::RightBrace | Symbol::Equal,
            )) => return false,
            _ => {}
        }
        idx += 1;
    }
    false
}
