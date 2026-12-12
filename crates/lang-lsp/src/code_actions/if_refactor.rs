//! `if`/`when` 控制流重构：`Invert 'if' condition`（§846）、`Replace 'if' with 'when'`（§850）与 `Replace 'when' with 'if'`（§854）。

use lang_frontend::{
    ast::ExpressionId,
    parser::{
        BinaryOperator, Expression, LiteralKind, ParsedFile, PrefixOperator, Statement,
        WhenCondition, WhenEntry,
    },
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

/// 当光标位于 `if` 头部时提供将其重写为无主体 `when { ... }` 表达式的重构（支持 `if/else` 与 `else if` 阶梯，SPEC-0392 §850）。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_replace_if_with_when_actions(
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
    let mut nested_else_ifs = Vec::new();
    for (_, node) in parsed.ast().expressions().iter() {
        if let Expression::If {
            else_branch: Some(else_stmt_id),
            ..
        } = *node.payload()
            && let Ok(else_stmt) = parsed.ast().statements().get(else_stmt_id)
            && let Statement::Expression { expression } = *else_stmt.payload()
            && parsed
                .ast()
                .expressions()
                .get(expression)
                .is_ok_and(|n| matches!(n.payload(), Expression::If { .. }))
        {
            nested_else_ifs.push(expression);
        }
    }

    let mut best: Option<(usize, ExpressionId, lang_frontend::source::Span)> = None;
    for (expr_id, node) in parsed.ast().expressions().iter() {
        if nested_else_ifs.contains(&expr_id) {
            continue;
        }
        let Expression::If {
            keyword_span,
            then_branch,
            ..
        } = *node.payload()
        else {
            continue;
        };
        let if_span = node.span();
        if if_span.source_id() != source_id || if_span.end() > text.len() {
            continue;
        }
        let Ok(then_node) = parsed.ast().statements().get(then_branch) else {
            continue;
        };
        let header_range = Range::new(
            utf16_position(sources, source_id, keyword_span.start())?,
            utf16_position(sources, source_id, then_node.span().start())?,
        );
        if !ranges_overlap(header_range, requested_range) {
            continue;
        }
        let len = if_span.len();
        if best.is_none_or(|(best_len, ..)| len < best_len) {
            best = Some((len, expr_id, if_span));
        }
    }

    let Some((_, root_if, if_span)) = best else {
        return Ok(());
    };
    let Some(new_text) = render_if_chain_as_when(parsed, text, root_if, if_span) else {
        return Ok(());
    };

    let edit = TextEdit {
        range: span_range(sources, if_span)?,
        new_text,
    };
    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
        title: "Replace 'if' with 'when'".to_owned(),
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

/// 当光标位于 `when` 头部时提供将其转换为 `if / else if / else` 链的重构（SPEC-0392 §854）。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_replace_when_with_if_actions(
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
        Option<ExpressionId>,
        &[WhenEntry],
    )> = None;
    for (_, node) in parsed.ast().expressions().iter() {
        let Expression::When {
            keyword_span,
            subject,
            entries,
        } = node.payload()
        else {
            continue;
        };
        let when_span = node.span();
        if when_span.source_id() != source_id || when_span.end() > text.len() || entries.is_empty()
        {
            continue;
        }
        let header_end = entries[0].span.start().min(when_span.end());
        let header_range = Range::new(
            utf16_position(sources, source_id, keyword_span.start())?,
            utf16_position(sources, source_id, header_end)?,
        );
        if !ranges_overlap(header_range, requested_range) {
            continue;
        }
        let len = when_span.len();
        if best.is_none_or(|(best_len, ..)| len < best_len) {
            best = Some((len, when_span, *subject, entries.as_slice()));
        }
    }

    let Some((_, when_span, subject, entries)) = best else {
        return Ok(());
    };
    let Some(new_text) = render_when_as_if(parsed, text, subject, entries) else {
        return Ok(());
    };

    let edit = TextEdit {
        range: span_range(sources, when_span)?,
        new_text,
    };
    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
        title: "Replace 'when' with 'if'".to_owned(),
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

