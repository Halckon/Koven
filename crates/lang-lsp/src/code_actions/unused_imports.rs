//! 未使用精确导入的 QuickFix 删除与 `source.organizeImports` 整理逻辑（独立拆分以保持 `code_actions.rs` 精简）。

use std::collections::BTreeSet;

use lang_frontend::{
    lexer::{LexemeKind, Symbol, TokenKind, TriviaKind, lex},
    name_resolution::{CompilationUnitNames, DeclarationId, SourceUnitId, UnitReferenceTarget},
    parser::{ImportDirective, ParsedFile},
    source::{SourceId, SourceMap},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::ranges_overlap;
use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    scope_query::non_trivia_tokens_through,
};

fn collect_used_bare_bindings<'a>(
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &'a str,
) -> BTreeSet<(DeclarationId, &'a str)> {
    let import_spans: Vec<(usize, usize)> = parsed
        .imports()
        .iter()
        .map(|i| (i.span.start(), i.span.end()))
        .collect();
    let tokens = non_trivia_tokens_through(sources, source_id, text.len());
    let mut used_bare_bindings: BTreeSet<(DeclarationId, &'a str)> = BTreeSet::new();
    for r in names.references() {
        if r.source_unit() != source_unit || r.span().source_id() != source_id {
            continue;
        }
        let span = r.span();
        let in_import = import_spans
            .iter()
            .any(|&(s, e)| s <= span.start() && span.end() <= e);
        if in_import || span.end() > text.len() {
            continue;
        }
        let idx = tokens.partition_point(|t| t.span().start() < span.start());
        let preceded_by_dot = idx > 0
            && matches!(
                tokens[idx - 1].kind(),
                LexemeKind::Token(TokenKind::Symbol(Symbol::Dot | Symbol::QuestionDot))
            );
        if preceded_by_dot {
            continue;
        }
        let spelling = &text[span.start()..span.end()];
        match r.target() {
            UnitReferenceTarget::Declaration(id) => {
                used_bare_bindings.insert((*id, spelling));
            }
            UnitReferenceTarget::OverloadSet(ids) => {
                for id in ids {
                    used_bare_bindings.insert((*id, spelling));
                }
            }
            _ => {}
        }
    }
    used_bare_bindings
}

fn import_bound_name<'a>(import: &ImportDirective, text: &'a str) -> Option<&'a str> {
    import
        .alias
        .and_then(|a| {
            (!a.name_span.is_empty() && a.name_span.end() <= text.len())
                .then_some(&text[a.name_span.start()..a.name_span.end()])
        })
        .or_else(|| {
            import.segments.last().and_then(|s| {
                (s.span.start() <= s.span.end() && s.span.end() <= text.len())
                    .then_some(&text[s.span.start()..s.span.end()])
            })
        })
}

fn import_target_decls(
    names: &CompilationUnitNames,
    source_unit: SourceUnitId,
    source_id: SourceId,
    import: &ImportDirective,
) -> Vec<DeclarationId> {
    let mut target_decls: Vec<DeclarationId> = Vec::new();
    for r in names.references() {
        if r.source_unit() == source_unit
            && r.span().source_id() == source_id
            && import.span.start() <= r.span().start()
            && r.span().end() <= import.span.end()
        {
            match r.target() {
                UnitReferenceTarget::Declaration(id) => target_decls.push(*id),
                UnitReferenceTarget::OverloadSet(ids) => target_decls.extend(ids.iter().copied()),
                _ => {}
            }
        }
    }
    target_decls.sort_unstable();
    target_decls.dedup();
    target_decls
}

#[allow(clippy::too_many_arguments)]
pub(super) fn add_unused_import_actions(
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    if parsed.imports().is_empty() {
        return Ok(());
    }
    let used_bare_bindings =
        collect_used_bare_bindings(names, parsed, sources, source_unit, source_id, text);
    let lexemes = lex(sources, source_id)
        .map(|l| l.lexemes().to_vec())
        .unwrap_or_default();
    let mut claimed_used_bindings: BTreeSet<(Vec<DeclarationId>, &str)> = BTreeSet::new();
    for import in parsed.imports() {
        if import.wildcard_span.is_some() {
            continue;
        }
        let Some(bound_name) = import_bound_name(import, text) else {
            continue;
        };
        let target_decls = import_target_decls(names, source_unit, source_id, import);
        if target_decls.is_empty() {
            continue;
        }
        let is_used = target_decls
            .iter()
            .any(|id| used_bare_bindings.contains(&(*id, bound_name)));
        if is_used && claimed_used_bindings.insert((target_decls, bound_name)) {
            continue;
        }
        let imp_range = span_range(sources, import.span)?;
        if !ranges_overlap(imp_range, requested_range) {
            continue;
        }
        let edits = unused_import_delete_edits(sources, source_id, text, &lexemes, import.span)?;
        let edit =
            super::build_single_file_edits(uri, doc_version, edits, supports_document_changes);
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: "Remove unused import".to_owned(),
            kind: Some(CodeActionKind::QUICKFIX),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }
    Ok(())
}

