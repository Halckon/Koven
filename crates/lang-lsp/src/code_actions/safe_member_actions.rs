//! SPEC-0931 安全调用 `?.` 相关 CodeAction：
//! - `L0175`（非空接收者 MoveOnly 字段安全访问）QuickFix：`Replace '?.' with '.'`
//! - 非空接收者多余 `?.` 重构（`refactor.rewrite`）：`Replace unnecessary '?.' with '.'`

use std::collections::BTreeSet;

use lang_frontend::{
    name_resolution::SourceUnitId,
    parser::{Expression, ParsedFile},
    source::{SourceId, SourceMap},
    type_checking::{CompilationUnitTypes, UnitExpressionId, UnitTypeKind},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{build_single_file_edit, ranges_overlap};
use crate::{
    position_adapter::{PositionMappingError, span_range},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

const SAFE_MEMBER_MOVE_ONLY_FIELD_CODE: &str = "L0175";

/// 为非空接收者触发的 `L0175`（MoveOnly 字段安全调用）提供 `Replace '?.' with '.'` 快速修复。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_safe_member_l0175_quickfixes(
    snapshot: &UnitAnalysisSnapshot,
    typed: &CompilationUnitTypes,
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
    let mut seen_ops: BTreeSet<usize> = BTreeSet::new();
    for diag in snapshot.diagnostics() {
        if diag.primary_span().source_id() != source_id
            || diag.code().to_string() != SAFE_MEMBER_MOVE_ONLY_FIELD_CODE
        {
            continue;
        }
        let diag_range = span_range(sources, diag.primary_span())?;
        if !ranges_overlap(diag_range, requested_range) {
            continue;
        }
        let Some((receiver, operator_span)) =
            parsed
                .ast()
                .expressions()
                .iter()
                .find_map(|(_, node)| match *node.payload() {
                    Expression::Member {
                        receiver,
                        operator_span,
                        safe: true,
                        ..
                    } if node.span() == diag.primary_span() => Some((receiver, operator_span)),
                    _ => None,
                })
        else {
            continue;
        };
        let Some(recv_ty) = typed.expression_type(UnitExpressionId::new(source_unit, receiver))
        else {
            continue;
        };
        if matches!(
            typed.types().get(recv_ty),
            None | Some(
                UnitTypeKind::Nullable(_) | UnitTypeKind::Error | UnitTypeKind::Deferred(_)
            )
        ) {
            continue;
        }
        if text.get(operator_span.start()..operator_span.end()) != Some("?.")
            || !seen_ops.insert(operator_span.start())
        {
            continue;
        }
        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(span_range(sources, operator_span)?, ".".to_owned()),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: "Replace '?.' with '.'".to_owned(),
            kind: Some(CodeActionKind::QUICKFIX),
            is_preferred: Some(true),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }
    Ok(())
}

/// 为非空接收者上的有效 `r?.field` 提供 `Replace unnecessary '?.' with '.'` 重构动作。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_unnecessary_safe_call_refactors(
    typed: &CompilationUnitTypes,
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
    let mut seen_ops: BTreeSet<usize> = BTreeSet::new();
    for safe in typed.safe_members() {
        if safe.expression().source_unit() != source_unit
            || safe.receiver_type() != safe.inner_type()
            || matches!(
                typed.types().get(safe.receiver_type()),
                None | Some(UnitTypeKind::Nullable(_))
            )
        {
            continue;
        }
        let Ok(node) = parsed
            .ast()
            .expressions()
            .get(safe.expression().expression())
        else {
            continue;
        };
        let Expression::Member {
            operator_span,
            safe: true,
            ..
        } = *node.payload()
        else {
            continue;
        };
        if node.span().source_id() != source_id
            || !ranges_overlap(span_range(sources, node.span())?, requested_range)
            || text.get(operator_span.start()..operator_span.end()) != Some("?.")
            || !seen_ops.insert(operator_span.start())
        {
            continue;
        }
        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(span_range(sources, operator_span)?, ".".to_owned()),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: "Replace unnecessary '?.' with '.'".to_owned(),
            kind: Some(CodeActionKind::REFACTOR_REWRITE),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }
    Ok(())
}
