//! SPEC-0392 §879 函数体风格互转重构（`Convert to expression body` / `Convert to block body`）
//! 与冗余非空断言消除重构（`Remove redundant '!!'`）。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::SourceUnitId,
    parser::{Expression, FunctionBody, FunctionForm, Item, ParsedFile, Statement},
    source::{SourceId, Span},
    type_checking::{
        BuiltinType, CompilationUnitTypes, UnitExpressionId, UnitTypeKind, UnitTypeRefId,
    },
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{build_single_file_edit, ranges_overlap};
use crate::position_adapter::{PositionMappingError, span_range, utf16_position};

#[allow(clippy::too_many_arguments)]
pub(super) fn add_body_and_nonnull_refactors(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    sources: &lang_frontend::source::SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    add_function_body_toggle_refactors(
        typed,
        parsed,
        sources,
        source_unit,
        source_id,
        text,
        uri,
        doc_version,
        requested_range,
        supports_document_changes,
        actions,
    )?;
    add_redundant_nonnull_assert_refactors(
        typed,
        parsed,
        sources,
        source_unit,
        source_id,
        uri,
        doc_version,
        requested_range,
        supports_document_changes,
        actions,
    )?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn add_function_body_toggle_refactors(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    sources: &lang_frontend::source::SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let mut seen_blocks: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut seen_exprs: BTreeSet<(usize, usize)> = BTreeSet::new();

    for (_, node) in parsed.ast().items().iter() {
        let Item::Function {
            form: FunctionForm::Explicit { type_ref, body, .. },
            ..
        } = node.payload()
        else {
            continue;
        };
        let ret_key = UnitTypeRefId::new(source_unit, *type_ref);
        let is_unit_ret = typed
            .type_ref_type(ret_key)
            .or_else(|| typed.signatures().type_ref_type(ret_key))
            .is_some_and(|ty| {
                matches!(
                    typed.types().get(ty),
                    Some(UnitTypeKind::Builtin(BuiltinType::Unit))
                )
            });

        match body {
            FunctionBody::Block(block_id) => {
                let Ok(block_node) = parsed.ast().statements().get(*block_id) else {
                    continue;
                };
                let block_span = block_node.span();
                if block_span.source_id() != source_id
                    || !seen_blocks.insert((block_span.start(), block_span.end()))
                {
                    continue;
                }
                let block_range = span_range(sources, block_span)?;
                if !ranges_overlap(block_range, requested_range) {
                    continue;
                }
                let Statement::Block { elements } = block_node.payload() else {
                    continue;
                };
                if elements.len() != 1 {
                    continue;
                }
                let Ok(single_stmt) = parsed.ast().statements().get(elements[0]) else {
                    continue;
                };
                let Statement::Expression { expression } = single_stmt.payload() else {
                    continue;
                };
                let Ok(expr_node) = parsed.ast().expressions().get(*expression) else {
                    continue;
                };
                let target_span = match expr_node.payload() {
                    Expression::Return {
                        value: Some(val_id),
                        ..
                    } => {
                        let Ok(val_node) = parsed.ast().expressions().get(*val_id) else {
                            continue;
                        };
                        val_node.span()
                    }
                    Expression::Return { value: None, .. }
                    | Expression::Assignment { .. }
                    | Expression::Error => {
                        continue;
                    }
                    _ if is_unit_ret
                        && is_safe_unit_expression_body(
                            typed,
                            parsed,
                            source_unit,
                            *expression,
                        ) =>
                    {
                        expr_node.span()
                    }
                    _ => continue,
                };
                let Some(expr_text) = slice_span(text, target_span) else {
                    continue;
                };
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(block_range, format!("= {expr_text}")),
                    supports_document_changes,
                );
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: "Convert to expression body".to_owned(),
                    kind: Some(CodeActionKind::REFACTOR_REWRITE),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
            }
            FunctionBody::Expression {
                equals_span,
                expression,
            } => {
                let Ok(expr_node) = parsed.ast().expressions().get(*expression) else {
                    continue;
                };
                let expr_span = expr_node.span();
                if equals_span.source_id() != source_id
                    || expr_span.source_id() != source_id
                    || equals_span.start() > expr_span.end()
                    || !seen_exprs.insert((equals_span.start(), expr_span.end()))
                {
                    continue;
                }
                let body_range = Range::new(
                    utf16_position(sources, source_id, equals_span.start())?,
                    utf16_position(sources, source_id, expr_span.end())?,
                );
                if !ranges_overlap(body_range, requested_range) {
                    continue;
                }
                let Some(expr_text) = slice_span(text, expr_span) else {
                    continue;
                };
                let replacement =
                    if is_unit_ret || matches!(expr_node.payload(), Expression::Return { .. }) {
                        format!("{{ {expr_text} }}")
                    } else {
                        format!("{{ return {expr_text} }}")
                    };
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(body_range, replacement),
                    supports_document_changes,
                );
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: "Convert to block body".to_owned(),
                    kind: Some(CodeActionKind::REFACTOR_REWRITE),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
            }
            FunctionBody::Absent => {}
        }
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn add_redundant_nonnull_assert_refactors(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    sources: &lang_frontend::source::SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let mut seen: BTreeSet<(usize, usize)> = BTreeSet::new();
    for (_, node) in parsed.ast().expressions().iter() {
        let Expression::NonNullAssert {
            operand,
            operator_span,
        } = node.payload()
        else {
            continue;
        };
        if node.span().source_id() != source_id
            || operator_span.source_id() != source_id
            || !seen.insert((operator_span.start(), operator_span.end()))
        {
            continue;
        }
        let expr_range = span_range(sources, node.span())?;
        if !ranges_overlap(expr_range, requested_range) {
            continue;
        }
        let Some(op_ty) = typed.expression_type(UnitExpressionId::new(source_unit, *operand))
        else {
            continue;
        };
        if matches!(
            typed.types().get(op_ty),
            None | Some(
                UnitTypeKind::Nullable(_) | UnitTypeKind::Error | UnitTypeKind::Deferred(_)
            )
        ) {
            continue;
        }
        let op_range = span_range(sources, *operator_span)?;
        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(op_range, String::new()),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: "Remove redundant '!!'".to_owned(),
            kind: Some(CodeActionKind::REFACTOR_REWRITE),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }

    Ok(())
}

/// 将 `Unit` 函数的单表达式块体转为表达式体前，校验表达式类型本身为 `Unit` 且不依赖语句上下文
/// （如无 `else` 的 `if` / 无 `else` 的 `when` 移入值位置会触发 `L0057` / `L0111`）。
fn is_safe_unit_expression_body(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    mut expr_id: ExpressionId,
) -> bool {
    let Some(ty_id) = typed.expression_type(UnitExpressionId::new(source_unit, expr_id)) else {
        return false;
    };
    if !matches!(
        typed.types().get(ty_id),
        Some(UnitTypeKind::Builtin(BuiltinType::Unit))
    ) {
        return false;
    }
    for _ in 0..32 {
        let Ok(node) = parsed.ast().expressions().get(expr_id) else {
            return false;
        };
        match node.payload() {
            Expression::Group { expression } => expr_id = *expression,
            Expression::If {
                else_branch: None, ..
            } => return false,
            Expression::If {
                else_branch: Some(else_stmt),
                ..
            } => {
                let Ok(stmt_node) = parsed.ast().statements().get(*else_stmt) else {
                    return false;
                };
                match stmt_node.payload() {
                    Statement::Expression { expression } => expr_id = *expression,
                    Statement::ControlBody { elements } if elements.len() == 1 => {
                        let Ok(inner) = parsed.ast().statements().get(elements[0]) else {
                            return false;
                        };
                        if let Statement::Expression { expression } = inner.payload() {
                            expr_id = *expression;
                        } else {
                            return true;
                        }
                    }
                    _ => return true,
                }
            }
            Expression::When { entries, .. } => {
                return entries.iter().any(|e| e.else_span.is_some());
            }
            _ => return true,
        }
    }
    false
}

fn slice_span(text: &str, span: Span) -> Option<&str> {
    (span.start() <= span.end() && span.end() <= text.len())
        .then_some(&text[span.start()..span.end()])
}