/// 当光标位于无 `else` 的外层 `if` 头部且其 `then` 块仅包含一个无 `else` 的内层 `if` 时，提供合并重构（SPEC-0392 §870）。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_merge_nested_if_actions(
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
        ExpressionId,
        lang_frontend::source::Span,
        bool,
    )> = None;

    for (_, node) in parsed.ast().expressions().iter() {
        let Expression::If {
            keyword_span,
            condition: outer_cond,
            then_branch: outer_then,
            else_span: None,
            else_branch: None,
        } = *node.payload()
        else {
            continue;
        };
        let outer_span = node.span();
        if outer_span.source_id() != source_id || outer_span.end() > text.len() {
            continue;
        }
        let Ok(outer_then_node) = parsed.ast().statements().get(outer_then) else {
            continue;
        };
        let header_range = Range::new(
            utf16_position(sources, source_id, keyword_span.start())?,
            utf16_position(sources, source_id, outer_then_node.span().start())?,
        );
        if !ranges_overlap(header_range, requested_range) {
            continue;
        }

        let (inner_stmt_id, came_from_block) = match outer_then_node.payload() {
            Statement::Block { elements } | Statement::ControlBody { elements }
                if elements.len() == 1 =>
            {
                (elements[0], true)
            }
            Statement::Expression { .. } => (outer_then, false),
            _ => continue,
        };
        let Ok(inner_stmt_node) = parsed.ast().statements().get(inner_stmt_id) else {
            continue;
        };
        let Statement::Expression {
            expression: inner_expr_id,
        } = *inner_stmt_node.payload()
        else {
            continue;
        };
        let Ok(inner_expr_node) = parsed.ast().expressions().get(inner_expr_id) else {
            continue;
        };
        let Expression::If {
            condition: inner_cond,
            then_branch: inner_then,
            else_span: None,
            else_branch: None,
            ..
        } = *inner_expr_node.payload()
        else {
            continue;
        };
        let Ok(inner_then_node) = parsed.ast().statements().get(inner_then) else {
            continue;
        };
        if matches!(inner_then_node.payload(), Statement::Error)
            || inner_then_node.span().end() > text.len()
        {
            continue;
        }
        let len = outer_span.len();
        if best.is_none_or(|(best_len, ..)| len < best_len) {
            best = Some((
                len,
                outer_span,
                outer_cond,
                inner_cond,
                inner_then_node.span(),
                came_from_block,
            ));
        }
    }

    let Some((_, outer_span, outer_cond, inner_cond, inner_then_span, came_from_block)) = best
    else {
        return Ok(());
    };
    let (Some(lhs), Some(rhs)) = (
        format_cond_for_logical_and(parsed, text, outer_cond),
        format_cond_for_logical_and(parsed, text, inner_cond),
    ) else {
        return Ok(());
    };
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let raw_body = &text[inner_then_span.start()..inner_then_span.end()];
    let body = if came_from_block {
        dedent_continuation_lines(raw_body, nl)
    } else {
        raw_body.to_owned()
    };

    let edit = TextEdit {
        range: span_range(sources, outer_span)?,
        new_text: format!("if ({lhs} && {rhs}) {body}"),
    };
    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
        title: "Merge nested 'if'".to_owned(),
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

fn format_cond_for_logical_and(
    parsed: &ParsedFile,
    text: &str,
    expr_id: ExpressionId,
) -> Option<String> {
    let node = parsed.ast().expressions().get(expr_id).ok()?;
    if matches!(node.payload(), Expression::Error) {
        return None;
    }
    let raw = text.get(node.span().start()..node.span().end())?;
    let mut inner_id = expr_id;
    let mut unwrapped_group = false;
    while let Ok(cur) = parsed.ast().expressions().get(inner_id) {
        if let Expression::Group { expression } = *cur.payload() {
            inner_id = expression;
            unwrapped_group = true;
        } else {
            break;
        }
    }
    let inner_payload = parsed.ast().expressions().get(inner_id).ok()?.payload();
    let needs_parens = !unwrapped_group
        && matches!(
            inner_payload,
            Expression::Binary {
                operator: BinaryOperator::LogicalOr,
                ..
            } | Expression::If { .. }
                | Expression::When { .. }
        );
    if needs_parens {
        Some(format!("({raw})"))
    } else {
        Some(raw.to_owned())
    }
}

