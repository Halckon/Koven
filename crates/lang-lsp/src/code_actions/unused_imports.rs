//! 未使用精确导入的 QuickFix 删除与 `source.organizeImports` 整理逻辑（独立拆分以保持 `code_actions.rs` 精简）。

use std::collections::BTreeSet;

use lang_frontend::{
    lexer::{LexemeKind, Symbol, TokenKind},
    name_resolution::{CompilationUnitNames, DeclarationId, SourceUnitId, UnitReferenceTarget},
    parser::{ImportDirective, ParsedFile},
    source::{SourceId, SourceMap},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Position, Range, TextEdit, Uri};

use super::{build_single_file_edit, ranges_overlap};
use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    scope_query::non_trivia_tokens_through,
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

const PACKAGE_PATH_MISMATCH_CODE: &str = "L0146";
const UNRESOLVED_IMPORT_TARGET_CODE: &str = "L0148";
const INVISIBLE_IMPORT_TARGET_CODE: &str = "L0149";

pub(super) fn collect_used_bare_bindings<'a>(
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
    // `receiver.name` 不是裸名引用，但它让扩展的 import 成为必需。此处不看 receiver 是否匹配：
    // 类型检查可能因其他错误未完成，宁可少报未使用，也不删掉仍需要的 import。
    for lookup in names.extension_lookups() {
        let span = lookup.span();
        if lookup.source_unit() == source_unit && span.source_id() == source_id {
            let spelling = &text[span.start()..span.end()];
            used_bare_bindings.extend(lookup.explicit().iter().map(|id| (*id, spelling)));
        }
    }
    used_bare_bindings
}

pub(super) fn import_bound_name<'a>(import: &ImportDirective, text: &'a str) -> Option<&'a str> {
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

