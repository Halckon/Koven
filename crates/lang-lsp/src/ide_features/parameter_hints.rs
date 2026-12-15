//! 调用实参名称 Inlay Hints（`InlayHintKind::PARAMETER`，SPEC-0392 §864）。

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::SourceUnitId,
    parser::{Expression, ParsedFile},
    source::{SourceId, SourceMap},
};
use lsp_types::{InlayHint, InlayHintKind, InlayHintLabel, ParameterLabel, Range};

use crate::{
    position_adapter::{PositionMappingError, span_range},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

/// 为指定源码范围的多参调用生成 `InlayHintKind::PARAMETER` 实参名提示。
///
/// 遵循低噪音策略：
/// - 仅针对 `arguments.len() >= 2` 的调用生成参数名提示；
/// - 跳过已显式命名实参、尾随 lambda 实参及裸标识符名与形参名一致的实参。
pub(super) fn append_parameter_inlay_hints(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    source_id: SourceId,
    range: Range,
    hints: &mut Vec<InlayHint>,
) -> Result<(), PositionMappingError> {
    let sources = snapshot.name_snapshot().sources();
    let Ok(source_text) = sources.source_text(source_id) else {
        return Ok(());
    };
    let Some(parsed) = snapshot
        .name_snapshot()
        .parsed_files()
        .iter()
        .find(|p| p.source_id() == source_id)
    else {
        return Ok(());
    };

    for (_, node) in parsed.ast().expressions().iter() {
        let Expression::Call {
            callee,
            type_arguments_span,
            arguments,
            ..
        } = node.payload()
        else {
            continue;
        };
        if arguments.len() < 2 {
            continue;
        }
        let call_span = node.span();
        if call_span.source_id() != source_id || call_span.end() > source_text.len() {
            continue;
        }
        let call_range = span_range(sources, call_span)?;
        if !ranges_overlap(call_range, range) {
            continue;
        }

        let search_from = match type_arguments_span {
            Some(ts) => ts.end(),
            None => match parsed.ast().expressions().get(*callee) {
                Ok(c) => c.span().end(),
                Err(_) => continue,
            },
        };
        if search_from >= call_span.end() {
            continue;
        }
        let Some(rel_lparen) = source_text[search_from..call_span.end()].find('(') else {
            continue;
        };
        let query_offset = search_from + rel_lparen + 1;

        let Some(help) = crate::signature_help::signature_help_at(
            snapshot,
            source_unit,
            source_id,
            query_offset,
        ) else {
            continue;
        };
        let active_idx = help.active_signature.unwrap_or(0) as usize;
        let Some(sig) = help
            .signatures
            .get(active_idx)
            .or_else(|| help.signatures.first())
        else {
            continue;
        };
        let Some(params) = &sig.parameters else {
            continue;
        };
        let param_names: Vec<Option<String>> = params
            .iter()
            .map(|p| match &p.label {
                ParameterLabel::Simple(label) => {
                    extract_param_name_from_label(label).map(str::to_owned)
                }
                ParameterLabel::LabelOffsets(_) => None,
            })
            .collect();

        for (idx, arg) in arguments.iter().enumerate() {
            if arg.named_prefix.is_some() {
                break;
            }
            let Some(Some(param_name)) = param_names.get(idx) else {
                continue;
            };
            if param_name.is_empty() || param_name == "_" {
                continue;
            }
            if is_lambda_or_matching_name(parsed, sources, arg.value, param_name) {
                continue;
            }
            if arg.span.source_id() != source_id || arg.span.is_empty() {
                continue;
            }
            let arg_pos = span_range(sources, arg.span)?.start;
            if !super::position_in_range(arg_pos, range) {
                continue;
            }
            hints.push(InlayHint {
                position: arg_pos,
                label: InlayHintLabel::String(format!("{param_name}:")),
                kind: Some(InlayHintKind::PARAMETER),
                text_edits: None,
                tooltip: None,
                padding_left: Some(false),
                padding_right: Some(true),
                data: None,
            });
        }
    }
    Ok(())
}

fn is_lambda_or_matching_name(
    parsed: &ParsedFile,
    sources: &SourceMap,
    mut expr_id: ExpressionId,
    param_name: &str,
) -> bool {
    for _ in 0..8 {
        let Ok(node) = parsed.ast().expressions().get(expr_id) else {
            return false;
        };
        match node.payload() {
            Expression::Group { expression } => expr_id = *expression,
            Expression::Lambda { .. } => return true,
            Expression::Name => return sources.slice(node.span()).ok() == Some(param_name),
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

fn ranges_overlap(a: Range, b: Range) -> bool {
    crate::code_actions_kernel::ranges_overlap_coords(
        (a.start.line, a.start.character),
        (a.end.line, a.end.character),
        (b.start.line, b.start.character),
        (b.end.line, b.end.character),
    )
}
