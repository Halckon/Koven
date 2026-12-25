//! 二元表达式重构：字符串拼接转插值（SPEC-0392 §857）。

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::SourceUnitId,
    parser::{BinaryOperator, Expression, ParsedFile, StringPart},
    source::{SourceId, SourceMap},
    type_checking::{BuiltinType, CompilationUnitTypes, UnitExpressionId, UnitTypeKind},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{build_single_file_edits, ranges_overlap};
use crate::{
    position_adapter::{PositionMappingError, span_range},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

/// 当光标位于 `String` 类型的 `+` 拼接链上时，将其转换为字符串插值字面量（SPEC-0392 §857）。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_string_concat_to_interpolation_actions(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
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
    let Some(typed) = snapshot.typed() else {
        return Ok(());
    };
    let exprs = parsed.ast().expressions();

    let mut seed: Option<(usize, ExpressionId)> = None;
    for (expr_id, node) in exprs.iter() {
        let Expression::Binary {
            operator: BinaryOperator::Add,
            operator_span,
            ..
        } = *node.payload()
        else {
            continue;
        };
        let expr_span = node.span();
        if expr_span.source_id() != source_id
            || operator_span.source_id() != source_id
            || expr_span.end() > text.len()
        {
            continue;
        }
        if !is_string_typed(typed, source_unit, expr_id) {
            continue;
        }
        let expr_range = span_range(sources, expr_span)?;
        if !ranges_overlap(expr_range, requested_range) {
            continue;
        }
        let len = expr_span.len();
        if seed.is_none_or(|(best_len, _)| len < best_len) {
            seed = Some((len, expr_id));
        }
    }

    let Some((_, mut root_id)) = seed else {
        return Ok(());
    };

    // Ascend to the maximal enclosing `String`-typed `+` chain.
    loop {
        let parent = exprs.iter().find_map(|(parent_id, node)| {
            let Expression::Binary {
                left,
                operator: BinaryOperator::Add,
                right,
                ..
            } = *node.payload()
            else {
                return None;
            };
            if node.span().source_id() != source_id || node.span().end() > text.len() {
                return None;
            }
            if !is_string_typed(typed, source_unit, parent_id) {
                return None;
            }
            (unwrap_group_id(parsed, left) == root_id || unwrap_group_id(parsed, right) == root_id)
                .then_some(parent_id)
        });
        match parent {
            Some(next) => root_id = next,
            None => break,
        }
    }

    let Ok(root_node) = exprs.get(root_id) else {
        return Ok(());
    };
    let root_span = root_node.span();

    let mut operands = Vec::new();
    flatten_string_add_chain(parsed, typed, source_unit, root_id, &mut operands);
    if operands.len() < 2 {
        return Ok(());
    }

    let mut has_string_literal = false;
    let mut has_interpolated_expr = false;
    let mut body = String::new();

    for op_id in operands {
        let unwrapped = unwrap_group_id(parsed, op_id);
        let Ok(node) = exprs.get(unwrapped) else {
            return Ok(());
        };
        let span = node.span();
        if span.source_id() != source_id || span.end() > text.len() {
            return Ok(());
        }
        match node.payload() {
            Expression::Error => return Ok(()),
            Expression::String { parts } => {
                if parts.iter().any(|p| matches!(p, StringPart::Error(_))) {
                    return Ok(());
                }
                let raw = &text[span.start()..span.end()];
                if raw.len() < 2
                    || !raw.starts_with('"')
                    || !raw.ends_with('"')
                    || raw.starts_with("\"\"\"")
                    || raw.contains(['\n', '\r'])
                {
                    return Ok(());
                }
                let segment = &raw[1..raw.len() - 1];
                // 前段末尾的字面 `$` 与本段开头的 `{` 相邻会变成插值起点，改写成 `\$`。
                if segment.starts_with('{') && ends_with_literal_dollar(&body) {
                    body.insert(body.len() - 1, '\\');
                }
                body.push_str(segment);
                has_string_literal = true;
            }
            _ => {
                let expr_text = text[span.start()..span.end()].trim();
                if expr_text.is_empty()
                    || expr_text.contains(['\n', '\r', '"'])
                    || expr_text.contains("//")
                    || expr_text.contains("/*")
                {
                    return Ok(());
                }
                body.push_str("${");
                body.push_str(expr_text);
                body.push('}');
                has_interpolated_expr = true;
            }
        }
    }

    if !has_string_literal || !has_interpolated_expr {
        return Ok(());
    }

    let edit = TextEdit {
        range: span_range(sources, root_span)?,
        new_text: format!("\"{body}\""),
    };
    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
        title: "Convert string concatenation to interpolation".to_owned(),
        kind: Some(CodeActionKind::REFACTOR_REWRITE),
        edit: Some(build_single_file_edits(
            uri,
            doc_version,
            vec![edit],
            supports_document_changes,
        )),
        ..CodeAction::default()
    }));
    Ok(())
}

/// `body` 是否以未转义的 `$` 结尾。
fn ends_with_literal_dollar(body: &str) -> bool {
    body.strip_suffix('$').is_some_and(|prefix| {
        let backslashes = prefix.bytes().rev().take_while(|&b| b == b'\\').count();
        backslashes % 2 == 0
    })
}

fn is_string_typed(
    typed: &CompilationUnitTypes,
    source_unit: SourceUnitId,
    expr_id: ExpressionId,
) -> bool {
    typed
        .expression_type(UnitExpressionId::new(source_unit, expr_id))
        .and_then(|ty| typed.types().get(ty))
        .is_some_and(|k| matches!(k, UnitTypeKind::Builtin(BuiltinType::String)))
}

fn unwrap_group_id(parsed: &ParsedFile, mut expr_id: ExpressionId) -> ExpressionId {
    while let Ok(node) = parsed.ast().expressions().get(expr_id) {
        if let Expression::Group { expression } = *node.payload() {
            expr_id = expression;
        } else {
            break;
        }
    }
    expr_id
}

fn flatten_string_add_chain(
    parsed: &ParsedFile,
    typed: &CompilationUnitTypes,
    source_unit: SourceUnitId,
    expr_id: ExpressionId,
    out: &mut Vec<ExpressionId>,
) {
    let unwrapped = unwrap_group_id(parsed, expr_id);
    if let Ok(node) = parsed.ast().expressions().get(unwrapped)
        && let Expression::Binary {
            left,
            operator: BinaryOperator::Add,
            right,
            ..
        } = *node.payload()
        && is_string_typed(typed, source_unit, unwrapped)
    {
        flatten_string_add_chain(parsed, typed, source_unit, left, out);
        flatten_string_add_chain(parsed, typed, source_unit, right, out);
        return;
    }
    out.push(expr_id);
}
