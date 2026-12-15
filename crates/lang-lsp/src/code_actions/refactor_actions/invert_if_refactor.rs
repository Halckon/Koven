//! SPEC-0392 §893 `Invert 'if' condition` 重构：
//! - 仅对拥有直接 `else` 分支且不属于 `else if` 链的 `if` 表达式提供条件取反与分支互换。
//! - 通过三处独立 `TextEdit` 精准替换条件与两分支，完整保留外围缩进与注释。

use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::SourceUnitId,
    parser::{BinaryOperator, Expression, LiteralKind, ParsedFile, PrefixOperator, Statement},
    source::{SourceId, SourceMap},
    type_checking::{BuiltinType, CompilationUnitTypes, UnitExpressionId, UnitTypeKind},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    code_actions::{build_single_file_edits, ranges_overlap},
    position_adapter::{PositionMappingError, span_range, utf16_position},
};

/// 为与 `requested_range` 重叠的最内层可反转 `if` 生成 `Invert 'if' condition` 重构。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_invert_if_refactors(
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
    let stmts = parsed.ast().statements();

    let mut best: Option<(usize, ExpressionId, ExpressionId, StatementId, StatementId)> = None;
    for (expr_id, node) in exprs.iter() {
        let Expression::If {
            keyword_span,
            condition,
            then_branch,
            else_span: Some(_),
            else_branch: Some(else_branch),
        } = *node.payload()
        else {
            continue;
        };
        if keyword_span.source_id() != source_id {
            continue;
        }
        let Ok(then_node) = stmts.get(then_branch) else {
            continue;
        };
        // Header range spans from `if` keyword through the closing `)` before `then_branch`.
        let header_range = Range::new(
            utf16_position(sources, source_id, keyword_span.start())?,
            utf16_position(sources, source_id, then_node.span().start())?,
        );
        if !ranges_overlap(header_range, requested_range) {
            continue;
        }
        // Guard 1: skip `if ... else if ...` chains.
        if unwrap_unbraced_else_if(parsed, else_branch, text).is_some() {
            continue;
        }
        // Guard 2: skip if this `if` is itself the `else if` branch of an outer `if`.
        if is_else_if_child_of_outer_if(parsed, expr_id, text) {
            continue;
        }
        let span_len = node.span().len();
        if best.is_none_or(|(best_len, ..)| span_len < best_len) {
            best = Some((span_len, expr_id, condition, then_branch, else_branch));
        }
    }

    let Some((_, _, condition, then_branch, else_branch)) = best else {
        return Ok(());
    };
    let Ok(cond_node) = exprs.get(condition) else {
        return Ok(());
    };
    let Ok(then_node) = stmts.get(then_branch) else {
        return Ok(());
    };
    let Ok(else_node) = stmts.get(else_branch) else {
        return Ok(());
    };
    let cond_span = cond_node.span();
    let then_span = then_node.span();
    let else_span = else_node.span();
    if cond_span.end() > then_span.start() || then_span.end() > else_span.start() {
        return Ok(());
    }
    let Some(negated_cond) = negate_condition_text(typed, parsed, source_unit, condition, text)
    else {
        return Ok(());
    };
    let Some(then_text) = text.get(then_span.start()..then_span.end()) else {
        return Ok(());
    };
    let Some(else_text) = text.get(else_span.start()..else_span.end()) else {
        return Ok(());
    };

    let edits = vec![
        TextEdit::new(span_range(sources, cond_span)?, negated_cond),
        TextEdit::new(span_range(sources, then_span)?, else_text.to_owned()),
        TextEdit::new(span_range(sources, else_span)?, then_text.to_owned()),
    ];
    let edit = build_single_file_edits(uri, doc_version, edits, supports_document_changes);
    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
        title: "Invert 'if' condition".to_owned(),
        kind: Some(CodeActionKind::REFACTOR_REWRITE),
        edit: Some(edit),
        ..CodeAction::default()
    }));
    Ok(())
}

pub(super) fn unwrap_unbraced_else_if(
    parsed: &ParsedFile,
    else_branch: StatementId,
    text: &str,
) -> Option<ExpressionId> {
    let stmts = parsed.ast().statements();
    let stmt_node = stmts.get(else_branch).ok()?;
    if text.as_bytes().get(stmt_node.span().start()) == Some(&b'{') {
        return None;
    }
    let inner_expr = match stmt_node.payload() {
        Statement::Expression { expression } => *expression,
        Statement::ControlBody { elements } => {
            let [single] = elements.as_slice() else {
                return None;
            };
            let inner_stmt = stmts.get(*single).ok()?;
            let Statement::Expression { expression } = inner_stmt.payload() else {
                return None;
            };
            *expression
        }
        _ => return None,
    };
    let expr_node = parsed.ast().expressions().get(inner_expr).ok()?;
    matches!(expr_node.payload(), Expression::If { .. }).then_some(inner_expr)
}

