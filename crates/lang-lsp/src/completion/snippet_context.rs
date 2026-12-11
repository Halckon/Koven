//! 补全调用括号片段的上下文抑制判定（独立拆分以保持 `completion.rs` 精简）。

use lang_frontend::{
    lexer::{Keyword, Lexeme, LexemeKind, Symbol, TokenKind, lex},
    parser::{Item, NameMarker},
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
    let sources = snapshot.name_snapshot().sources();
    let line_start = text[..clamped].rfind('\n').map_or(0, |i| i + 1);
    let Ok(lexed) = lex(sources, source_id) else {
        return false;
    };
    let line_tokens: Vec<Lexeme> = lexed
        .lexemes()
        .iter()
        .copied()
        .filter(|tok| {
            !matches!(tok.kind(), LexemeKind::Trivia(_) | LexemeKind::Eof)
                && tok.span().start() >= line_start
                && tok.span().start() < clamped
        })
        .collect();
    let seg_start = line_tokens
        .iter()
        .rposition(|tok| {
            matches!(
                tok.kind(),
                LexemeKind::Token(TokenKind::Symbol(Symbol::Semicolon))
            )
        })
        .map_or(0, |idx| idx + 1);
    let seg = &line_tokens[seg_start..];
    let Some(first) = seg.first() else {
        return false;
    };
    let starts_header = matches!(
        first.kind(),
        LexemeKind::Token(TokenKind::Keyword(Keyword::Package | Keyword::Import))
    );
    starts_header
        && seg[1..].iter().all(|tok| {
            matches!(
                tok.kind(),
                LexemeKind::Token(
                    TokenKind::Identifier
                        | TokenKind::Keyword(Keyword::As)
                        | TokenKind::Symbol(Symbol::Dot | Symbol::Star)
                )
            )
        })
}

/// 判断光标是否位于声明名称位置：
/// 1. 优先依据 frontend AST 中 `Item` 的声明名 `NameMarker` 范围判定（覆盖跨行与未写完的函数/变量/常量/类型声明）；
/// 2. 对 AST 尚未构出或尚未键入名称的声明头（如 `fun <T>\n    |`、`typealias\n Foo|`），回退为允许跨行 trivia 的词法前缀判定。
pub(super) fn is_declaration_name_position(
    snapshot: &UnitAnalysisSnapshot,
    source_id: SourceId,
    offset: usize,
) -> bool {
    let sources = snapshot.name_snapshot().sources();
    let Ok(text) = sources.source_text(source_id) else {
        return false;
    };
    let clamped = offset.min(text.len());
    let Ok(lexed) = lex(sources, source_id) else {
        return false;
    };
    let lexemes = lexed.lexemes();

    if let Some(parsed) = snapshot
        .name_snapshot()
        .parsed_files()
        .iter()
        .find(|p| p.source_id() == source_id)
    {
        for (_, node) in parsed.ast().items().iter() {
            let name = match node.payload() {
                Item::Function { name, .. }
                | Item::Variable { name, .. }
                | Item::Constant { name, .. } => name,
                Item::Classifier(classifier) => &classifier.name,
                _ => continue,
            };
            match name {
                NameMarker::Present(span) | NameMarker::Error(span)
                    if span.start() <= clamped && clamped <= span.end() =>
                {
                    return true;
                }
                NameMarker::Missing(span)
                    if (span.start() <= clamped && clamped <= span.end())
                        || (span.end() <= clamped
                            && only_trivia_between(lexemes, span.end(), clamped)) =>
                {
                    return true;
                }
                _ => {}
            }
        }
    }

    let bytes = text.as_bytes();
    let mut before = clamped;
    while before > 0 && (bytes[before - 1].is_ascii_alphanumeric() || bytes[before - 1] == b'_') {
        before -= 1;
    }
    let Some(prev_idx) = prev_non_trivia_token_index(lexemes, before) else {
        return false;
    };
    match lexemes[prev_idx].kind() {
        LexemeKind::Token(TokenKind::Keyword(
            Keyword::Fun
            | Keyword::Val
            | Keyword::Var
            | Keyword::Class
            | Keyword::Interface
            | Keyword::Object
            | Keyword::Typealias,
        )) => true,
        LexemeKind::Token(TokenKind::Symbol(Symbol::Greater)) => {
            skip_decl_type_params_backwards(lexemes, prev_idx)
                .and_then(|lt_idx| {
                    prev_non_trivia_token_index(lexemes, lexemes[lt_idx].span().start())
                })
                .is_some_and(|idx| {
                    matches!(
                        lexemes[idx].kind(),
                        LexemeKind::Token(TokenKind::Keyword(Keyword::Fun))
                    )
                })
        }
        _ => false,
    }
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
    prev_same_line_token_index(lexemes, text, end_byte).map(|idx| lexemes[idx])
}

fn prev_same_line_token_index(lexemes: &[Lexeme], text: &str, end_byte: usize) -> Option<usize> {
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
        return Some(idx);
    }
    None
}

fn only_trivia_between(lexemes: &[Lexeme], start_byte: usize, end_byte: usize) -> bool {
    let mut idx = lexemes.partition_point(|l| l.span().end() <= start_byte);
    while let Some(&tok) = lexemes.get(idx) {
        if tok.span().start() >= end_byte || matches!(tok.kind(), LexemeKind::Eof) {
            return true;
        }
        if !matches!(tok.kind(), LexemeKind::Trivia(_)) {
            return false;
        }
        idx += 1;
    }
    true
}

fn prev_non_trivia_token_index(lexemes: &[Lexeme], end_byte: usize) -> Option<usize> {
    let mut idx = lexemes.partition_point(|l| l.span().end() <= end_byte);
    while idx > 0 {
        idx -= 1;
        let tok = lexemes[idx];
        if matches!(tok.kind(), LexemeKind::Eof | LexemeKind::Trivia(_)) {
            continue;
        }
        return Some(idx);
    }
    None
}

fn skip_decl_type_params_backwards(lexemes: &[Lexeme], gt_idx: usize) -> Option<usize> {
    let mut depth = 1usize;
    let mut idx = gt_idx;
    while idx > 0 && depth > 0 {
        idx -= 1;
        let tok = lexemes[idx];
        match tok.kind() {
            LexemeKind::Eof | LexemeKind::Trivia(_) => continue,
            LexemeKind::Token(TokenKind::Symbol(Symbol::Greater)) => depth += 1,
            LexemeKind::Token(TokenKind::Symbol(Symbol::Less)) => depth -= 1,
            LexemeKind::Token(TokenKind::Symbol(
                Symbol::Semicolon | Symbol::LeftBrace | Symbol::RightBrace | Symbol::Equal,
            )) => return None,
            _ => {}
        }
    }
    (depth == 0).then_some(idx)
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
