//! `source.organizeImports` 实现：移除未使用导入、去重并按字典序排序（SPEC-0392 §833）。

use std::collections::BTreeSet;

use lang_frontend::{
    lexer::{LexemeKind, TriviaKind, lex},
    name_resolution::{CompilationUnitNames, SourceUnitId},
    parser::ParsedFile,
    source::{SourceId, SourceMap},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::position_adapter::{PositionMappingError, utf16_position};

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
    if first.span.start() > last.span.end() || last.span.end() > text.len() {
        return Ok(());
    }

    // Do not rewrite the import block if comments are interleaved inside it.
    if let Ok(lexed) = lex(sources, source_id) {
        let has_interleaved_comment = lexed.lexemes().iter().any(|l| {
            l.span().start() >= first.span.start()
                && l.span().end() <= last.span.end()
                && matches!(
                    l.kind(),
                    LexemeKind::Trivia(TriviaKind::LineComment | TriviaKind::BlockComment)
                )
        });
        if has_interleaved_comment {
            return Ok(());
        }
    }

    let unused = super::unused_imports::collect_unused_import_indices(
        names,
        parsed,
        sources,
        source_unit,
        source_id,
        text,
    );

    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut kept: Vec<String> = Vec::new();
    for (idx, imp) in imports.iter().enumerate() {
        if unused.contains(&idx) || imp.span.end() > text.len() {
            continue;
        }
        let raw = text[imp.span.start()..imp.span.end()].trim().to_owned();
        if !raw.is_empty() && seen.insert(raw.clone()) {
            kept.push(raw);
        }
    }
    kept.sort();

    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let bytes = text.as_bytes();
    let first_line_start = text[..first.span.start()]
        .rfind(['\n', '\r'])
        .map_or(0, |i| i + 1);
    let only_ws_before_first = bytes[first_line_start..first.span.start()]
        .iter()
        .all(|&b| matches!(b, b' ' | b'\t'));
    let block_start = if only_ws_before_first {
        first_line_start
    } else {
        first.span.start()
    };

    let mut block_end = last.span.end();
    while block_end < bytes.len() && matches!(bytes[block_end], b' ' | b'\t') {
        block_end += 1;
    }
    if block_end < bytes.len() && bytes[block_end] == b';' {
        block_end += 1;
        while block_end < bytes.len() && matches!(bytes[block_end], b' ' | b'\t') {
            block_end += 1;
        }
    }

    let replacement = if kept.is_empty() {
        if only_ws_before_first {
            if block_end + 1 < bytes.len()
                && bytes[block_end] == b'\r'
                && bytes[block_end + 1] == b'\n'
            {
                block_end += 2;
            } else if block_end < bytes.len() && matches!(bytes[block_end], b'\n' | b'\r') {
                block_end += 1;
            }
        }
        String::new()
    } else {
        kept.join(nl)
    };

    if text[block_start..block_end] == replacement {
        return Ok(());
    }

    let range = Range::new(
        utf16_position(sources, source_id, block_start)?,
        utf16_position(sources, source_id, block_end)?,
    );
    let edit = super::build_single_file_edits(
        uri,
        doc_version,
        vec![TextEdit::new(range, replacement)],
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
