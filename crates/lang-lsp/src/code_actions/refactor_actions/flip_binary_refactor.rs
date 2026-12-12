//! SPEC-0392 §894 `Flip '<op>'` 二元表达式翻转重构：
//! - 支持 `==`/`!=`/`<`/`<=`/`>`/`>=`/`*`/`&&`/`||` 以及数值类型 `+` 的左右操作数互换与关系符同步反转。
//! - 严格排除 `String` 字符串拼接 `+`、非交换运算符（`-`/`/`/`%`）与左右文本相同的无意义翻转。

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::SourceUnitId,
    parser::{BinaryOperator, Expression, ParsedFile},
    source::{SourceId, SourceMap, Span},
    type_checking::{BuiltinType, CompilationUnitTypes, UnitExpressionId, UnitTypeKind},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    code_actions::{build_single_file_edits, ranges_overlap},
    position_adapter::{PositionMappingError, span_range},
};

struct FlipCandidate {
    op_matches: bool,
    span_len: usize,
    left_span: Span,
    operator_span: Span,
    right_span: Span,
    original_op: &'static str,
    flipped_op: &'static str,
}

/// 为与 `requested_range` 重叠的最内层可翻转二元表达式生成 `Flip '<op>'` 重构。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_flip_binary_refactors(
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
    let exprs = parsed.ast().expressions();
    let mut best: Option<FlipCandidate> = None;

    for (expr_id, node) in exprs.iter() {
        let Expression::Binary {
            left,
            operator,
            operator_span,
            right,
        } = *node.payload()
        else {
            continue;
        };
        if operator_span.source_id() != source_id {
            continue;
        }
        let expr_range = span_range(sources, node.span())?;
        if !ranges_overlap(expr_range, requested_range) {
            continue;
        }
        let Some((original_op, flipped_op)) = flippable_operator(operator) else {
            continue;
        };
        if operator == BinaryOperator::Add && !is_numeric_expression(typed, source_unit, expr_id) {
            continue;
        }
        let Ok(left_node) = exprs.get(left) else {
            continue;
        };
        let Ok(right_node) = exprs.get(right) else {
            continue;
        };
        if matches!(left_node.payload(), Expression::Error)
            || matches!(right_node.payload(), Expression::Error)
        {
            continue;
        }
        let left_span = left_node.span();
        let right_span = right_node.span();
        if left_span.end() > operator_span.start() || operator_span.end() > right_span.start() {
            continue;
        }
        let Some(left_txt) = text.get(left_span.start()..left_span.end()) else {
            continue;
        };
        let Some(right_txt) = text.get(right_span.start()..right_span.end()) else {
            continue;
        };
        if left_txt.trim() == right_txt.trim() {
            continue;
        }

        let op_range = span_range(sources, operator_span)?;
        let op_matches = ranges_overlap(op_range, requested_range);
        let candidate = FlipCandidate {
            op_matches,
            span_len: node.span().len(),
            left_span,
            operator_span,
            right_span,
            original_op,
            flipped_op,
        };
        let is_better = best.as_ref().is_none_or(|cur| {
            (candidate.op_matches, std::cmp::Reverse(candidate.span_len))
                > (cur.op_matches, std::cmp::Reverse(cur.span_len))
        });
        if is_better {
            best = Some(candidate);
        }
    }

    let Some(cand) = best else {
        return Ok(());
    };
    let Some(left_txt) = text.get(cand.left_span.start()..cand.left_span.end()) else {
        return Ok(());
    };
    let Some(right_txt) = text.get(cand.right_span.start()..cand.right_span.end()) else {
        return Ok(());
    };

    let mut edits = vec![
        TextEdit::new(span_range(sources, cand.left_span)?, right_txt.to_owned()),
        TextEdit::new(span_range(sources, cand.right_span)?, left_txt.to_owned()),
    ];
    if cand.flipped_op != cand.original_op {
        edits.push(TextEdit::new(
            span_range(sources, cand.operator_span)?,
            cand.flipped_op.to_owned(),
        ));
    }
    let edit = build_single_file_edits(uri, doc_version, edits, supports_document_changes);
    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
        title: format!("Flip '{}'", cand.original_op),
        kind: Some(CodeActionKind::REFACTOR_REWRITE),
        edit: Some(edit),
        ..CodeAction::default()
    }));
    Ok(())
}

fn flippable_operator(op: BinaryOperator) -> Option<(&'static str, &'static str)> {
    match op {
        BinaryOperator::Equal => Some(("==", "==")),
        BinaryOperator::NotEqual => Some(("!=", "!=")),
        BinaryOperator::Less => Some(("<", ">")),
        BinaryOperator::Greater => Some((">", "<")),
        BinaryOperator::LessEqual => Some(("<=", ">=")),
        BinaryOperator::GreaterEqual => Some((">=", "<=")),
        BinaryOperator::Add => Some(("+", "+")),
        BinaryOperator::Multiply => Some(("*", "*")),
        BinaryOperator::LogicalAnd => Some(("&&", "&&")),
        BinaryOperator::LogicalOr => Some(("||", "||")),
        _ => None,
    }
}

fn is_numeric_expression(
    typed: &CompilationUnitTypes,
    source_unit: SourceUnitId,
    expr_id: ExpressionId,
) -> bool {
    let Some(ty_id) = typed.expression_type(UnitExpressionId::new(source_unit, expr_id)) else {
        return false;
    };
    matches!(
        typed.types().get(ty_id),
        Some(
            UnitTypeKind::IntegerLiteral(_)
                | UnitTypeKind::Builtin(
                    BuiltinType::Int
                        | BuiltinType::Long
                        | BuiltinType::UInt
                        | BuiltinType::ULong
                        | BuiltinType::Float
                        | BuiltinType::Double
                        | BuiltinType::Byte
                        | BuiltinType::Short
                        | BuiltinType::UByte
                        | BuiltinType::UShort
                )
        )
    )
}
