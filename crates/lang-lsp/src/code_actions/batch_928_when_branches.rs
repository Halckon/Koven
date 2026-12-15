//! SPEC-0392 §928: `Add remaining branches` 穷尽补全 QuickFix。

use lang_frontend::{
    name_resolution::{CompilationUnitNames, DeclarationId, SourceUnitId},
    parser::{Expression, Item, NameMarker, ParsedFile, Statement},
    source::{SourceId, SourceMap},
    type_checking::CompilationUnitTypes,
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{build_single_file_edit, ranges_overlap};
use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    when_exhaustiveness::missing_when_branches,
};

/// 为与 `requested_range` 重叠且尚未穷尽的闭合域 `when` 表达式提供 `Add remaining branches` QuickFix。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_missing_when_branch_actions(
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    visible_types: &[(String, DeclarationId)],
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };

    // Collect innermost overlapping non-exhaustive `when` expressions first.
    let mut candidates: Vec<(
        usize,
        lang_frontend::source::Span,
        Vec<String>,
        usize,
        String,
    )> = Vec::new();
    for (_, node) in parsed.ast().expressions().iter() {
        let Expression::When {
            subject: Some(subj),
            entries,
            ..
        } = node.payload()
        else {
            continue;
        };
        let when_range = span_range(sources, node.span())?;
        if !ranges_overlap(when_range, requested_range) {
            continue;
        }
        if is_error_shadowed_at(parsed, text, node.span()) {
            continue;
        }
        let missing = missing_when_branches(
            typed,
            names,
            parsed,
            source_unit,
            *subj,
            entries,
            visible_types,
        );
        if missing.is_empty() {
            continue;
        }
        let Some(slice) = text.get(node.span().start()..node.span().end()) else {
            continue;
        };
        let Some(rel_close) = slice.rfind('}') else {
            continue;
        };
        let close_brace = node.span().start() + rel_close;
        let branch_indent = entries
            .last()
            .map(|e| line_indent_at(text, e.span.start()).to_owned())
            .unwrap_or_else(|| format!("{}    ", line_indent_at(text, node.span().start())));
        let patterns: Vec<String> = missing.into_iter().map(|b| b.pattern()).collect();
        candidates.push((
            node.span().len(),
            node.span(),
            patterns,
            close_brace,
            branch_indent,
        ));
    }

    candidates.sort_by_key(|(len, ..)| *len);
    // Offer the innermost matching `when` to avoid duplicate actions on nested `when`.
    let Some((_, when_span, patterns, close_brace, branch_indent)) = candidates.into_iter().next()
    else {
        return Ok(());
    };

    let generated = patterns
        .iter()
        .map(|pat| format!("{branch_indent}{pat} -> error(\"TODO\")"))
        .collect::<Vec<_>>()
        .join(nl);

    let line_start = text[..close_brace].rfind('\n').map_or(0, |idx| idx + 1);
    let close_on_own_line = text[line_start..close_brace]
        .bytes()
        .all(|b| b == b' ' || b == b'\t');

    let (insert_offset, new_text) = if close_on_own_line {
        (line_start, format!("{generated}{nl}"))
    } else {
        let closing_indent = line_indent_at(text, when_span.start());
        (close_brace, format!("{nl}{generated}{nl}{closing_indent}"))
    };

    let insert_pos = utf16_position(sources, source_id, insert_offset)?;
    let edit = build_single_file_edit(
        uri,
        doc_version,
        TextEdit::new(Range::new(insert_pos, insert_pos), new_text),
        supports_document_changes,
    );
    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
        title: "Add remaining branches".to_owned(),
        kind: Some(CodeActionKind::QUICKFIX),
        is_preferred: Some(true),
        edit: Some(edit),
        ..CodeAction::default()
    }));
    Ok(())
}

fn line_indent_at(text: &str, offset: usize) -> &str {
    let clamped = offset.min(text.len());
    let line_start = text[..clamped].rfind('\n').map_or(0, |idx| idx + 1);
    let tail = &text[line_start..];
    let indent_len = tail
        .bytes()
        .take_while(|b| *b == b' ' || *b == b'\t')
        .count();
    &tail[..indent_len]
}

pub(super) fn is_error_shadowed_at(
    parsed: &ParsedFile,
    text: &str,
    when_span: lang_frontend::source::Span,
) -> bool {
    let is_error_name = |marker: &NameMarker| matches!(marker, NameMarker::Present(sp) if text.get(sp.start()..sp.end()) == Some("error"));
    for (_, item_node) in parsed.ast().items().iter() {
        let sp = item_node.span();
        if sp.source_id() != when_span.source_id() {
            continue;
        }
        match item_node.payload() {
            Item::Function {
                name, parameters, ..
            } => {
                if is_error_name(name) {
                    return true;
                }
                if sp.start() <= when_span.start()
                    && when_span.end() <= sp.end()
                    && parameters.iter().any(|p| is_error_name(&p.name))
                {
                    return true;
                }
            }
            Item::Variable { name, .. } | Item::Constant { name, .. }
                if is_error_name(name) && sp.start() < when_span.start() =>
            {
                return true;
            }
            _ => {}
        }
    }
    for (_, stmt_node) in parsed.ast().statements().iter() {
        let sp = stmt_node.span();
        if sp.source_id() != when_span.source_id() || sp.start() >= when_span.start() {
            continue;
        }
        match stmt_node.payload() {
            Statement::LocalDestructuring { bindings, .. }
                if bindings.iter().any(is_error_name) =>
            {
                return true;
            }
            Statement::For { binding, .. }
                if sp.start() <= when_span.start()
                    && when_span.end() <= sp.end()
                    && match binding {
                        lang_frontend::parser::ForBinding::Name(m) => is_error_name(m),
                        lang_frontend::parser::ForBinding::Destructuring { names, .. } => {
                            names.iter().any(is_error_name)
                        }
                    } =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}