pub(super) fn is_else_if_child_of_outer_if(
    parsed: &ParsedFile,
    target_if: ExpressionId,
    text: &str,
) -> bool {
    parsed.ast().expressions().iter().any(|(_, node)| {
        let Expression::If {
            else_branch: Some(else_branch),
            ..
        } = *node.payload()
        else {
            return false;
        };
        unwrap_unbraced_else_if(parsed, else_branch, text) == Some(target_if)
    })
}

pub(super) fn negate_condition_text(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    mut expr_id: ExpressionId,
    text: &str,
) -> Option<String> {
    let exprs = parsed.ast().expressions();
    loop {
        let node = exprs.get(expr_id).ok()?;
        match *node.payload() {
            Expression::Group { expression } => expr_id = expression,
            Expression::Error => return None,
            Expression::Prefix {
                operator: PrefixOperator::Not,
                operand,
                ..
            } => {
                let mut inner = operand;
                while let Ok(inner_node) = exprs.get(inner) {
                    if let Expression::Group { expression } = *inner_node.payload() {
                        inner = expression;
                    } else {
                        break;
                    }
                }
                let inner_span = exprs.get(inner).ok()?.span();
                return text
                    .get(inner_span.start()..inner_span.end())
                    .map(str::to_owned);
            }
            Expression::Literal(LiteralKind::Boolean(b)) => {
                return Some(if b { "false" } else { "true" }.to_owned());
            }
            Expression::Binary {
                left,
                operator,
                right,
                ..
            } => {
                let is_float_cmp = matches!(
                    operator,
                    BinaryOperator::Less
                        | BinaryOperator::GreaterEqual
                        | BinaryOperator::LessEqual
                        | BinaryOperator::Greater
                ) && (is_float_or_unknown_type(typed, source_unit, left)
                    || is_float_or_unknown_type(typed, source_unit, right));
                let inverted_op = if is_float_cmp {
                    None
                } else {
                    match operator {
                        BinaryOperator::Equal => Some("!="),
                        BinaryOperator::NotEqual => Some("=="),
                        BinaryOperator::Less => Some(">="),
                        BinaryOperator::GreaterEqual => Some("<"),
                        BinaryOperator::LessEqual => Some(">"),
                        BinaryOperator::Greater => Some("<="),
                        BinaryOperator::In => Some("!in"),
                        BinaryOperator::NotIn => Some("in"),
                        _ => None,
                    }
                };
                if let Some(op_str) = inverted_op {
                    let left_span = exprs.get(left).ok()?.span();
                    let right_span = exprs.get(right).ok()?.span();
                    let left_txt = text.get(left_span.start()..left_span.end())?;
                    let right_txt = text.get(right_span.start()..right_span.end())?;
                    return Some(format!("{left_txt} {op_str} {right_txt}"));
                }
                let raw = text.get(node.span().start()..node.span().end())?;
                return Some(format!("!({raw})"));
            }
            Expression::TypeTest {
                expression,
                negated,
                type_ref,
                ..
            } => {
                let lhs_span = exprs.get(expression).ok()?.span();
                let ty_span = parsed.ast().type_refs().get(type_ref).ok()?.span();
                let lhs_txt = text.get(lhs_span.start()..lhs_span.end())?;
                let ty_txt = text.get(ty_span.start()..ty_span.end())?;
                let op_str = if negated { "is" } else { "!is" };
                return Some(format!("{lhs_txt} {op_str} {ty_txt}"));
            }
            Expression::Name
            | Expression::This
            | Expression::Member { .. }
            | Expression::Call { .. }
            | Expression::Index { .. }
            | Expression::NonNullAssert { .. }
            | Expression::Propagate { .. } => {
                let raw = text.get(node.span().start()..node.span().end())?;
                return Some(format!("!{raw}"));
            }
            _ => {
                let raw = text.get(node.span().start()..node.span().end())?;
                return Some(format!("!({raw})"));
            }
        }
    }
}

/// 浮点类型（`Float` / `Double`）存在 `NaN`，`!(x < y)` 与 `x >= y` 不等价，禁止直接反转有序比较符。
fn is_float_or_unknown_type(
    typed: &CompilationUnitTypes,
    source_unit: SourceUnitId,
    expr_id: ExpressionId,
) -> bool {
    let Some(ty_id) = typed.expression_type(UnitExpressionId::new(source_unit, expr_id)) else {
        return true;
    };
    matches!(
        typed.types().get(ty_id),
        None | Some(
            UnitTypeKind::Builtin(BuiltinType::Float | BuiltinType::Double)
                | UnitTypeKind::Error
                | UnitTypeKind::Deferred(_)
        )
    )
}