/// 构造 `source.organizeImports` 代码操作：删除未使用与重复精确导入并按路径字典序规范化排序。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_organize_imports_action(
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let imports = parsed.imports();
    if imports.is_empty() {
        return Ok(());
    }
    let first = &imports[0];
    let last = &imports[imports.len() - 1];
    let block_start = first.span.start();
    let block_end = last.span.end();
    if block_start > block_end || block_end > text.len() {
        return Ok(());
    }
    let line_start = text[..block_start].rfind('\n').map_or(0, |i| i + 1);
    if !text[line_start..block_start]
        .bytes()
        .all(|b| b == b' ' || b == b'\t')
    {
        return Ok(());
    }
    let line_end = text[block_end..]
        .find('\n')
        .map_or(text.len(), |rel| block_end + rel);
    if !text[block_end..line_end]
        .bytes()
        .all(|b| matches!(b, b' ' | b'\t' | b'\r'))
    {
        return Ok(());
    }

    // Refuse to rewrite if comments or non-import tokens live inside the import block.
    let Ok(lexed) = lex(sources, source_id) else {
        return Ok(());
    };
    for lexeme in lexed.lexemes() {
        let s = lexeme.span();
        if s.end() <= line_start || s.start() >= line_end {
            continue;
        }
        match lexeme.kind() {
            LexemeKind::Trivia(TriviaKind::LineComment | TriviaKind::BlockComment) => {
                return Ok(());
            }
            LexemeKind::Trivia(_) | LexemeKind::Eof => {}
            _ => {
                let inside_import = imports
                    .iter()
                    .any(|imp| imp.span.start() <= s.start() && s.end() <= imp.span.end());
                if !inside_import {
                    return Ok(());
                }
            }
        }
    }

    let used_bare_bindings =
        collect_used_bare_bindings(names, parsed, sources, source_unit, source_id, text);
    let mut claimed_used_bindings: BTreeSet<(Vec<DeclarationId>, &str)> = BTreeSet::new();
    let mut seen_canonical: BTreeSet<String> = BTreeSet::new();
    let mut kept: Vec<((String, bool, String), String)> = Vec::new();

    for import in imports {
        let segs: Vec<&str> = import
            .segments
            .iter()
            .filter_map(|s| {
                (s.span.start() <= s.span.end() && s.span.end() <= text.len())
                    .then_some(&text[s.span.start()..s.span.end()])
            })
            .collect();
        if segs.is_empty() {
            continue;
        }
        let path = segs.join(".");
        let is_wildcard = import.wildcard_span.is_some();
        let alias = import
            .alias
            .and_then(|a| {
                (!a.name_span.is_empty() && a.name_span.end() <= text.len())
                    .then_some(&text[a.name_span.start()..a.name_span.end()])
            })
            .unwrap_or("");
        let canonical = if is_wildcard {
            format!("import {path}.*")
        } else if !alias.is_empty() {
            format!("import {path} as {alias}")
        } else {
            format!("import {path}")
        };

        if !is_wildcard {
            let Some(bound_name) = import_bound_name(import, text) else {
                continue;
            };
            let target_decls = import_target_decls(names, source_unit, source_id, import);
            if !target_decls.is_empty() {
                let is_used = target_decls
                    .iter()
                    .any(|id| used_bare_bindings.contains(&(*id, bound_name)));
                if !is_used || !claimed_used_bindings.insert((target_decls, bound_name)) {
                    continue;
                }
            }
        }
        if seen_canonical.insert(canonical.clone()) {
            kept.push(((path, is_wildcard, alias.to_owned()), canonical));
        }
    }

    kept.sort_by(|a, b| a.0.cmp(&b.0));
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let (replace_start, replace_end, new_text) = if kept.is_empty() {
        let delete_end =
            crate::code_actions_kernel::unused_import_delete_end(text.as_bytes(), block_end);
        (line_start, delete_end, String::new())
    } else {
        let joined = kept
            .into_iter()
            .map(|(_, line)| line)
            .collect::<Vec<_>>()
            .join(nl);
        (block_start, block_end, joined)
    };

    if new_text == text[replace_start..replace_end] {
        return Ok(());
    }

    let start_pos = utf16_position(sources, source_id, replace_start)?;
    let end_pos = utf16_position(sources, source_id, replace_end)?;
    let edit = super::build_single_file_edit(
        uri,
        doc_version,
        TextEdit::new(Range::new(start_pos, end_pos), new_text),
        supports_document_changes,
    );
    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
        title: "Organize imports".to_owned(),
        kind: Some(CodeActionKind::SOURCE_ORGANIZE_IMPORTS),
        edit: Some(edit),
        ..CodeAction::default()
    }));
    Ok(())
}

