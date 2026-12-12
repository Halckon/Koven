//! `Invert 'if' condition` 重构动作（SPEC-0392 §846）。

use lang_frontend::{
    ast::ExpressionId,
    parser::{BinaryOperator, Expression, LiteralKind, ParsedFile, PrefixOperator, Statement},
    source::{SourceId, SourceMap},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{build_single_file_edits, ranges_overlap};
use crate::position_adapter::{PositionMappingError, span_range, utf16_position};

/// 当光标位于 `if (cond) <then> else <else>` 头部（非 `else if` 链）时提供条件取反并互换分支的重构。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_invert_if_refactor_actions(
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
    let mut best: Option<(
        usize,
        lang_frontend::source::Span,
        ExpressionId,
        lang_frontend::source::Span,
        lang_frontend::source::Span,
    )> = None;

    for (_, node) in parsed.ast().expressions().iter() {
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
        let if_span = node.span();
        if if_span.source_id() != source_id || if_span.end() > text.len() {
            continue;
        }
        let Ok(cond_node) = parsed.ast().expressions().get(condition) else {
            continue;
        };
        if matches!(cond_node.payload(), Expression::Error) {
            continue;
        }
        let Ok(then_node) = parsed.ast().statements().get(then_branch) else {
            continue;
        };
        let Ok(else_node) = parsed.ast().statements().get(else_branch) else {
            continue;
        };
        if matches!(then_node.payload(), Statement::Error)
            || matches!(else_node.payload(), Statement::Error)
        {
            continue;
        }
        // Skip `else if` chains so we never corrupt multi-way ladders.
        if let Statement::Expression { expression } = *else_node.payload()
            && parsed
                .ast()
                .expressions()
                .get(expression)
                .is_ok_and(|n| matches!(n.payload(), Expression::If { .. }))
        {
            continue;
        }

        let then_span = then_node.span();
        let else_span = else_node.span();
        let header_range = Range::new(
            utf16_position(sources, source_id, keyword_span.start())?,
            utf16_position(sources, source_id, then_span.start())?,
        );
        if !ranges_overlap(header_range, requested_range) {
            continue;
        }
        let len = if_span.len();
        if best.is_none_or(|(best_len, ..)| len < best_len) {
            best = Some((len, if_span, condition, then_span, else_span));
        }
    }

    let Some((_, if_span, condition, then_span, else_span)) = best else {
        return Ok(());
    };
    let Ok(cond_node) = parsed.ast().expressions().get(condition) else {
        return Ok(());
    };
    let cond_span = cond_node.span();
    if !(if_span.start() <= cond_span.start()
        && cond_span.end() <= then_span.start()
        && then_span.end() <= else_span.start()
        && else_span.end() <= if_span.end())
    {
        return Ok(());
    }

    let inverted = invert_condition(parsed, text, condition);
    let prefix_before_cond = &text[if_span.start()..cond_span.start()];
    let between_cond_and_then = &text[cond_span.end()..then_span.start()];
    let between_then_and_else = &text[then_span.end()..else_span.start()];
    let then_text = &text[then_span.start()..then_span.end()];
    let else_text = &text[else_span.start()..else_span.end()];
    let new_text = format!(
        "{prefix_before_cond}{inverted}{between_cond_and_then}{else_text}{between_then_and_else}{then_text}"
    );

    let edit = TextEdit {
        range: span_range(sources, if_span)?,
        new_text,
    };
    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
        title: "Invert 'if' condition".to_owned(),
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

fn invert_condition(parsed: &ParsedFile, text: &str, expr_id: ExpressionId) -> String {
    let Ok(node) = parsed.ast().expressions().get(expr_id) else {
        return String::new();
    };
    let span = node.span();
    let raw = text.get(span.start()..span.end()).unwrap_or("");
    match node.payload() {
        Expression::Group { expression } => invert_condition(parsed, text, *expression),
        Expression::Literal(LiteralKind::Boolean(true)) => "false".to_owned(),
        Expression::Literal(LiteralKind::Boolean(false)) => "true".to_owned(),
        Expression::Prefix {
            operator: PrefixOperator::Not,
            operand,
            ..
        } => {
            let mut inner = *operand;
            while let Ok(inner_node) = parsed.ast().expressions().get(inner) {
                if let Expression::Group { expression } = inner_node.payload() {
                    inner = *expression;
                } else {
                    break;
                }
            }
            parsed
                .ast()
                .expressions()
                .get(inner)
                .ok()
                .and_then(|n| text.get(n.span().start()..n.span().end()))
                .unwrap_or(raw)
                .to_owned()
        }
        Expression::TypeTest {
            expression,
            negated,
            type_ref,
            ..
        } => {
            let lhs = parsed
                .ast()
                .expressions()
                .get(*expression)
                .ok()
                .and_then(|n| text.get(n.span().start()..n.span().end()));
            let rhs = parsed
                .ast()
                .type_refs()
                .get(*type_ref)
                .ok()
                .and_then(|n| text.get(n.span().start()..n.span().end()));
            if let (Some(lhs), Some(rhs)) = (lhs, rhs) {
                let op = if *negated { "is" } else { "!is" };
                format!("{lhs} {op} {rhs}")
            } else {
                format!("!({raw})")
            }
        }
        Expression::Binary {
            left,
            operator,
            right,
            ..
        } => {
            let flipped = match operator {
                BinaryOperator::Equal => Some("!="),
                BinaryOperator::NotEqual => Some("=="),
                BinaryOperator::Less => Some(">="),
                BinaryOperator::GreaterEqual => Some("<"),
                BinaryOperator::LessEqual => Some(">"),
                BinaryOperator::Greater => Some("<="),
                BinaryOperator::In => Some("!in"),
                BinaryOperator::NotIn => Some("in"),
                _ => None,
            };
            if let Some(op) = flipped
                && let (Some(lhs), Some(rhs)) = (
                    parsed
                        .ast()
                        .expressions()
                        .get(*left)
                        .ok()
                        .and_then(|n| text.get(n.span().start()..n.span().end())),
                    parsed
                        .ast()
                        .expressions()
                        .get(*right)
                        .ok()
                        .and_then(|n| text.get(n.span().start()..n.span().end())),
                )
            {
                format!("{lhs} {op} {rhs}")
            } else {
                format!("!({raw})")
            }
        }
        Expression::Name
        | Expression::This
        | Expression::Member { .. }
        | Expression::Call { .. }
        | Expression::Index { .. }
        | Expression::NonNullAssert { .. }
        | Expression::Propagate { .. } => format!("!{raw}"),
        _ => format!("!({raw})"),
    }
}
