//! `source.organizeImports` 实现：移除未使用导入、去重并按字典序排序（SPEC-0392 §822 & §833）。

use std::collections::BTreeSet;

use lang_frontend::{
    lexer::{LexemeKind, TriviaKind, lex},
    name_resolution::{CompilationUnitNames, DeclarationId, SourceUnitId},
    parser::ParsedFile,
    source::{SourceId, SourceMap},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::unused_imports::{collect_used_bare_bindings, import_bound_name, import_target_decls};
use crate::position_adapter::{PositionMappingError, utf16_position};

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