fn unused_import_delete_edits(
    sources: &SourceMap,
    source_id: SourceId,
    text: &str,
    lexemes: &[lang_frontend::lexer::Lexeme],
    import_span: lang_frontend::source::Span,
) -> Result<Vec<TextEdit>, PositionMappingError> {
    let bytes = text.as_bytes();
    let mut start_byte = import_span.start();
    let line_start = text[..start_byte].rfind(['\n', '\r']).map_or(0, |i| i + 1);
    let only_ws_before = bytes[line_start..start_byte]
        .iter()
        .all(|&b| matches!(b, b' ' | b'\t'));

    // Scan trivia after `import_span.end()` to find any trailing `;` even across block comments.
    let mut first_comment_start: Option<usize> = None;
    let mut last_comment_end: usize = import_span.end();
    let mut trailing_semi: Option<lang_frontend::source::Span> = None;
    let mut idx = lexemes.partition_point(|l| l.span().start() < import_span.end());
    while let Some(&tok) = lexemes.get(idx) {
        match tok.kind() {
            LexemeKind::Trivia(_) => {
                let slice = &text[tok.span().start()..tok.span().end()];
                if slice.starts_with("/*") {
                    first_comment_start.get_or_insert(tok.span().start());
                    last_comment_end = tok.span().end();
                } else if slice.starts_with("//") || slice.contains(['\n', '\r']) {
                    break;
                }
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::Semicolon)) => {
                trailing_semi = Some(tok.span());
                break;
            }
            _ => break,
        }
        idx += 1;
    }

    if let (Some(comment_start), Some(semi)) = (first_comment_start, trailing_semi) {
        if only_ws_before {
            start_byte = line_start;
        }
        let mut semi_start = semi.start();
        while semi_start > last_comment_end && matches!(bytes[semi_start - 1], b' ' | b'\t') {
            semi_start -= 1;
        }
        let mut semi_end = semi.end();
        let mut after_ws = semi_end;
        while after_ws < bytes.len() && matches!(bytes[after_ws], b' ' | b'\t') {
            after_ws += 1;
        }
        if after_ws == bytes.len() || matches!(bytes[after_ws], b'\n' | b'\r') {
            semi_end = after_ws;
        }
        return Ok(vec![
            TextEdit::new(
                Range::new(
                    utf16_position(sources, source_id, start_byte)?,
                    utf16_position(sources, source_id, comment_start)?,
                ),
                String::new(),
            ),
            TextEdit::new(
                Range::new(
                    utf16_position(sources, source_id, semi_start)?,
                    utf16_position(sources, source_id, semi_end)?,
                ),
                String::new(),
            ),
        ]);
    }

    let mut after_import = import_span.end();
    if let Some(semi) = trailing_semi {
        after_import = semi.end();
    }
    let end_byte = crate::code_actions_kernel::unused_import_delete_end(bytes, after_import);
    let consumed_line_end = end_byte == bytes.len()
        || (end_byte > import_span.end() && matches!(bytes[end_byte - 1], b'\n' | b'\r'));
    if only_ws_before && consumed_line_end {
        start_byte = line_start;
    }
    let start_pos = utf16_position(sources, source_id, start_byte)?;
    let end_pos = utf16_position(sources, source_id, end_byte)?;
    Ok(vec![TextEdit::new(
        Range::new(start_pos, end_pos),
        String::new(),
    )])
}