fn is_pure_repeatable_subject(parsed: &ParsedFile, expr_id: ExpressionId, depth: usize) -> bool {
    if depth > 8 {
        return false;
    }
    let Ok(node) = parsed.ast().expressions().get(expr_id) else {
        return false;
    };
    match *node.payload() {
        Expression::Name | Expression::This | Expression::Literal(_) => true,
        Expression::Group { expression } => {
            is_pure_repeatable_subject(parsed, expression, depth + 1)
        }
        Expression::Member {
            receiver,
            safe: false,
            ..
        } => is_pure_repeatable_subject(parsed, receiver, depth + 1),
        _ => false,
    }
}

fn render_when_as_if(
    parsed: &ParsedFile,
    text: &str,
    subject: Option<ExpressionId>,
    entries: &[WhenEntry],
) -> Option<String> {
    let subject_text = match subject {
        Some(subj_id) => {
            if !is_pure_repeatable_subject(parsed, subj_id, 0) {
                return None;
            }
            let subj_node = parsed.ast().expressions().get(subj_id).ok()?;
            Some(text.get(subj_node.span().start()..subj_node.span().end())?)
        }
        None => None,
    };

    if entries.is_empty() || entries[0].else_span.is_some() {
        return None;
    }
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = String::new();

    for (idx, entry) in entries.iter().enumerate() {
        let body_node = parsed.ast().statements().get(entry.body).ok()?;
        if matches!(body_node.payload(), Statement::Error) {
            return None;
        }
        let raw_body = text.get(body_node.span().start()..body_node.span().end())?;
        let body = dedent_continuation_lines(raw_body, nl);

        if entry.else_span.is_some() {
            if idx + 1 != entries.len() {
                return None;
            }
            out.push_str(&format!(" else {body}"));
        } else {
            if entry.conditions.is_empty() {
                return None;
            }
            let mut parts = Vec::with_capacity(entry.conditions.len());
            for cond in &entry.conditions {
                parts.push(render_when_condition(parsed, text, subject_text, cond)?);
            }
            let joined = parts.join(" || ");
            if idx == 0 {
                out.push_str(&format!("if ({joined}) {body}"));
            } else {
                out.push_str(&format!(" else if ({joined}) {body}"));
            }
        }
    }

    Some(out)
}

fn render_when_condition(
    parsed: &ParsedFile,
    text: &str,
    subject_text: Option<&str>,
    cond: &WhenCondition,
) -> Option<String> {
    match *cond {
        WhenCondition::Expression(expr_id) => {
            let node = parsed.ast().expressions().get(expr_id).ok()?;
            if matches!(node.payload(), Expression::Error) {
                return None;
            }
            let raw = text.get(node.span().start()..node.span().end())?;
            match subject_text {
                Some(subj) => {
                    let needs_parens = matches!(
                        node.payload(),
                        Expression::Binary {
                            operator: BinaryOperator::LogicalOr | BinaryOperator::LogicalAnd,
                            ..
                        }
                    );
                    if needs_parens {
                        Some(format!("{subj} == ({raw})"))
                    } else {
                        Some(format!("{subj} == {raw}"))
                    }
                }
                None => Some(raw.to_owned()),
            }
        }
        WhenCondition::TypeTest {
            negated, type_ref, ..
        } => {
            let subj = subject_text?;
            let ty_node = parsed.ast().type_refs().get(type_ref).ok()?;
            let ty_text = text.get(ty_node.span().start()..ty_node.span().end())?;
            let op = if negated { "!is" } else { "is" };
            Some(format!("{subj} {op} {ty_text}"))
        }
        WhenCondition::Contains {
            negated,
            expression,
            ..
        } => {
            let subj = subject_text?;
            let expr_node = parsed.ast().expressions().get(expression).ok()?;
            if matches!(expr_node.payload(), Expression::Error) {
                return None;
            }
            let expr_text = text.get(expr_node.span().start()..expr_node.span().end())?;
            let op = if negated { "!in" } else { "in" };
            Some(format!("{subj} {op} {expr_text}"))
        }
    }
}

