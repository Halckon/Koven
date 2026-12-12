//! SPEC-0392 §903：`Lift 'return' out of 'if'` 与 `Lift 'return' out of 'when'` 重构。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::{ExpressionId, StatementId},
    parser::{Expression, ParsedFile, Statement},
    source::{SourceId, SourceMap, Span},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

use super::{
    super::{build_single_file_edits, ranges_overlap},
    invert_if_refactor::{is_else_if_child_of_outer_if, unwrap_unbraced_else_if},
};

const NON_EXHAUSTIVE_WHEN_CODE: &str = "L0111";

/// 针对所有分支末尾均为带值 `return <expr>` 的 `if` / `when` 语句，提供 `Lift 'return' out of '...'` 重构。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_lift_return_refactors(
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
    let mut handled: BTreeSet<(usize, usize)> = BTreeSet::new();

    for (_, stmt_node) in parsed.ast().statements().iter() {
        let Statement::Expression { expression } = *stmt_node.payload() else {
            continue;
        };
        let Ok(expr_node) = parsed.ast().expressions().get(expression) else {
            continue;
        };
        let expr_span = expr_node.span();
        if expr_span.source_id() != source_id {
            continue;
        }

        match expr_node.payload() {
            Expression::If { keyword_span, .. } => {
                if is_else_if_child_of_outer_if(parsed, expression, text) {
                    continue;
                }
                if !ranges_overlap(span_range(sources, *keyword_span)?, requested_range) {
                    continue;
                }
                if !handled.insert((expr_span.start(), expr_span.end())) {
                    continue;
                }
                let mut removals = Vec::new();
                if !collect_if_return_removals(parsed, expression, text, &mut removals)
                    || removals.is_empty()
                {
                    continue;
                }
                push_lift_return_action(
                    sources,
                    source_id,
                    uri,
                    doc_version,
                    expr_span.start(),
                    &removals,
                    "Lift 'return' out of 'if'",
                    supports_document_changes,
                    actions,
                )?;
            }
            Expression::When {
                keyword_span,
                entries,
                ..
            } => {
                if entries.is_empty()
                    || !ranges_overlap(span_range(sources, *keyword_span)?, requested_range)
                {
                    continue;
                }
                if !handled.insert((expr_span.start(), expr_span.end())) {
                    continue;
                }
                let has_else = entries.iter().any(|e| e.else_span.is_some());
                if !has_else && has_non_exhaustive_when_diag(snapshot, source_id, expr_span) {
                    continue;
                }
                let mut removals = Vec::new();
                let mut all_ok = true;
                for entry in entries {
                    let Some(rem) = extract_branch_trailing_return_removal(parsed, entry.body)
                    else {
                        all_ok = false;
                        break;
                    };
                    removals.push(rem);
                }
                if !all_ok || removals.is_empty() {
                    continue;
                }
                push_lift_return_action(
                    sources,
                    source_id,
                    uri,
                    doc_version,
                    expr_span.start(),
                    &removals,
                    "Lift 'return' out of 'when'",
                    supports_document_changes,
                    actions,
                )?;
            }
            _ => {}
        }
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn push_lift_return_action(
    sources: &SourceMap,
    source_id: SourceId,
    uri: &Uri,
    doc_version: Option<i32>,
    insert_offset: usize,
    removals: &[(usize, usize)],
    title: &str,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let mut edits = Vec::with_capacity(removals.len() + 1);
    let insert_pos = utf16_position(sources, source_id, insert_offset)?;
    edits.push(TextEdit::new(
        Range::new(insert_pos, insert_pos),
        "return ".to_owned(),
    ));
    for &(start, end) in removals {
        edits.push(TextEdit::new(
            Range::new(
                utf16_position(sources, source_id, start)?,
                utf16_position(sources, source_id, end)?,
            ),
            String::new(),
        ));
    }
    let edit = build_single_file_edits(uri, doc_version, edits, supports_document_changes);
    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
        title: title.to_owned(),
        kind: Some(CodeActionKind::REFACTOR_REWRITE),
        edit: Some(edit),
        ..CodeAction::default()
    }));
    Ok(())
}

fn collect_if_return_removals(
    parsed: &ParsedFile,
    if_expr_id: ExpressionId,
    text: &str,
    removals: &mut Vec<(usize, usize)>,
) -> bool {
    let Ok(node) = parsed.ast().expressions().get(if_expr_id) else {
        return false;
    };
    let Expression::If {
        then_branch,
        else_branch: Some(else_stmt),
        ..
    } = *node.payload()
    else {
        return false;
    };
    let Some(then_rem) = extract_branch_trailing_return_removal(parsed, then_branch) else {
        return false;
    };
    removals.push(then_rem);

    if let Some(nested_if) = unwrap_unbraced_else_if(parsed, else_stmt, text) {
        return collect_if_return_removals(parsed, nested_if, text, removals);
    }
    let Some(else_rem) = extract_branch_trailing_return_removal(parsed, else_stmt) else {
        return false;
    };
    removals.push(else_rem);
    true
}

fn extract_branch_trailing_return_removal(
    parsed: &ParsedFile,
    stmt_id: StatementId,
) -> Option<(usize, usize)> {
    let stmt_node = parsed.ast().statements().get(stmt_id).ok()?;
    let leaf_expr = match stmt_node.payload() {
        Statement::Block { elements } | Statement::ControlBody { elements } => {
            let last_id = *elements.last()?;
            let last_node = parsed.ast().statements().get(last_id).ok()?;
            match *last_node.payload() {
                Statement::Expression { expression } => expression,
                _ => return None,
            }
        }
        Statement::Expression { expression } => *expression,
        _ => return None,
    };
    let expr_node = parsed.ast().expressions().get(leaf_expr).ok()?;
    let Expression::Return {
        keyword_span,
        value: Some(val_id),
    } = *expr_node.payload()
    else {
        return None;
    };
    let val_node = parsed.ast().expressions().get(val_id).ok()?;
    if matches!(val_node.payload(), Expression::Error) {
        return None;
    }
    let start = keyword_span.start();
    let end = val_node.span().start();
    (start < end).then_some((start, end))
}

fn has_non_exhaustive_when_diag(
    snapshot: &UnitAnalysisSnapshot,
    source_id: SourceId,
    when_span: Span,
) -> bool {
    snapshot.diagnostics().iter().any(|d| {
        d.code().to_string() == NON_EXHAUSTIVE_WHEN_CODE
            && d.primary_span().source_id() == source_id
            && d.primary_span().start() >= when_span.start()
            && d.primary_span().end() <= when_span.end()
    })
}
