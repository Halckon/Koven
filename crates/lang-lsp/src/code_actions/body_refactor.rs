//! 函数体双向重构：表达式体（`= expr`）与块体（`{ return expr }`）互转（SPEC-0392 §839）。

use std::collections::{BTreeSet, HashMap};

use lang_frontend::{
    ast::TypeRefId,
    lexer::{LexemeKind, Symbol, TokenKind, lex},
    parser::{Expression, FunctionBody, FunctionForm, Item, ParsedFile, Statement},
    source::{SourceId, SourceMap, Span},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{build_single_file_edit, ranges_overlap};
use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    scope_query::non_trivia_tokens_through,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn add_function_body_refactor_actions(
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
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let modified_spans: HashMap<usize, Span> = parsed
        .ast()
        .items()
        .iter()
        .filter_map(|(_, node)| match node.payload() {
            Item::Modified { declaration, .. } => Some((declaration.index(), node.span())),
            _ => None,
        })
        .collect();
    let lexemes = lex(sources, source_id)
        .map(|l| l.lexemes().to_vec())
        .unwrap_or_default();
    let mut handled: BTreeSet<usize> = BTreeSet::new();

    for (item_id, node) in parsed.ast().items().iter() {
        let Item::Function { form, .. } = node.payload() else {
            continue;
        };
        let outer_span = modified_spans
            .get(&item_id.index())
            .copied()
            .unwrap_or_else(|| node.span());
        if !handled.insert(outer_span.start()) {
            continue;
        }
        let outer_range = span_range(sources, outer_span)?;
        if !ranges_overlap(outer_range, requested_range) {
            continue;
        }

        match *form {
            FunctionForm::Explicit {
                type_ref,
                body:
                    FunctionBody::Expression {
                        equals_span,
                        expression,
                    },
                ..
            } => {
                if equals_span.is_empty() {
                    continue;
                }
                let Ok(expr_node) = parsed.ast().expressions().get(expression) else {
                    continue;
                };
                if matches!(expr_node.payload(), Expression::Error) {
                    continue;
                }
                let expr_span = expr_node.span();
                if equals_span.start() > expr_span.end() || expr_span.end() > text.len() {
                    continue;
                }
                let expr_text = text[expr_span.start()..expr_span.end()].trim();
                if expr_text.is_empty() {
                    continue;
                }
                let indent = line_indent_of(text, outer_span.start());
                let is_unit = is_unit_type_ref(parsed, sources, type_ref);
                let body_stmt = if is_unit {
                    expr_text.to_owned()
                } else {
                    format!("return {expr_text}")
                };
                let replacement = format!("{{{nl}{indent}    {body_stmt}{nl}{indent}}}");
                let replace_range = Range::new(
                    utf16_position(sources, source_id, equals_span.start())?,
                    utf16_position(sources, source_id, expr_span.end())?,
                );
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(replace_range, replacement),
                    supports_document_changes,
                );
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: "Convert to block body".to_owned(),
                    kind: Some(CodeActionKind::REFACTOR_REWRITE),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
            }
            FunctionForm::Explicit {
                type_ref,
                body: FunctionBody::Block(block_stmt_id),
                ..
            } => {
                let is_unit = is_unit_type_ref(parsed, sources, type_ref);
                let Some((block_span, inner_text)) = extract_single_expr_from_block(
                    parsed,
                    text,
                    &lexemes,
                    block_stmt_id,
                    is_unit,
                    true,
                ) else {
                    continue;
                };
                let replace_range = span_range(sources, block_span)?;
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(replace_range, format!("= {inner_text}")),
                    supports_document_changes,
                );
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: "Convert to expression body".to_owned(),
                    kind: Some(CodeActionKind::REFACTOR_REWRITE),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
            }
            FunctionForm::ImplicitUnitBlock(block_stmt_id) => {
                let Some((block_span, inner_text)) = extract_single_expr_from_block(
                    parsed,
                    text,
                    &lexemes,
                    block_stmt_id,
                    true,
                    false,
                ) else {
                    continue;
                };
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
                    TextEdit::new(replace_range, format!(": Unit = {inner_text}")),
                    supports_document_changes,
                );
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: "Convert to expression body".to_owned(),
                    kind: Some(CodeActionKind::REFACTOR_REWRITE),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
            }
            FunctionForm::ImplicitUnitAbsent
            | FunctionForm::Explicit {
                body: FunctionBody::Absent,
                ..
            } => {}
        }
    }

    Ok(())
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

pub(super) fn is_unit_type_ref(
    parsed: &ParsedFile,
    sources: &SourceMap,
    type_ref: TypeRefId,
) -> bool {
    parsed
        .ast()
        .type_refs()
        .get(type_ref)
        .ok()
        .and_then(|node| sources.slice(node.span()).ok())
        .is_some_and(|s| matches!(s.trim(), "Unit" | "koven.core.Unit"))
}

fn block_contains_comments(
    text: &str,
    lexemes: &[lang_frontend::lexer::Lexeme],
    block_span: Span,
) -> bool {
    let start_idx = lexemes.partition_point(|l| l.span().start() < block_span.start());
    for tok in &lexemes[start_idx..] {
        if tok.span().start() >= block_span.end() {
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

fn extract_single_expr_from_block<'a>(
    parsed: &ParsedFile,
    text: &'a str,
    lexemes: &[lang_frontend::lexer::Lexeme],
    block_stmt_id: lang_frontend::ast::StatementId,
    is_unit: bool,
    allow_return: bool,
) -> Option<(Span, &'a str)> {
    let block_node = parsed.ast().statements().get(block_stmt_id).ok()?;
    let block_span = block_node.span();
    if block_span.end() > text.len() || block_contains_comments(text, lexemes, block_span) {
        return None;
    }
    let Statement::Block { elements } = block_node.payload() else {
        return None;
    };
    let &[single_stmt_id] = elements.as_slice() else {
        return None;
    };
    let stmt_node = parsed.ast().statements().get(single_stmt_id).ok()?;
    let Statement::Expression { expression } = stmt_node.payload() else {
        return None;
    };
    let expr_node = parsed.ast().expressions().get(*expression).ok()?;
    let target_expr_id = match expr_node.payload() {
        Expression::Return {
            value: Some(ret_val),
            ..
        } if allow_return => *ret_val,
        Expression::Return { .. }
        | Expression::Break { .. }
        | Expression::Continue { .. }
        | Expression::Error => return None,
        _ if is_unit => *expression,
        _ => return None,
    };
    let target_node = parsed.ast().expressions().get(target_expr_id).ok()?;
    if matches!(target_node.payload(), Expression::Error) {
        return None;
    }
    let target_span = target_node.span();
    if target_span.end() > text.len() {
        return None;
    }
    let expr_text = text[target_span.start()..target_span.end()].trim();
    (!expr_text.is_empty()).then_some((block_span, expr_text))
}
