//! SPEC-0392 §902：`Convert 'when' to 'if'` 重构（支持无主语与纯主语 `when`，守护有副作用主语不重复求值）。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::SourceUnitId,
    parser::{
        BinaryOperator, Expression, FunctionBody, FunctionForm, Item, ParsedFile, Statement,
        WhenCondition, WhenEntry,
    },
    source::{SourceId, SourceMap, Span},
    type_checking::{BuiltinType, CompilationUnitTypes, UnitExpressionId, UnitTypeKind},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::position_adapter::{PositionMappingError, span_range};

use super::{
    super::{build_single_file_edit, equivalence_guards::branch_tail, ranges_overlap},
    if_to_when_refactor::line_indent,
};

/// 针对光标落在 `when` 关键字上的可安全转换 `when` 表达式，提供 `Convert 'when' to 'if'` 重构。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_when_to_if_refactors(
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
    let mut handled: BTreeSet<(usize, usize)> = BTreeSet::new();

    for (when_id, node) in parsed.ast().expressions().iter() {
        let Expression::When {
            keyword_span,
            subject,
            entries,
        } = node.payload()
        else {
            continue;
        };
        if keyword_span.source_id() != source_id {
            continue;
        }
        // 触发范围覆盖 `when (subject)` 头部。
        let subject_node = subject.and_then(|id| parsed.ast().expressions().get(id).ok());
        let mut header_range = span_range(sources, *keyword_span)?;
        if let Some(subject_node) = subject_node {
            header_range.end = span_range(sources, subject_node.span())?.end;
        }
        if !ranges_overlap(header_range, requested_range) {
            continue;
        }
        let has_else = entries.iter().any(|e| e.else_span.is_some());
        let is_statement = is_statement_position_expr(parsed, when_id, 0);
        if !has_else && !is_statement {
            continue;
        }
        if is_statement && !arms_join_as_if(typed, parsed, source_unit, entries, has_else) {
            continue;
        }
        let when_span = node.span();
        // 无 `else` 的 `if` 会取走紧随其后的外层 `else`；`when` 有花括号，没有这个问题。
        if !has_else && ends_then_branch_before_else(parsed, when_span) {
            continue;
        }
        if !handled.insert((when_span.start(), when_span.end())) {
            continue;
        }

        let Some(replacement) =
            build_if_chain_from_when(parsed, text, when_span.start(), *subject, entries)
        else {
            continue;
        };

        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(span_range(sources, when_span)?, replacement),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: "Convert 'when' to 'if'".to_owned(),
            kind: Some(CodeActionKind::REFACTOR_REWRITE),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }

    Ok(())
}

/// `when` 是否恰好收尾某个带 `else` 的 `if` 的 then 分支（含经 `else if` 链间接收尾）。
fn ends_then_branch_before_else(parsed: &ParsedFile, when_span: Span) -> bool {
    parsed.ast().expressions().iter().any(|(_, node)| {
        let Expression::If {
            then_branch,
            else_branch: Some(_),
            ..
        } = *node.payload()
        else {
            return false;
        };
        parsed
            .ast()
            .statements()
            .get(then_branch)
            .is_ok_and(|then_node| {
                let then_span = then_node.span();
                then_span.source_id() == when_span.source_id() && then_span.end() == when_span.end()
            })
    })
}

fn build_if_chain_from_when(
    parsed: &ParsedFile,
    text: &str,
    when_start: usize,
    subject: Option<ExpressionId>,
    entries: &[WhenEntry],
) -> Option<String> {
    if entries.is_empty() {
        return None;
    }

    let mut non_else_count = 0usize;
    let mut total_conditions = 0usize;
    for (idx, entry) in entries.iter().enumerate() {
        if entry.else_span.is_some() {
            if idx + 1 != entries.len() || !entry.conditions.is_empty() {
                return None;
            }
        } else {
            if entry.conditions.is_empty() {
                return None;
            }
            non_else_count += 1;
            total_conditions += entry.conditions.len();
        }
    }
    if non_else_count == 0 {
        return None;
    }

    let subject_text = if let Some(subj_id) = subject {
        if total_conditions > 1 && !is_pure_repeatable_subject(parsed, subj_id) {
            return None;
        }
        let subj_node = parsed.ast().expressions().get(subj_id).ok()?;
        if matches!(subj_node.payload(), Expression::Error) {
            return None;
        }
        let raw = text
            .get(subj_node.span().start()..subj_node.span().end())?
            .trim();
        if raw.is_empty() {
            return None;
        }
        Some(if subject_needs_parens(parsed, subj_id) {
            format!("({raw})")
        } else {
            raw.to_owned()
        })
    } else {
        None
    };

    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let base_indent = line_indent(text, when_start);
    let inner_indent = format!("{base_indent}    ");

    let mut out = String::new();
    for (idx, entry) in entries.iter().enumerate() {
        let body_block =
            format_when_body_as_block(parsed, text, entry.body, base_indent, &inner_indent, nl)?;
        if entry.else_span.is_some() {
            out.push_str(" else ");
            out.push_str(&body_block);
        } else {
            let cond =
                format_entry_conditions(parsed, text, subject_text.as_deref(), &entry.conditions)?;
            if idx == 0 {
                out.push_str("if (");
            } else {
                out.push_str(" else if (");
            }
            out.push_str(&cond);
            out.push_str(") ");
            out.push_str(&body_block);
        }
    }

    Some(out)
}

