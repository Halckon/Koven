//! SPEC-0392 §922: 语义保持重构 CodeAction：
//! - `Add explicit ': Unit' return type` / `Remove explicit ': Unit' return type`（仅块体函数且无注释损失）
//! - `Convert 'while (true)' to 'loop'` / `Convert 'loop' to 'while (true)'`（仅字面量 `true` 且无注释损失）

use lang_frontend::{
    lexer::{Lexeme, LexemeKind, Symbol, TokenKind, lex},
    name_resolution::{DeclarationId, SourceUnitId},
    parser::{
        Expression, FunctionBody, FunctionForm, Item, LiteralKind, NameMarker, ParsedFile,
        Statement, TypeRef,
    },
    source::{SourceId, SourceMap},
    type_checking::{BuiltinType, CompilationUnitTypes, UnitTypeKind, UnitTypeRefId},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{build_single_file_edit, ranges_overlap};
use crate::position_adapter::{PositionMappingError, span_range, utf16_position};

#[allow(clippy::too_many_arguments)]
pub(super) fn add_batch_922_refactors(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    visible_types: &[(String, DeclarationId)],
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let lexemes = lex(sources, source_id)
        .map(|f| f.lexemes().to_vec())
        .unwrap_or_default();

    add_unit_return_refactors(
        typed,
        parsed,
        sources,
        &lexemes,
        source_unit,
        source_id,
        text,
        uri,
        doc_version,
        requested_range,
        visible_types,
        supports_document_changes,
        actions,
    )?;

    add_infinite_loop_refactors(
        typed,
        parsed,
        sources,
        &lexemes,
        source_unit,
        source_id,
        text,
        uri,
        doc_version,
        requested_range,
        supports_document_changes,
        actions,
    )?;

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn add_unit_return_refactors(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    sources: &SourceMap,
    lexemes: &[Lexeme],
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    visible_types: &[(String, DeclarationId)],
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let unit_shadowed = visible_types.iter().any(|(name, _)| name == "Unit");

    for (_, node) in parsed.ast().items().iter() {
        let Item::Function {
            name: NameMarker::Present(name_span),
            form,
            ..
        } = node.payload()
        else {
            continue;
        };
        if name_span.source_id() != source_id {
            continue;
        }
        match form {
            FunctionForm::ImplicitUnitBlock(body_stmt) => {
                if unit_shadowed || unit_shadowed_by_type_param(parsed, text, node.span()) {
                    continue;
                }
                let Ok(body_node) = parsed.ast().statements().get(*body_stmt) else {
                    continue;
                };
                let Some(rparen_end) =
                    find_param_rparen_end(lexemes, name_span.end(), body_node.span().start())
                else {
                    continue;
                };
                let header_range = Range::new(
                    utf16_position(sources, source_id, node.span().start())?,
                    utf16_position(sources, source_id, rparen_end)?,
                );
                if !ranges_overlap(header_range, requested_range) {
                    continue;
                }
                let insert_pos = utf16_position(sources, source_id, rparen_end)?;
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(Range::new(insert_pos, insert_pos), ": Unit".to_owned()),
                    supports_document_changes,
                );
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: "Add explicit ': Unit' return type".to_owned(),
                    kind: Some(CodeActionKind::REFACTOR_REWRITE),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
            }
            FunctionForm::Explicit {
                colon_span,
                type_ref,
                result_source: None,
                body: FunctionBody::Block(_),
            } => {
                if colon_span.is_empty() || colon_span.source_id() != source_id {
                    continue;
                }
                let Ok(type_node) = parsed.ast().type_refs().get(*type_ref) else {
                    continue;
                };
                let TypeRef::Qualified {
                    segments,
                    nullable_span: None,
                } = type_node.payload()
                else {
                    continue;
                };
                if segments.len() != 1 || !segments[0].arguments.is_empty() {
                    continue;
                }
                let seg_span = segments[0].name_span;
                if text.get(seg_span.start()..seg_span.end()) != Some("Unit") {
                    continue;
                }
                let resolved_ty = typed
                    .type_ref_type(UnitTypeRefId::new(source_unit, *type_ref))
                    .or_else(|| {
                        typed
                            .signatures()
                            .type_ref_type(UnitTypeRefId::new(source_unit, *type_ref))
                    });
                if !resolved_ty.is_some_and(|ty| {
                    matches!(
                        typed.types().get(ty),
                        Some(UnitTypeKind::Builtin(BuiltinType::Unit))
                    )
                }) {
                    continue;
                }
                if has_comment_in_range(lexemes, text, colon_span.start(), type_node.span().end()) {
                    continue;
                }
                let header_range = Range::new(
                    utf16_position(sources, source_id, node.span().start())?,
                    utf16_position(sources, source_id, type_node.span().end())?,
                );
                if !ranges_overlap(header_range, requested_range) {
                    continue;
                }
                let del_range = Range::new(
                    utf16_position(sources, source_id, colon_span.start())?,
                    utf16_position(sources, source_id, type_node.span().end())?,
                );
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(del_range, String::new()),
                    supports_document_changes,
                );
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: "Remove explicit ': Unit' return type".to_owned(),
                    kind: Some(CodeActionKind::REFACTOR_REWRITE),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
            }
            _ => {}
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn add_infinite_loop_refactors(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    sources: &SourceMap,
    lexemes: &[Lexeme],
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    for (_, stmt_node) in parsed.ast().statements().iter() {
        match stmt_node.payload() {
            Statement::While {
                keyword_span,
                condition,
                body,
            } => {
                if keyword_span.is_empty() || keyword_span.source_id() != source_id {
                    continue;
                }
                if !is_pure_true_literal(parsed, *condition) {
                    continue;
                }
                let Ok(body_node) = parsed.ast().statements().get(*body) else {
                    continue;
                };
                let body_start = body_node.span().start();
                if body_start <= keyword_span.end() {
                    continue;
                }
                if has_comment_in_range(lexemes, text, keyword_span.start(), body_start) {
                    continue;
                }
                let header_range = Range::new(
                    utf16_position(sources, source_id, keyword_span.start())?,
                    utf16_position(sources, source_id, body_start)?,
                );
                if !ranges_overlap(header_range, requested_range) {
                    continue;
                }
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(header_range, "loop ".to_owned()),
                    supports_document_changes,
                );
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: "Convert 'while (true)' to 'loop'".to_owned(),
                    kind: Some(CodeActionKind::REFACTOR_REWRITE),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
            }
            Statement::Loop { keyword_span, body } => {
                if keyword_span.is_empty() || keyword_span.source_id() != source_id {
                    continue;
                }
                if !loop_safe_to_convert_to_while_true(typed, parsed, source_unit, stmt_node.span())
                {
                    continue;
                }
                let Ok(body_node) = parsed.ast().statements().get(*body) else {
                    continue;
                };
                let body_start = body_node.span().start();
                if body_start < keyword_span.end() {
                    continue;
                }
                if has_comment_in_range(lexemes, text, keyword_span.end(), body_start) {
                    continue;
                }
                let header_range = Range::new(
                    utf16_position(sources, source_id, keyword_span.start())?,
                    utf16_position(sources, source_id, body_start)?,
                );
                if !ranges_overlap(header_range, requested_range) {
                    continue;
                }
                let kw_range = span_range(sources, *keyword_span)?;
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(kw_range, "while (true)".to_owned()),
                    supports_document_changes,
                );
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: "Convert 'loop' to 'while (true)'".to_owned(),
                    kind: Some(CodeActionKind::REFACTOR_REWRITE),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
            }
            _ => {}
        }
    }
    Ok(())
}

/// 仅当 `loop` 自身包含可命中的 `break` 或所在函数返回 `Unit` 时，转换为 `while (true)` 才不会引入 L0088。
fn loop_safe_to_convert_to_while_true(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    loop_span: lang_frontend::source::Span,
) -> bool {
    let span_contains = |outer: lang_frontend::source::Span, inner: lang_frontend::source::Span| {
        outer.source_id() == inner.source_id()
            && outer.start() <= inner.start()
            && inner.end() <= outer.end()
    };

    // 1. Check whether any `break` targets this exact `loop` directly (no intervening loop/callable).
    for (_, expr_node) in parsed.ast().expressions().iter() {
        let Expression::Break { keyword_span } = expr_node.payload() else {
            continue;
        };
        if !span_contains(loop_span, *keyword_span) {
            continue;
        }
        let innermost_loop = parsed
            .ast()
            .statements()
            .iter()
            .filter(|(_, s)| {
                matches!(
                    s.payload(),
                    Statement::While { .. } | Statement::For { .. } | Statement::Loop { .. }
                ) && span_contains(s.span(), *keyword_span)
            })
            .min_by_key(|(_, s)| s.span().len())
            .map(|(_, s)| s.span());
        if innermost_loop != Some(loop_span) {
            continue;
        }
        let crossed_callable = parsed.ast().items().iter().any(|(_, item)| {
            matches!(item.payload(), Item::Function { .. } | Item::Deinit { .. })
                && span_contains(loop_span, item.span())
                && span_contains(item.span(), *keyword_span)
        }) || parsed.ast().expressions().iter().any(|(_, lam)| {
            matches!(lam.payload(), Expression::Lambda { .. })
                && span_contains(loop_span, lam.span())
                && span_contains(lam.span(), *keyword_span)
        });
        if !crossed_callable {
            return true;
        }
    }

    // 2. Otherwise require enclosing callable to be a Unit-returning function or deinit.
    let enclosing_lambda = parsed
        .ast()
        .expressions()
        .iter()
        .filter(|(_, node)| {
            matches!(node.payload(), Expression::Lambda { .. })
                && span_contains(node.span(), loop_span)
        })
        .min_by_key(|(_, node)| node.span().len());
    let enclosing_item = parsed
        .ast()
        .items()
        .iter()
        .filter(|(_, node)| {
            matches!(node.payload(), Item::Function { .. } | Item::Deinit { .. })
                && span_contains(node.span(), loop_span)
        })
        .min_by_key(|(_, node)| node.span().len());
    if let Some((_, lam)) = enclosing_lambda
        && enclosing_item.is_none_or(|(_, item)| lam.span().len() < item.span().len())
    {
        return false;
    }
    let Some((_, item)) = enclosing_item else {
        return false;
    };
    match item.payload() {
        Item::Deinit { .. } => true,
        Item::Function {
            form: FunctionForm::ImplicitUnitBlock(_),
            ..
        } => true,
        Item::Function {
            form: FunctionForm::Explicit { type_ref, .. },
            ..
        } => typed
            .type_ref_type(UnitTypeRefId::new(source_unit, *type_ref))
            .or_else(|| {
                typed
                    .signatures()
                    .type_ref_type(UnitTypeRefId::new(source_unit, *type_ref))
            })
            .is_some_and(|ty| {
                matches!(
                    typed.types().get(ty),
                    Some(UnitTypeKind::Builtin(BuiltinType::Unit))
                )
            }),
        _ => false,
    }
}

fn is_pure_true_literal(
    parsed: &ParsedFile,
    mut expr_id: lang_frontend::ast::ExpressionId,
) -> bool {
    for _ in 0..16 {
        let Ok(node) = parsed.ast().expressions().get(expr_id) else {
            return false;
        };
        match node.payload() {
            Expression::Group { expression } => expr_id = *expression,
            Expression::Literal(LiteralKind::Boolean(true)) => return true,
            _ => return false,
        }
    }
    false
}

fn find_param_rparen_end(
    lexemes: &[Lexeme],
    after_name: usize,
    body_start: usize,
) -> Option<usize> {
    let mut depth = 0usize;
    let mut saw_lparen = false;
    for lexeme in lexemes {
        if lexeme.span().start() < after_name {
            continue;
        }
        if lexeme.span().start() >= body_start {
            break;
        }
        match lexeme.kind() {
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftParen)) => {
                saw_lparen = true;
                depth += 1;
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::RightParen)) if saw_lparen => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(lexeme.span().end());
                }
            }
            _ => {}
        }
    }
    None
}

