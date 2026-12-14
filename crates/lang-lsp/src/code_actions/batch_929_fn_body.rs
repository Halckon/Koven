//! SPEC-0392 §929: 函数体形态互转（`Convert to expression body` ↔ `Convert to block body`）。

use lang_frontend::{
    lexer::{LexemeKind, TriviaKind, lex},
    name_resolution::SourceUnitId,
    parser::{Expression, FunctionBody, FunctionForm, Item, ParsedFile, Statement},
    source::{SourceId, SourceMap},
    type_checking::{BuiltinType, CompilationUnitTypes, UnitTypeKind, UnitTypeRefId},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{build_single_file_edit, ranges_overlap};
use crate::position_adapter::{PositionMappingError, span_range, utf16_position};

/// 为与 `requested_range` 重叠的函数声明提供 `Convert to expression body` 与 `Convert to block body`。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_fn_body_conversion_actions(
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
    let lexed = lex(sources, source_id).ok();

    for (_, item_node) in parsed.ast().items().iter() {
        let Item::Function {
            form:
                FunctionForm::Explicit {
                    type_ref,
                    result_source: None,
                    body,
                    ..
                },
            ..
        } = item_node.payload()
        else {
            continue;
        };
        let item_range = span_range(sources, item_node.span())?;
        if !ranges_overlap(item_range, requested_range) {
            continue;
        }

        match body {
            FunctionBody::Block(block_id) => {
                let Ok(block_node) = parsed.ast().statements().get(*block_id) else {
                    continue;
                };
                let Statement::Block { elements } = block_node.payload() else {
                    continue;
                };
                if elements.len() != 1 {
                    continue;
                }
                let Ok(only_stmt) = parsed.ast().statements().get(elements[0]) else {
                    continue;
                };
                let Statement::Expression { expression } = only_stmt.payload() else {
                    continue;
                };
                let Ok(expr_node) = parsed.ast().expressions().get(*expression) else {
                    continue;
                };
                let Expression::Return {
                    value: Some(val_id),
                    ..
                } = expr_node.payload()
                else {
                    continue;
                };
                let Ok(val_node) = parsed.ast().expressions().get(*val_id) else {
                    continue;
                };
                if matches!(
                    val_node.payload(),
                    Expression::Error
                        | Expression::Return { .. }
                        | Expression::Break { .. }
                        | Expression::Continue { .. }
                ) {
                    continue;
                }
                // Soundness / UX guard: never silently drop comments inside the block.
                let block_span = block_node.span();
                if lexed.as_ref().is_some_and(|l| {
                    l.lexemes().iter().any(|tok| {
                        matches!(
                            tok.kind(),
                            LexemeKind::Trivia(TriviaKind::LineComment | TriviaKind::BlockComment)
                        ) && tok.span().start() >= block_span.start()
                            && tok.span().end() <= block_span.end()
                    })
                }) {
                    continue;
                }
                let Some(val_text) = text.get(val_node.span().start()..val_node.span().end())
                else {
                    continue;
                };
                let edit_range = span_range(sources, block_span)?;
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(edit_range, format!("= {}", val_text.trim())),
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
                if matches!(expr_node.payload(), Expression::Error) {
                    continue;
                }
                if lexed.as_ref().is_some_and(|l| {
                    l.lexemes().iter().any(|tok| {
                        matches!(
                            tok.kind(),
                            LexemeKind::Trivia(TriviaKind::LineComment | TriviaKind::BlockComment)
                        ) && tok.span().start() >= equals_span.start()
                            && tok.span().end() <= expr_node.span().start()
                    })
                }) {
                    continue;
                }
                let Some(expr_text) = text.get(expr_node.span().start()..expr_node.span().end())
                else {
                    continue;
                };
                let is_unit = typed
                    .type_ref_type(UnitTypeRefId::new(source_unit, *type_ref))
                    .is_some_and(|ty| {
                        matches!(
                            typed.types().get(ty),
                            Some(UnitTypeKind::Builtin(BuiltinType::Unit))
                        )
                    });
                let fn_indent = line_indent_at(text, item_node.span().start());
                let trimmed = expr_text.trim();
                let body_line =
                    if is_unit || matches!(expr_node.payload(), Expression::Return { .. }) {
                        trimmed.to_owned()
                    } else {
                        format!("return {trimmed}")
                    };
                let replacement = format!("{{{nl}{fn_indent}    {body_line}{nl}{fn_indent}}}");
                let edit_range = Range::new(
                    utf16_position(sources, source_id, equals_span.start())?,
                    utf16_position(sources, source_id, expr_node.span().end())?,
                );
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(edit_range, replacement),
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

fn line_indent_at(text: &str, offset: usize) -> &str {
    let clamped = offset.min(text.len());
    let line_start = text[..clamped].rfind('\n').map_or(0, |idx| idx + 1);
    let tail = &text[line_start..];
    let indent_len = tail
        .bytes()
        .take_while(|b| *b == b' ' || *b == b'\t')
        .count();
    &tail[..indent_len]
}