/// 语句位置的 `when` 不要求分支类型一致，也可因穷尽而不落空；`if` 链则要求带 `else` 的
/// 每一层分支可 join，且缺少 `else` 时总有落空路径。只在两者一致时允许转换。
fn arms_join_as_if(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    entries: &[WhenEntry],
    has_else: bool,
) -> bool {
    let kind_of = |id| {
        typed
            .expression_type(UnitExpressionId::new(source_unit, id))
            .and_then(|ty| typed.types().get(ty))
    };
    let nothing = UnitTypeKind::Builtin(BuiltinType::Nothing);
    let unit = UnitTypeKind::Builtin(BuiltinType::Unit);
    let mut joined: Option<&UnitTypeKind> = (!has_else && entries.len() > 1).then_some(&unit);
    let mut completes = has_else;
    for entry in entries {
        // 末项不是表达式的分支结果为 `Unit`。
        let Some(kind) = branch_tail(parsed, entry.body).map_or(Some(&unit), kind_of) else {
            return false;
        };
        if *kind == nothing {
            continue;
        }
        completes = true;
        if **joined.get_or_insert(kind) != *kind {
            return false;
        }
    }
    // 穷尽且各分支都不正常结束的 `when` 不会落空，去掉穷尽性后会多出一条落空路径。
    completes
}

fn is_pure_repeatable_subject(parsed: &ParsedFile, mut expr_id: ExpressionId) -> bool {
    loop {
        let Ok(node) = parsed.ast().expressions().get(expr_id) else {
            return false;
        };
        match *node.payload() {
            Expression::Group { expression } => expr_id = expression,
            Expression::Name | Expression::This | Expression::Literal(_) => return true,
            Expression::Member {
                receiver,
                safe: false,
                ..
            } => expr_id = receiver,
            _ => return false,
        }
    }
}

fn subject_needs_parens(parsed: &ParsedFile, expr_id: ExpressionId) -> bool {
    let Ok(node) = parsed.ast().expressions().get(expr_id) else {
        return true;
    };
    !matches!(
        node.payload(),
        Expression::Name
            | Expression::This
            | Expression::Literal(_)
            | Expression::String { .. }
            | Expression::Group { .. }
            | Expression::Member { .. }
            | Expression::Call { .. }
            | Expression::Index { .. }
    )
}

fn format_entry_conditions(
    parsed: &ParsedFile,
    text: &str,
    subject: Option<&str>,
    conditions: &[WhenCondition],
) -> Option<String> {
    let mut parts = Vec::with_capacity(conditions.len());
    let multi = conditions.len() > 1;
    for cond in conditions {
        match *cond {
            WhenCondition::Expression(expr_id) => {
                let node = parsed.ast().expressions().get(expr_id).ok()?;
                if matches!(node.payload(), Expression::Error) {
                    return None;
                }
                let raw = text.get(node.span().start()..node.span().end())?.trim();
                if raw.is_empty() {
                    return None;
                }
                if let Some(subj) = subject {
                    let rhs = if expr_lower_prec_than_eq(node.payload()) {
                        format!("({raw})")
                    } else {
                        raw.to_owned()
                    };
                    parts.push(format!("{subj} == {rhs}"));
                } else {
                    let part = if multi
                        && matches!(
                            node.payload(),
                            Expression::Binary {
                                operator: BinaryOperator::LogicalOr,
                                ..
                            }
                        ) {
                        format!("({raw})")
                    } else {
                        raw.to_owned()
                    };
                    parts.push(part);
                }
            }
            WhenCondition::TypeTest {
                negated, type_ref, ..
            } => {
                let subj = subject?;
                let type_node = parsed.ast().type_refs().get(type_ref).ok()?;
                let ty_text = text
                    .get(type_node.span().start()..type_node.span().end())?
                    .trim();
                if ty_text.is_empty() {
                    return None;
                }
                let op = if negated { "!is" } else { "is" };
                parts.push(format!("{subj} {op} {ty_text}"));
            }
            WhenCondition::Contains {
                negated,
                expression,
                ..
            } => {
                let subj = subject?;
                let rhs_node = parsed.ast().expressions().get(expression).ok()?;
                if matches!(rhs_node.payload(), Expression::Error) {
                    return None;
                }
                let rhs_raw = text
                    .get(rhs_node.span().start()..rhs_node.span().end())?
                    .trim();
                if rhs_raw.is_empty() {
                    return None;
                }
                let rhs = if expr_lower_prec_than_in(rhs_node.payload()) {
                    format!("({rhs_raw})")
                } else {
                    rhs_raw.to_owned()
                };
                let op = if negated { "!in" } else { "in" };
                parts.push(format!("{subj} {op} {rhs}"));
            }
        }
    }
    Some(parts.join(" || "))
}

