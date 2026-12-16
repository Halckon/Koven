//! SPEC-0931 安全调用 `?.` 相关 CodeAction：
//! - `L0175`（非空接收者 MoveOnly 字段安全访问）QuickFix：`Replace '?.' with '.'`
//! - 非空接收者多余 `?.` 重构（`refactor.rewrite`）：`Replace unnecessary '?.' with '.'`

use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::SourceUnitId,
    parser::{BinaryOperator, Expression, Item, LiteralKind, ParsedFile},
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
            || safe_member_has_nullable_dependent_context(parsed, safe.expression().expression())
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

/// 即使接收者非空，`r?.field` 的结果类型仍是 `T?`；改写为 `r.field`（`T`）会破坏依赖可空类型的上游上下文
/// （如 `?:` 左操作数、`!!`、与 `null` 比较、或无显式类型标注的 `val`/`var` 初始化表达式）。
fn safe_member_has_nullable_dependent_context(
    parsed: &ParsedFile,
    mut expr_id: ExpressionId,
) -> bool {
    let exprs = parsed.ast().expressions();
    for _ in 0..32 {
        let parent_group = exprs.iter().find_map(|(id, node)| match *node.payload() {
            Expression::Group { expression } if expression == expr_id => Some(id),
            _ => None,
        });
        if let Some(group_id) = parent_group {
            expr_id = group_id;
        } else {
            break;
        }
    }

    let has_nullable_expr_parent = exprs.iter().any(|(_, node)| match *node.payload() {
        Expression::Binary {
            left,
            operator: BinaryOperator::Elvis,
            ..
        } if left == expr_id => true,
        Expression::Binary {
            left,
            operator: BinaryOperator::Equal | BinaryOperator::NotEqual,
            right,
            ..
        } if (left == expr_id && is_null_literal(parsed, right))
            || (right == expr_id && is_null_literal(parsed, left)) =>
        {
            true
        }
        Expression::NonNullAssert { operand, .. } if operand == expr_id => true,
        _ => false,
    });
    if has_nullable_expr_parent {
        return true;
    }

    parsed.ast().items().iter().any(|(_, item)| {
        matches!(
            item.payload(),
            Item::Variable {
                type_ref: None,
                initializer,
                ..
            } if *initializer == expr_id
        )
    })
}

fn is_null_literal(parsed: &ParsedFile, mut expr_id: ExpressionId) -> bool {
    for _ in 0..32 {
        let Ok(node) = parsed.ast().expressions().get(expr_id) else {
            return false;
        };
        match *node.payload() {
            Expression::Group { expression } => expr_id = expression,
            Expression::Literal(LiteralKind::Null) => return true,
            _ => return false,
        }
    }
    false
}
