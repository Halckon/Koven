//! 多参调用实参名补全与移除重构：`Add names to call arguments` / `Remove argument names`（`refactor.rewrite`，SPEC-0392 §867、§869）。

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::SourceUnitId,
    parser::{CallArgument, Expression, ParameterModeMarker, ParsedFile},
    source::{SourceId, SourceMap},
};
use lsp_types::{
    CodeAction, CodeActionKind, CodeActionOrCommand, ParameterLabel, Range, TextEdit, Uri,
};

use super::{build_single_file_edits, ranges_overlap};
use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn add_named_arguments_refactor_actions(
    snapshot: &UnitAnalysisSnapshot,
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
    let mut best_call: Option<(usize, ExpressionId)> = None;
    for (expr_id, node) in parsed.ast().expressions().iter() {
        let Expression::Call { arguments, .. } = node.payload() else {
            continue;
        };
        if arguments.is_empty() {
            continue;
        }
        let span = node.span();
        if span.source_id() != source_id || span.end() > text.len() {
            continue;
        }
        if !ranges_overlap(span_range(sources, span)?, requested_range) {
            continue;
        }
        let width = span.end() - span.start();
        if best_call.is_none_or(|(best_w, _)| width < best_w) {
            best_call = Some((width, expr_id));
        }
    }

    let Some((_, call_id)) = best_call else {
        return Ok(());
    };
    let Ok(call_node) = parsed.ast().expressions().get(call_id) else {
        return Ok(());
    };
    let Expression::Call {
        callee,
        type_arguments_span,
        arguments,
        ..
    } = call_node.payload()
    else {
        return Ok(());
    };

    let search_from = match type_arguments_span {
        Some(ts) => ts.end(),
        None => match parsed.ast().expressions().get(*callee) {
            Ok(c) => c.span().end(),
            Err(_) => return Ok(()),
        },
    };
    let call_span = call_node.span();
    if search_from >= call_span.end() {
        return Ok(());
    }
    let Some(rel_lparen) = text[search_from..call_span.end()].find('(') else {
        return Ok(());
    };
    let query_offset = search_from + rel_lparen + 1;

    let Some(help) =
        crate::signature_help::signature_help_at(snapshot, source_unit, source_id, query_offset)
    else {
        return Ok(());
    };
    let active_idx = help.active_signature.unwrap_or(0) as usize;
    let Some(sig) = help
        .signatures
        .get(active_idx)
        .or_else(|| help.signatures.first())
    else {
        return Ok(());
    };
    let Some(params) = &sig.parameters else {
        return Ok(());
    };
    let param_names: Vec<Option<&str>> = params
        .iter()
        .map(|p| match &p.label {
            ParameterLabel::Simple(label) => extract_param_name_from_label(label),
            ParameterLabel::LabelOffsets(_) => None,
        })
        .collect();

    // 1. Add names to call arguments (SPEC-0392 §867): multi-arg calls with leading positional args.
    let positional_args: Vec<&CallArgument> = arguments
        .iter()
        .take_while(|a| a.named_prefix.is_none())
        .collect();
    let is_intrinsic = parsed
        .ast()
        .expressions()
        .get(*callee)
        .ok()
        .is_some_and(|n| {
            matches!(n.payload(), Expression::Name)
                && matches!(sources.slice(n.span()), Ok("replace" | "swap"))
        });

    if arguments.len() >= 2
        && !positional_args.is_empty()
        && !is_intrinsic
        && param_names.len() >= positional_args.len()
    {
        let mut add_edits = Vec::with_capacity(positional_args.len());
        let mut valid = true;
        for (idx, arg) in positional_args.iter().enumerate() {
            if is_lambda_expr(parsed, arg.value)
                || arg.span.source_id() != source_id
                || arg.span.is_empty()
            {
                valid = false;
                break;
            }
            let Some(Some(param_name)) = param_names.get(idx) else {
                valid = false;
                break;
            };
            if param_name.is_empty() || *param_name == "_" {
                valid = false;
                break;
            }
            let insert_pos = utf16_position(sources, source_id, arg.span.start())?;
            add_edits.push(TextEdit::new(
                Range::new(insert_pos, insert_pos),
                format!("{param_name} = "),
            ));
        }
        if valid && !add_edits.is_empty() {
            actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                title: "Add names to call arguments".to_owned(),
                kind: Some(CodeActionKind::REFACTOR_REWRITE),
                edit: Some(build_single_file_edits(
                    uri,
                    doc_version,
                    add_edits,
                    supports_document_changes,
                )),
                ..CodeAction::default()
            }));
        }
    }

    // 2. Remove argument names (SPEC-0392 §869): only when named args are in canonical parameter order.
    let has_named = arguments.iter().any(|a| a.named_prefix.is_some());
    if has_named && param_names.len() >= arguments.len() {
        let mut remove_edits = Vec::new();
        let mut canonical = true;
        for (idx, arg) in arguments.iter().enumerate() {
            let Some(prefix) = arg.named_prefix else {
                continue;
            };
            let Some(Some(expected)) = param_names.get(idx) else {
                canonical = false;
                break;
            };
            if sources.slice(prefix.name_span) != Ok(*expected) {
                canonical = false;
                break;
            }
            let value_start = match arg.mode_marker {
                Some(
                    ParameterModeMarker::Inout(s)
                    | ParameterModeMarker::Own(s)
                    | ParameterModeMarker::Borrow(s),
                ) => s.start(),
                None => match parsed.ast().expressions().get(arg.value) {
                    Ok(v) => v.span().start(),
                    Err(_) => {
                        canonical = false;
                        break;
                    }
                },
            };
            if prefix.name_span.source_id() != source_id
                || prefix.name_span.start() >= value_start
                || value_start > text.len()
            {
                canonical = false;
                break;
            }
            let del_range = Range::new(
                utf16_position(sources, source_id, prefix.name_span.start())?,
                utf16_position(sources, source_id, value_start)?,
            );
            remove_edits.push(TextEdit::new(del_range, String::new()));
        }
        if canonical && !remove_edits.is_empty() {
            actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                title: "Remove argument names".to_owned(),
                kind: Some(CodeActionKind::REFACTOR_REWRITE),
                edit: Some(build_single_file_edits(
                    uri,
                    doc_version,
                    remove_edits,
                    supports_document_changes,
                )),
                ..CodeAction::default()
            }));
        }
    }

    Ok(())
}

fn is_lambda_expr(parsed: &ParsedFile, mut expr_id: ExpressionId) -> bool {
    for _ in 0..8 {
        let Ok(node) = parsed.ast().expressions().get(expr_id) else {
            return false;
        };
        match node.payload() {
            Expression::Group { expression } => expr_id = *expression,
            Expression::Lambda { .. } => return true,
            _ => return false,
        }
    }
    false
}

fn extract_param_name_from_label(label: &str) -> Option<&str> {
    let (lhs, _) = label.split_once(':')?;
    let trimmed = lhs.trim();
    let name = trimmed
        .strip_prefix("inout ")
        .or_else(|| trimmed.strip_prefix("own "))
        .or_else(|| trimmed.strip_prefix("borrow "))
        .unwrap_or(trimmed)
        .trim();
    (!name.is_empty()).then_some(name)
}
