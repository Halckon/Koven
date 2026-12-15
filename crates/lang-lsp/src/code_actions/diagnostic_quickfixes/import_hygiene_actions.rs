//! SPEC-0392 §905：`L0054`/`L0148`/`L0149` 导入卫生 QuickFix：
//! - `L0054`（通配符导入带 `as` 别名）：`Remove alias from wildcard import`
//! - `L0148`（未解析的导入目标）：`Remove unresolved import`
//! - `L0149`（不可访问的导入目标，且严格限定在 `parsed.imports()` 内）：`Remove inaccessible import`

use std::collections::BTreeSet;

use lang_frontend::{
    parser::ParsedFile,
    source::{SourceId, SourceMap, Span},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

use super::super::{build_single_file_edit, ranges_overlap};

const WILDCARD_IMPORT_ALIAS_CODE: &str = "L0054";
const UNRESOLVED_IMPORT_TARGET_CODE: &str = "L0148";
const INVISIBLE_IMPORT_TARGET_CODE: &str = "L0149";

/// 为当前文档内与 `requested_range` 重叠的 `L0054`/`L0148`/`L0149` 导入诊断生成 QuickFix。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_import_hygiene_quickfixes(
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
    let mut handled: BTreeSet<(u8, usize, usize)> = BTreeSet::new();

    for diag in snapshot.diagnostics() {
        let diag_span = diag.primary_span();
        if diag_span.source_id() != source_id {
            continue;
        }
        let code = diag.code().to_string();
        let kind_tag = match code.as_str() {
            WILDCARD_IMPORT_ALIAS_CODE => 0_u8,
            UNRESOLVED_IMPORT_TARGET_CODE => 1_u8,
            INVISIBLE_IMPORT_TARGET_CODE => 2_u8,
            _ => continue,
        };
        let Some(import_dir) = parsed.imports().iter().find(|imp| {
            imp.span.source_id() == source_id
                && imp.span.start() <= diag_span.start()
                && diag_span.end() <= imp.span.end()
        }) else {
            continue;
        };
        let diag_range = span_range(sources, diag_span)?;
        let import_range = span_range(sources, import_dir.span)?;
        if !ranges_overlap(diag_range, requested_range)
            && !ranges_overlap(import_range, requested_range)
        {
            continue;
        }

        match kind_tag {
            0 => {
                let Some(wildcard_span) = import_dir.wildcard_span else {
                    continue;
                };
                let del_start = wildcard_span.end();
                let del_end = import_dir.span.end();
                if del_start >= del_end
                    || diag_span.start() < del_start
                    || !handled.insert((kind_tag, del_start, del_end))
                {
                    continue;
                }
                let range = Range::new(
                    utf16_position(sources, source_id, del_start)?,
                    utf16_position(sources, source_id, del_end)?,
                );
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(range, String::new()),
                    supports_document_changes,
                );
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: "Remove alias from wildcard import".to_owned(),
                    kind: Some(CodeActionKind::QUICKFIX),
                    is_preferred: Some(true),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
            }
            1 | 2 => {
                let (del_start, del_end) = import_line_deletion_range(text, import_dir.span);
                if del_start >= del_end || !handled.insert((kind_tag, del_start, del_end)) {
                    continue;
                }
                let title = if kind_tag == 1 {
                    "Remove unresolved import"
                } else {
                    "Remove inaccessible import"
                };
                let range = Range::new(
                    utf16_position(sources, source_id, del_start)?,
                    utf16_position(sources, source_id, del_end)?,
                );
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(range, String::new()),
                    supports_document_changes,
                );
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: title.to_owned(),
                    kind: Some(CodeActionKind::QUICKFIX),
                    is_preferred: Some(true),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
            }
            _ => {}
        }
    }

    Ok(())
}

fn import_line_deletion_range(text: &str, span: Span) -> (usize, usize) {
    let bytes = text.as_bytes();
    let mut line_start = span.start();
    while line_start > 0 && bytes[line_start - 1] != b'\n' {
        line_start -= 1;
    }
    let only_indent_before = bytes[line_start..span.start()]
        .iter()
        .all(|&b| b == b' ' || b == b'\t');

    let mut after = span.end();
    if bytes.get(after) == Some(&b';') {
        after += 1;
    }
    let mut scan = after;
    while scan < bytes.len() && (bytes[scan] == b' ' || bytes[scan] == b'\t') {
        scan += 1;
    }

    if only_indent_before {
        if bytes.get(scan) == Some(&b'\r') && bytes.get(scan + 1) == Some(&b'\n') {
            return (line_start, scan + 2);
        }
        if bytes.get(scan) == Some(&b'\n') {
            return (line_start, scan + 1);
        }
        if scan == bytes.len() {
            return (line_start, scan);
        }
    }

    (span.start(), after)
}