fn dedent_continuation_lines(body: &str, nl: &str) -> String {
    let mut lines = body.split('\n');
    let Some(first) = lines.next() else {
        return String::new();
    };
    let mut out = first.trim_end_matches('\r').to_owned();
    for line in lines {
        let clean = line.trim_end_matches('\r');
        out.push_str(nl);
        if let Some(stripped) = clean.strip_prefix("    ") {
            out.push_str(stripped);
        } else {
            out.push_str(clean);
        }
    }
    out
}

fn render_if_chain_as_when(
    parsed: &ParsedFile,
    text: &str,
    root_if: ExpressionId,
    root_span: lang_frontend::source::Span,
) -> Option<String> {
    let mut arms: Vec<(Option<&str>, &str)> = Vec::new();
    let mut current = root_if;
    loop {
        let node = parsed.ast().expressions().get(current).ok()?;
        let Expression::If {
            condition,
            then_branch,
            else_branch,
            ..
        } = *node.payload()
        else {
            return None;
        };
        let cond_node = parsed.ast().expressions().get(condition).ok()?;
        if matches!(cond_node.payload(), Expression::Error) {
            return None;
        }
        let cond_text = text.get(cond_node.span().start()..cond_node.span().end())?;
        let then_node = parsed.ast().statements().get(then_branch).ok()?;
        if matches!(then_node.payload(), Statement::Error) {
            return None;
        }
        let then_text = text.get(then_node.span().start()..then_node.span().end())?;
        arms.push((Some(cond_text), then_text));

        let Some(else_stmt_id) = else_branch else {
            break;
        };
        let else_node = parsed.ast().statements().get(else_stmt_id).ok()?;
        if matches!(else_node.payload(), Statement::Error) {
            return None;
        }
        if let Statement::Expression { expression } = *else_node.payload()
            && parsed
                .ast()
                .expressions()
                .get(expression)
                .is_ok_and(|n| matches!(n.payload(), Expression::If { .. }))
        {
            current = expression;
            continue;
        }
        let else_text = text.get(else_node.span().start()..else_node.span().end())?;
        arms.push((None, else_text));
        break;
    }

    let line_start = text[..root_span.start()]
        .rfind('\n')
        .map_or(0, |idx| idx + 1);
    let base_indent: String = text[line_start..root_span.start()]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let arm_indent = format!("{base_indent}    ");
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };

    let mut out = format!("when {{{nl}");
    for (cond, body) in arms {
        let indented_body = reindent_continuation_lines(body, "    ", nl);
        match cond {
            Some(c) => {
                out.push_str(&format!("{arm_indent}{c} -> {indented_body}{nl}"));
            }
            None => {
                out.push_str(&format!("{arm_indent}else -> {indented_body}{nl}"));
            }
        }
    }
    out.push_str(&format!("{base_indent}}}"));
    Some(out)
}

fn reindent_continuation_lines(body: &str, extra_indent: &str, nl: &str) -> String {
    let mut lines = body.split('\n');
    let Some(first) = lines.next() else {
        return String::new();
    };
    let mut out = first.trim_end_matches('\r').to_owned();
    for line in lines {
        let clean = line.trim_end_matches('\r');
        out.push_str(nl);
        if !clean.is_empty() {
            out.push_str(extra_indent);
            out.push_str(clean);
        }
    }
    out
}

pub(super) fn invert_condition(parsed: &ParsedFile, text: &str, expr_id: ExpressionId) -> String {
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