pub(super) fn import_target_decls(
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

/// 收集当前文件中所有未使用（或重复绑定）的精确导入在 `parsed.imports()` 中的下标。
pub(super) fn collect_unused_import_indices(
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
) -> BTreeSet<usize> {
    let mut unused = BTreeSet::new();
    if parsed.imports().is_empty() {
        return unused;
    }
    let used_bare_bindings =
        collect_used_bare_bindings(names, parsed, sources, source_unit, source_id, text);
    let mut claimed_used_bindings: BTreeSet<(Vec<DeclarationId>, &str)> = BTreeSet::new();
    for (imp_idx, import) in parsed.imports().iter().enumerate() {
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
        unused.insert(imp_idx);
    }
    unused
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
    let unused =
        collect_unused_import_indices(names, parsed, sources, source_unit, source_id, text);
    if unused.is_empty() {
        return Ok(());
    }
    let lexemes = lang_frontend::lexer::lex(sources, source_id)
        .map(|l| l.lexemes().to_vec())
        .unwrap_or_default();
    for imp_idx in unused {
        let import = &parsed.imports()[imp_idx];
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

/// `L0148`（`UNRESOLVED_IMPORT_TARGET`）QuickFix：删除无法解析的 `import` 语句（SPEC-0392 §838）。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_unresolved_import_actions(
    snapshot: &UnitAnalysisSnapshot,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    add_package_path_mismatch_actions(
        snapshot,
        parsed,
        sources,
        source_id,
        text,
        uri,
        doc_version,
        requested_range,
        supports_document_changes,
        actions,
    )?;
    if parsed.imports().is_empty() {
        return Ok(());
    }
    let mut matched_imports: std::collections::BTreeMap<usize, &'static str> = Default::default();
    for diag in snapshot.diagnostics() {
        if diag.primary_span().source_id() != source_id {
            continue;
        }
        let title = match diag.code().to_string().as_str() {
            UNRESOLVED_IMPORT_TARGET_CODE => "Remove unresolved import",
            INVISIBLE_IMPORT_TARGET_CODE => "Remove inaccessible import",
            _ => continue,
        };
        let span = diag.primary_span();
        if let Some((idx, imp)) = parsed
            .imports()
            .iter()
            .enumerate()
            .find(|(_, imp)| imp.span.start() <= span.start() && span.end() <= imp.span.end())
        {
            let imp_range = span_range(sources, imp.span)?;
            if ranges_overlap(imp_range, requested_range) {
                matched_imports.entry(idx).or_insert(title);
            }
        }
    }
    if matched_imports.is_empty() {
        return Ok(());
    }
    let lexemes = lang_frontend::lexer::lex(sources, source_id)
        .map(|l| l.lexemes().to_vec())
        .unwrap_or_default();
    for (imp_idx, title) in matched_imports {
        let import = &parsed.imports()[imp_idx];
        let edits = unused_import_delete_edits(sources, source_id, text, &lexemes, import.span)?;
        let edit =
            super::build_single_file_edits(uri, doc_version, edits, supports_document_changes);
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: title.to_owned(),
            kind: Some(CodeActionKind::QUICKFIX),
            is_preferred: Some(true),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn add_package_path_mismatch_actions(
    snapshot: &UnitAnalysisSnapshot,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mismatches = snapshot
        .name_snapshot()
        .names()
        .index()
        .package_path_mismatches();
    let mut handled: BTreeSet<usize> = BTreeSet::new();
    for diag in snapshot.diagnostics() {
        if diag.primary_span().source_id() != source_id
            || diag.code().to_string() != PACKAGE_PATH_MISMATCH_CODE
            || !handled.insert(diag.primary_span().start())
        {
            continue;
        }
        let diag_range = span_range(sources, diag.primary_span())?;
        if !ranges_overlap(diag_range, requested_range) {
            continue;
        }
        let Some(mismatch) = mismatches
            .iter()
            .find(|m| m.primary_span() == diag.primary_span())
        else {
            continue;
        };
        if mismatch.expected().is_default() {
            let Some(pkg) = parsed.package() else {
                continue;
            };
            let bytes = text.as_bytes();
            let line_start = text[..pkg.span.start()]
                .rfind(['\n', '\r'])
                .map_or(0, |i| i + 1);
            let only_ws_before = bytes[line_start..pkg.span.start()]
                .iter()
                .all(|&b| matches!(b, b' ' | b'\t'));
            let mut end = pkg.span.end();
            while end < bytes.len() && matches!(bytes[end], b' ' | b'\t' | b';') {
                end += 1;
            }
            let end_byte = crate::code_actions_kernel::unused_import_delete_end(bytes, end);
            let start_byte = if only_ws_before
                && (end_byte == bytes.len()
                    || (end_byte > pkg.span.end() && matches!(bytes[end_byte - 1], b'\n' | b'\r')))
            {
                line_start
            } else {
                pkg.span.start()
            };
            let del_range = Range::new(
                utf16_position(sources, source_id, start_byte)?,
                utf16_position(sources, source_id, end_byte)?,
            );
            let edit = build_single_file_edit(
                uri,
                doc_version,
                TextEdit::new(del_range, String::new()),
                supports_document_changes,
            );
            actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                title: "Remove 'package' declaration".to_owned(),
                kind: Some(CodeActionKind::QUICKFIX),
                is_preferred: Some(true),
                edit: Some(edit),
                ..CodeAction::default()
            }));
            continue;
        }
        let expected_name = mismatch.expected().segments().join(".");
        if let Some(pkg) = parsed.package() {
            let edit = build_single_file_edit(
                uri,
                doc_version,
                TextEdit::new(
                    span_range(sources, pkg.span)?,
                    format!("package {expected_name}"),
                ),
                supports_document_changes,
            );
            actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                title: format!("Update package declaration to '{expected_name}'"),
                kind: Some(CodeActionKind::QUICKFIX),
                is_preferred: Some(true),
                edit: Some(edit),
                ..CodeAction::default()
            }));
        } else {
            let insert_pos = Position::new(0, 0);
            let suffix = if text.is_empty() || text.starts_with(['\n', '\r']) {
                nl
            } else if nl == "\r\n" {
                "\r\n\r\n"
            } else {
                "\n\n"
            };
            let edit = build_single_file_edit(
                uri,
                doc_version,
                TextEdit::new(
                    Range::new(insert_pos, insert_pos),
                    format!("package {expected_name}{suffix}"),
                ),
                supports_document_changes,
            );
            actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                title: format!("Add package declaration 'package {expected_name}'"),
                kind: Some(CodeActionKind::QUICKFIX),
                is_preferred: Some(true),
                edit: Some(edit),
                ..CodeAction::default()
            }));
        }
    }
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

#[cfg(test)]
mod tests;