fn has_comment_in_range(lexemes: &[Lexeme], text: &str, start: usize, end: usize) -> bool {
    for lexeme in lexemes {
        if lexeme.span().end() <= start {
            continue;
        }
        if lexeme.span().start() >= end {
            break;
        }
        if matches!(lexeme.kind(), LexemeKind::Trivia(_))
            && let Some(slice) = text.get(lexeme.span().start()..lexeme.span().end())
            && (slice.starts_with("//") || slice.starts_with("/*"))
        {
            return true;
        }
    }
    false
}

fn unit_shadowed_by_type_param(
    parsed: &ParsedFile,
    text: &str,
    fn_span: lang_frontend::source::Span,
) -> bool {
    for (_, item_node) in parsed.ast().items().iter() {
        let sp = item_node.span();
        if sp.source_id() != fn_span.source_id()
            || sp.start() > fn_span.start()
            || fn_span.end() > sp.end()
        {
            continue;
        }
        let type_params = match item_node.payload() {
            Item::Function {
                type_parameters, ..
            } => type_parameters.as_slice(),
            Item::Classifier(classifier) => classifier.type_parameters.as_slice(),
            _ => continue,
        };
        if type_params.iter().any(|tp| {
            matches!(tp.name, NameMarker::Present(nsp) if text.get(nsp.start()..nsp.end()) == Some("Unit"))
        }) {
            return true;
        }
    }
    false
}