fn expr_lower_prec_than_eq(payload: &Expression) -> bool {
    matches!(
        payload,
        Expression::Binary {
            operator: BinaryOperator::LogicalOr
                | BinaryOperator::LogicalAnd
                | BinaryOperator::Equal
                | BinaryOperator::NotEqual,
            ..
        } | Expression::Assignment { .. }
            | Expression::If { .. }
            | Expression::When { .. }
    )
}

fn expr_lower_prec_than_in(payload: &Expression) -> bool {
    matches!(
        payload,
        Expression::Binary {
            operator: BinaryOperator::LogicalOr
                | BinaryOperator::LogicalAnd
                | BinaryOperator::Equal
                | BinaryOperator::NotEqual
                | BinaryOperator::In
                | BinaryOperator::NotIn,
            ..
        } | Expression::Assignment { .. }
            | Expression::If { .. }
            | Expression::When { .. }
    )
}

fn format_when_body_as_block(
    parsed: &ParsedFile,
    text: &str,
    body_id: lang_frontend::ast::StatementId,
    base_indent: &str,
    inner_indent: &str,
    nl: &str,
) -> Option<String> {
    let body_node = parsed.ast().statements().get(body_id).ok()?;
    let raw = text
        .get(body_node.span().start()..body_node.span().end())?
        .trim();
    if raw.is_empty() {
        return None;
    }
    if matches!(
        body_node.payload(),
        Statement::Block { .. } | Statement::ControlBody { .. }
    ) && raw.starts_with('{')
        && raw.ends_with('}')
    {
        return Some(raw.to_owned());
    }
    if matches!(body_node.payload(), Statement::Error) {
        return None;
    }
    Some(format!("{{{nl}{inner_indent}{raw}{nl}{base_indent}}}"))
}

/// 值上下文中无 `else` 的穷尽 `when`（如 `enum`/`Boolean`）不可直接转为无 `else` 的 `if-else if`（会报 `L0057`/`L0084`）。
/// 仅在可证明处于语句上下文时放行无 `else` 的 `when` 转换。
pub(super) fn is_statement_position_expr(
    parsed: &ParsedFile,
    expr_id: ExpressionId,
    depth: usize,
) -> bool {
    if depth >= 16 {
        return false;
    }
    let Some(stmt_id) =
        parsed
            .ast()
            .statements()
            .iter()
            .find_map(|(sid, stmt)| match *stmt.payload() {
                Statement::Expression { expression } if expression == expr_id => Some(sid),
                _ => None,
            })
    else {
        return false;
    };
    is_statement_position_stmt(parsed, stmt_id, depth + 1)
}

fn is_statement_position_stmt(parsed: &ParsedFile, stmt_id: StatementId, depth: usize) -> bool {
    if depth >= 16 {
        return false;
    }
    let is_fn_block = parsed.ast().items().iter().any(|(_, item)| {
        matches!(
            item.payload(),
            Item::Function {
                form: FunctionForm::ImplicitUnitBlock(block_id)
                    | FunctionForm::Explicit {
                        body: FunctionBody::Block(block_id),
                        ..
                    },
                ..
            } if *block_id == stmt_id
        )
    });
    if is_fn_block {
        return true;
    }
    for (parent_sid, stmt) in parsed.ast().statements().iter() {
        match stmt.payload() {
            Statement::Block { elements }
            | Statement::ControlBody { elements }
            | Statement::LambdaBody { elements } => {
                if let Some(pos) = elements.iter().position(|&id| id == stmt_id) {
                    if pos + 1 < elements.len() {
                        return true;
                    }
                    return is_statement_position_stmt(parsed, parent_sid, depth + 1);
                }
            }
            Statement::While { body, .. } | Statement::For { body, .. } if *body == stmt_id => {
                return true;
            }
            _ => {}
        }
    }
    for (parent_eid, expr) in parsed.ast().expressions().iter() {
        match expr.payload() {
            Expression::If {
                then_branch,
                else_branch,
                ..
            } if *then_branch == stmt_id || *else_branch == Some(stmt_id) => {
                return is_statement_position_expr(parsed, parent_eid, depth + 1);
            }
            Expression::When { entries, .. } if entries.iter().any(|e| e.body == stmt_id) => {
                return is_statement_position_expr(parsed, parent_eid, depth + 1);
            }
            _ => {}
        }
    }
    false
}
