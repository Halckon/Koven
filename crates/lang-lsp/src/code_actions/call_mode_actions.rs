//! SPEC-0392 §881 `L0122` 调用参数模式不匹配 QuickFix：
//! - 为缺失 `&` 的 `inout` place 实参提供 `Add '&' for inout argument`（兼容命名实参 `param = x` -> `param = &x`）
//! - 为非 `inout` 参数上的多余 `&` 提供 `Remove unexpected '&'`（守护 `inout` 参数传入非 place 表达式如 `inc(&42)`）

use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    diagnostic::DiagnosticDetail,
    parser::{CallArgument, Expression, Item, ParameterModeMarker, ParsedFile, ValueParameter},
    source::{SourceId, SourceMap, Span},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    position_adapter::{PositionMappingError, span_range},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

use super::{build_single_file_edit, ranges_overlap};

const CALL_ARGUMENT_MODE_CODE: &str = "L0122";

/// 为当前文档内与 `requested_range` 重叠的 `L0122` 诊断生成参数模式 QuickFix。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_call_mode_l0122_quickfixes(
    snapshot: &UnitAnalysisSnapshot,
    parsed: &ParsedFile,
    parsed_files: &[ParsedFile],
    sources: &SourceMap,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let mut emitted: BTreeSet<(usize, usize, &'static str)> = BTreeSet::new();

    for diag in snapshot.diagnostics() {
        if diag.code().to_string() != CALL_ARGUMENT_MODE_CODE
            || diag.primary_span().source_id() != source_id
        {
            continue;
        }
        let diag_span = diag.primary_span();
        let diag_range = span_range(sources, diag_span)?;
        if !ranges_overlap(diag_range, requested_range) {
            continue;
        }
        let param_label_span = diag.details().iter().find_map(|detail| match detail {
            DiagnosticDetail::Label(label)
                if label.message() == "parameter contract declared here" =>
            {
                Some(label.span())
            }
            _ => None,
        });
        let declared_param = param_label_span.and_then(|s| find_value_parameter(parsed_files, s));
        let param_is_inout = declared_param
            .is_some_and(|p| matches!(p.mode_marker, Some(ParameterModeMarker::Inout(_))));

        let Some(arg) = find_matching_call_argument(parsed, diag_span) else {
            continue;
        };
        let Ok(value_node) = parsed.ast().expressions().get(arg.value) else {
            continue;
        };
        let value_span = value_node.span();

        match arg.mode_marker {
            None if arg.span == diag_span => {
                // Missing `&`: only suggest when argument expression is an inout place syntax
                // and (if parameter declaration is known) parameter is indeed `inout`.
                if !is_inout_place_syntax(parsed, arg.value) {
                    continue;
                }
                if declared_param.is_some() && !param_is_inout {
                    continue;
                }
                let title = "Add '&' for inout argument";
                if !emitted.insert((value_span.start(), value_span.start(), title)) {
                    continue;
                }
                let value_range = span_range(sources, value_span)?;
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(
                        Range::new(value_range.start, value_range.start),
                        "&".to_owned(),
                    ),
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
            Some(ParameterModeMarker::Inout(amp_span)) if amp_span == diag_span => {
                // Unexpected `&`: never remove `&` when the parameter actually expects `inout`
                // (e.g., `inc(&42)` where the error is a non-place operand, not an unexpected `&`).
                if param_is_inout {
                    continue;
                }
                let mut delete_end = amp_span.end();
                let limit = value_span.start().min(text.len());
                if delete_end <= limit {
                    let bytes = text.as_bytes();
                    while delete_end < limit && matches!(bytes[delete_end], b' ' | b'\t') {
                        delete_end += 1;
                    }
                }
                let title = "Remove unexpected '&'";
                if !emitted.insert((amp_span.start(), delete_end, title)) {
                    continue;
                }
                let start_pos = span_range(sources, amp_span)?.start;
                let end_pos =
                    crate::position_adapter::utf16_position(sources, source_id, delete_end)?;
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(Range::new(start_pos, end_pos), String::new()),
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

fn find_matching_call_argument(parsed: &ParsedFile, diag_span: Span) -> Option<CallArgument> {
    for (_, node) in parsed.ast().expressions().iter() {
        let Expression::Call { arguments, .. } = node.payload() else {
            continue;
        };
        for &arg in arguments {
            if arg.span == diag_span {
                return Some(arg);
            }
            if let Some(ParameterModeMarker::Inout(amp_span)) = arg.mode_marker
                && amp_span == diag_span
            {
                return Some(arg);
            }
        }
    }
    None
}

fn find_value_parameter(parsed_files: &[ParsedFile], param_span: Span) -> Option<&ValueParameter> {
    let parsed = parsed_files
        .iter()
        .find(|p| p.source_id() == param_span.source_id())?;
    for (_, node) in parsed.ast().items().iter() {
        let Item::Function { parameters, .. } = node.payload() else {
            continue;
        };
        if let Some(param) = parameters.iter().find(|p| p.span == param_span) {
            return Some(param);
        }
    }
    None
}

fn is_inout_place_syntax(parsed: &ParsedFile, mut expr: ExpressionId) -> bool {
    loop {
        let Ok(node) = parsed.ast().expressions().get(expr) else {
            return false;
        };
        match node.payload() {
            Expression::Group { expression } => expr = *expression,
            Expression::Name | Expression::Index { .. } => return true,
            Expression::Member { safe: false, .. } => return true,
            _ => return false,
        }
    }
}
