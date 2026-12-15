//! SPEC-0392 §879 函数体风格互转重构（`Convert to expression body` / `Convert to block body`）
//! 与冗余非空断言消除重构（`Remove redundant '!!'`）。

use std::collections::{BTreeSet, HashMap};

use lang_frontend::{
    ast::ExpressionId,
    lexer::{Lexeme, LexemeKind, Symbol, TokenKind, lex},
    name_resolution::SourceUnitId,
    parser::{Expression, FunctionBody, FunctionForm, Item, ParsedFile, Statement},
    source::{SourceId, SourceMap, Span},
    type_checking::{
        BuiltinType, CompilationUnitTypes, UnitExpressionId, UnitTypeKind, UnitTypeRefId,
    },
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{build_single_file_edit, ranges_overlap};
use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    scope_query::non_trivia_tokens_through,
};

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
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let lexemes = lex(sources, source_id)
        .map(|l| l.lexemes().to_vec())
        .unwrap_or_default();
    let modified_spans: HashMap<usize, Span> = parsed
        .ast()
        .items()
        .iter()
        .filter_map(|(_, node)| match node.payload() {
            Item::Modified { declaration, .. } => Some((declaration.index(), node.span())),
            _ => None,
        })
        .collect();
    let mut seen_blocks: BTreeSet<(usize, usize)> = BTreeSet::new();
    let mut seen_exprs: BTreeSet<(usize, usize)> = BTreeSet::new();

    for (item_id, node) in parsed.ast().items().iter() {
        let Item::Function { form, .. } = node.payload() else {
            continue;
        };
        let outer_span = modified_spans
            .get(&item_id.index())
            .copied()
            .unwrap_or_else(|| node.span());
        if outer_span.source_id() != source_id {
            continue;
        }
        let outer_range = span_range(sources, outer_span)?;
        if !ranges_overlap(outer_range, requested_range) {
            continue;
        }

        match form {
            FunctionForm::Explicit { type_ref, body, .. } => {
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
                            || range_contains_comments(
                                text,
                                &lexemes,
                                block_span.start(),
                                block_span.end(),
                            )
                            || !seen_blocks.insert((block_span.start(), block_span.end()))
                        {
                            continue;
                        }
                        let Some(target_span) = single_convertible_block_expr(
                            typed,
                            parsed,
                            source_unit,
                            block_node.payload(),
                            is_unit_ret,
                        ) else {
                            continue;
                        };
                        let Some(expr_text) = slice_span(text, target_span) else {
                            continue;
                        };
                        let block_range = span_range(sources, block_span)?;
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
                        if equals_span.is_empty()
                            || matches!(expr_node.payload(), Expression::Error)
                            || equals_span.source_id() != source_id
                            || expr_span.source_id() != source_id
                            || equals_span.start() > expr_span.end()
                            || range_contains_comments(
                                text,
                                &lexemes,
                                equals_span.start(),
                                expr_span.start(),
                            )
                            || !seen_exprs.insert((equals_span.start(), expr_span.end()))
                        {
                            continue;
                        }
                        let Some(expr_text) = slice_span(text, expr_span).map(str::trim) else {
                            continue;
                        };
                        if expr_text.is_empty() {
                            continue;
                        }
                        let body_range = Range::new(
                            utf16_position(sources, source_id, equals_span.start())?,
                            utf16_position(sources, source_id, expr_span.end())?,
                        );
                        let indent = line_indent_of(text, outer_span.start());
                        let body_stmt = if is_unit_ret
                            || matches!(expr_node.payload(), Expression::Return { .. })
                        {
                            expr_text.to_owned()
                        } else {
                            format!("return {expr_text}")
                        };
                        let replacement = format!("{{{nl}{indent}    {body_stmt}{nl}{indent}}}");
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
            FunctionForm::ImplicitUnitBlock(block_id) => {
                let Ok(block_node) = parsed.ast().statements().get(*block_id) else {
                    continue;
                };
                let block_span = block_node.span();
                if block_span.source_id() != source_id
                    || range_contains_comments(text, &lexemes, block_span.start(), block_span.end())
                    || !seen_blocks.insert((block_span.start(), block_span.end()))
                {
                    continue;
                }
                let Some(target_span) = single_convertible_block_expr(
                    typed,
                    parsed,
                    source_unit,
                    block_node.payload(),
                    true,
                ) else {
                    continue;
                };
                let Some(expr_text) = slice_span(text, target_span).map(str::trim) else {
                    continue;
                };
                if expr_text.is_empty() {
                    continue;
                }
                let tokens_before =
                    non_trivia_tokens_through(sources, source_id, block_span.start());
                let Some(rparen) = tokens_before.last() else {
                    continue;
                };
                if !matches!(
                    rparen.kind(),
                    LexemeKind::Token(TokenKind::Symbol(Symbol::RightParen))
                ) {
                    continue;
                }
                let replace_range = Range::new(
                    utf16_position(sources, source_id, rparen.span().end())?,
                    utf16_position(sources, source_id, block_span.end())?,
                );
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(replace_range, format!(": Unit = {expr_text}")),
                    supports_document_changes,
                );
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: "Convert to expression body".to_owned(),
                    kind: Some(CodeActionKind::REFACTOR_REWRITE),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
            }
            FunctionForm::ImplicitUnitAbsent => {}
        }
    }

    Ok(())
}

fn single_convertible_block_expr(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    stmt: &Statement,
    is_unit_ret: bool,
) -> Option<Span> {
    let Statement::Block { elements } = stmt else {
        return None;
    };
    if elements.len() != 1 {
        return None;
    }
    let single_stmt = parsed.ast().statements().get(elements[0]).ok()?;
    let Statement::Expression { expression } = single_stmt.payload() else {
        return None;
    };
    let expr_node = parsed.ast().expressions().get(*expression).ok()?;
    match expr_node.payload() {
        Expression::Return {
            value: Some(val_id),
            ..
        } => {
            let val_node = parsed.ast().expressions().get(*val_id).ok()?;
            (!matches!(val_node.payload(), Expression::Error)).then_some(val_node.span())
        }
        Expression::Return { value: None, .. }
        | Expression::Assignment { .. }
        | Expression::Error => None,
        _ if is_unit_ret
            && is_safe_unit_expression_body(typed, parsed, source_unit, *expression) =>
        {
            Some(expr_node.span())
        }
        _ => None,
    }
}

fn line_indent_of(text: &str, offset: usize) -> &str {
    let line_start = text[..offset].rfind('\n').map_or(0, |i| i + 1);
    let rest = &text[line_start..offset];
    let ws_len = rest
        .bytes()
        .take_while(|&b| matches!(b, b' ' | b'\t'))
        .count();
    &rest[..ws_len]
}

fn range_contains_comments(text: &str, lexemes: &[Lexeme], start: usize, end: usize) -> bool {
    let start_idx = lexemes.partition_point(|l| l.span().start() < start);
    for tok in &lexemes[start_idx..] {
        if tok.span().start() >= end {
            break;
        }
        if matches!(tok.kind(), LexemeKind::Trivia(_)) && tok.span().end() <= text.len() {
            let slice = &text[tok.span().start()..tok.span().end()];
            if slice.starts_with("//") || slice.starts_with("/*") {
                return true;
            }
        }
    }
    false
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
