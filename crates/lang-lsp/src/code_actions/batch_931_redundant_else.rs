//! SPEC-0392 §931: 语义安全的 `Remove redundant 'else'`（`then` 必然退出时展平 `else`）。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::StatementId,
    lexer::{Lexeme, LexemeKind, TokenKind, TriviaKind, lex},
    name_resolution::SourceUnitId,
    parser::{Expression, Item, NameMarker, ParsedFile, Statement},
    source::{SourceId, SourceMap, Span},
    type_checking::{BuiltinType, CompilationUnitTypes, UnitExpressionId, UnitTypeKind},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{build_single_file_edit, ranges_overlap};
use crate::position_adapter::{PositionMappingError, utf16_position};

/// 为语句位置上 `then` 必然退出的 `if (...) { ... } else ...` 提供 `Remove redundant 'else'`。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_remove_redundant_else_actions(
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
    let lexemes: &[Lexeme] = lexed.as_ref().map_or(&[], |l| l.lexemes());
    let mut emitted_spans: BTreeSet<(usize, usize)> = BTreeSet::new();

    for (_, container) in parsed.ast().statements().iter() {
        let Statement::Block { elements } = container.payload() else {
            continue;
        };
        for (elem_idx, &elem_id) in elements.iter().enumerate() {
            let Ok(elem_node) = parsed.ast().statements().get(elem_id) else {
                continue;
            };
            let Statement::Expression { expression: if_id } = elem_node.payload() else {
                continue;
            };
            let Ok(if_node) = parsed.ast().expressions().get(*if_id) else {
                continue;
            };
            let Expression::If {
                then_branch,
                else_span: Some(else_span),
                else_branch: Some(else_stmt_id),
                ..
            } = if_node.payload()
            else {
                continue;
            };
            let if_span = if_node.span();
            // Reject inner `else if` attached to an outer `if` (AST-based).
            if is_else_branch_of_outer_if(parsed, elem_id) {
                continue;
            }
            let Ok(then_node) = parsed.ast().statements().get(*then_branch) else {
                continue;
            };
            let Ok(else_node) = parsed.ast().statements().get(*else_stmt_id) else {
                continue;
            };
            let Some(else_text) = text.get(else_node.span().start()..else_node.span().end()) else {
                continue;
            };
            let else_is_if = is_if_statement(parsed, *else_stmt_id);
            let else_is_block = matches!(
                else_node.payload(),
                Statement::Block { .. } | Statement::ControlBody { .. }
            ) && else_text.starts_with('{')
                && else_text.ends_with('}');

            // For `else if (...)`, restrict trigger range to `if .. else if` header so placing
            // the cursor deeper inside the nested `else if`'s own `else` does not fire the outer `if`.
            let trigger_end = if else_is_if {
                (else_node.span().start() + 2).max(else_span.end())
            } else {
                if_span.end()
            };
            let trigger_range = Range::new(
                utf16_position(sources, source_id, if_span.start())?,
                utf16_position(sources, source_id, trigger_end)?,
            );
            if !ranges_overlap(trigger_range, requested_range) {
                continue;
            }
            if !definitely_exits(parsed, typed, source_unit, *then_branch) {
                continue;
            }
            // Comment-preservation guard: never silently drop comments between `then` and `else` body.
            if slice_contains_comment(lexemes, then_node.span().end(), else_node.span().start()) {
                continue;
            }

            let if_indent = line_indent_at(text, if_span.start());

            let ((rep_start, rep_end), replacement) = if else_is_if {
                // `else if (...) ...` -> keep standalone `if (...) ...` on the next line.
                (
                    (then_node.span().end(), else_node.span().start()),
                    format!("{nl}{if_indent}"),
                )
            } else if else_is_block {
                // Scope-collision and shadowing soundness guard: ensure unwrapping `{ ... }` does
                // not collide with enclosing locals/parameters or shadow names used in trailing statements.
                let else_locals = direct_declared_names(parsed, *else_stmt_id, text);
                if !else_locals.is_empty() {
                    let enclosing_locals =
                        block_declared_names_except(parsed, elements, elem_id, text);
                    let enclosing_params = enclosing_callable_param_names(parsed, if_span, text);
                    let trailing_idents = trailing_statement_identifiers(
                        parsed,
                        lexemes,
                        &elements[elem_idx + 1..],
                        text,
                    );
                    if else_locals.iter().any(|n| {
                        enclosing_locals.contains(n)
                            || enclosing_params.contains(n)
                            || trailing_idents.contains(n)
                    }) {
                        continue;
                    }
                }
                let has_trailing = !elements[elem_idx + 1..].is_empty();
                let else_exits = definitely_exits(parsed, typed, source_unit, *else_stmt_id);
                if !else_locals.is_empty() && has_trailing && !else_exits {
                    // Preserve independent lexical scope via `block { ... }` so `else`-local
                    // `deinit` resources still drop before trailing statements execute.
                    let rep = format!("{nl}{if_indent}block {else_text}");
                    ((then_node.span().end(), else_node.span().end()), rep)
                } else {
                    let inner = &else_text[1..else_text.len() - 1];
                    let promoted = reindent_block_inner(inner, if_indent, nl);
                    let rep = if promoted.is_empty() {
                        String::new()
                    } else {
                        format!("{nl}{promoted}")
                    };
                    ((then_node.span().end(), else_node.span().end()), rep)
                }
            } else {
                continue;
            };

            if !emitted_spans.insert((if_span.start(), if_span.end())) {
                continue;
            }
            let edit_range = Range::new(
                utf16_position(sources, source_id, rep_start)?,
                utf16_position(sources, source_id, rep_end)?,
            );
            let edit = build_single_file_edit(
                uri,
                doc_version,
                TextEdit::new(edit_range, replacement),
                supports_document_changes,
            );
            actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                title: "Remove redundant 'else'".to_owned(),
                kind: Some(CodeActionKind::REFACTOR_REWRITE),
                edit: Some(edit),
                ..CodeAction::default()
            }));
        }
    }
    Ok(())
}

fn is_else_branch_of_outer_if(parsed: &ParsedFile, stmt_id: StatementId) -> bool {
    parsed.ast().expressions().iter().any(|(_, expr)| {
        matches!(
            expr.payload(),
            Expression::If {
                else_branch: Some(else_id),
                ..
            } if *else_id == stmt_id
        )
    })
}

fn is_if_statement(parsed: &ParsedFile, stmt_id: StatementId) -> bool {
    let Ok(node) = parsed.ast().statements().get(stmt_id) else {
        return false;
    };
    let Statement::Expression { expression } = node.payload() else {
        return false;
    };
    parsed
        .ast()
        .expressions()
        .get(*expression)
        .is_ok_and(|expr| matches!(expr.payload(), Expression::If { .. }))
}

fn slice_contains_comment(lexemes: &[Lexeme], start: usize, end: usize) -> bool {
    lexemes.iter().any(|lexeme| {
        lexeme.span().start() >= start
            && lexeme.span().end() <= end
            && matches!(
                lexeme.kind(),
                LexemeKind::Trivia(TriviaKind::LineComment | TriviaKind::BlockComment)
            )
    })
}

fn enclosing_callable_param_names(parsed: &ParsedFile, span: Span, text: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for (_, item_node) in parsed.ast().items().iter() {
        if item_node.span().start() <= span.start()
            && span.end() <= item_node.span().end()
            && let Item::Function { parameters, .. } = item_node.payload()
        {
            for param in parameters {
                if let NameMarker::Present(nspan) = param.name
                    && let Some(n) = text.get(nspan.start()..nspan.end())
                {
                    names.insert(n.to_owned());
                }
            }
        }
    }
    for (_, expr_node) in parsed.ast().expressions().iter() {
        if expr_node.span().start() <= span.start()
            && span.end() <= expr_node.span().end()
            && let Expression::Lambda { parameters, .. } = expr_node.payload()
        {
            for nspan in parameters {
                if let Some(n) = text.get(nspan.start()..nspan.end()) {
                    names.insert(n.to_owned());
                }
            }
        }
    }
    names
}

fn trailing_statement_identifiers(
    parsed: &ParsedFile,
    lexemes: &[Lexeme],
    trailing: &[StatementId],
    text: &str,
) -> BTreeSet<String> {
    let mut idents = BTreeSet::new();
    for &stmt_id in trailing {
        let Ok(stmt_node) = parsed.ast().statements().get(stmt_id) else {
            continue;
        };
        let sp = stmt_node.span();
        for lexeme in lexemes {
            let lsp = lexeme.span();
            if lsp.start() >= sp.start()
                && lsp.end() <= sp.end()
                && matches!(lexeme.kind(), LexemeKind::Token(TokenKind::Identifier))
                && let Some(ident) = text.get(lsp.start()..lsp.end())
            {
                idents.insert(ident.to_owned());
            }
        }
    }
    idents
}

fn definitely_exits(
    parsed: &ParsedFile,
    typed: &CompilationUnitTypes,
    source_unit: SourceUnitId,
    stmt_id: StatementId,
) -> bool {
    let Ok(node) = parsed.ast().statements().get(stmt_id) else {
        return false;
    };
    match node.payload() {
        Statement::Block { elements } | Statement::ControlBody { elements } => elements
            .last()
            .is_some_and(|last| definitely_exits(parsed, typed, source_unit, *last)),
        Statement::Expression { expression } => {
            let Ok(expr) = parsed.ast().expressions().get(*expression) else {
                return false;
            };
            match expr.payload() {
                Expression::Return { .. }
                | Expression::Break { .. }
                | Expression::Continue { .. } => true,
                Expression::If {
                    then_branch,
                    else_branch: Some(else_branch),
                    ..
                } => {
                    definitely_exits(parsed, typed, source_unit, *then_branch)
                        && definitely_exits(parsed, typed, source_unit, *else_branch)
                }
                _ => typed
                    .expression_type(UnitExpressionId::new(source_unit, *expression))
                    .is_some_and(|ty| {
                        matches!(
                            typed.types().get(ty),
                            Some(UnitTypeKind::Builtin(BuiltinType::Nothing))
                        )
                    }),
            }
        }
        _ => false,
    }
}

fn direct_declared_names(
    parsed: &ParsedFile,
    stmt_id: StatementId,
    text: &str,
) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let Ok(node) = parsed.ast().statements().get(stmt_id) else {
        return names;
    };
    let elements = match node.payload() {
        Statement::Block { elements } | Statement::ControlBody { elements } => elements.as_slice(),
        _ => return names,
    };
    for &elem in elements {
        collect_stmt_decl_names(parsed, elem, text, &mut names);
    }
    names
}

fn block_declared_names_except(
    parsed: &ParsedFile,
    elements: &[StatementId],
    skip: StatementId,
    text: &str,
) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for &elem in elements {
        if elem != skip {
            collect_stmt_decl_names(parsed, elem, text, &mut names);
        }
    }
    names
}

fn collect_stmt_decl_names(
    parsed: &ParsedFile,
    stmt_id: StatementId,
    text: &str,
    out: &mut BTreeSet<String>,
) {
    let Ok(node) = parsed.ast().statements().get(stmt_id) else {
        return;
    };
    match node.payload() {
        Statement::LocalVariable { declaration } => {
            if let Ok(item) = parsed.ast().items().get(*declaration)
                && let Item::Variable {
                    name: NameMarker::Present(span),
                    ..
                } = item.payload()
                && let Some(n) = text.get(span.start()..span.end())
            {
                out.insert(n.to_owned());
            }
        }
        Statement::LocalDestructuring { bindings, .. } => {
            for b in bindings {
                if let NameMarker::Present(span) = b
                    && let Some(n) = text.get(span.start()..span.end())
                {
                    out.insert(n.to_owned());
                }
            }
        }
        _ => {}
    }
}

fn reindent_block_inner(inner: &str, target_indent: &str, nl: &str) -> String {
    let mut lines: Vec<&str> = inner.lines().collect();
    while lines.first().is_some_and(|l| l.trim().is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    if lines.is_empty() {
        return String::new();
    }
    let min_indent = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.bytes().take_while(|b| *b == b' ' || *b == b'\t').count())
        .min()
        .unwrap_or(0);
    lines
        .into_iter()
        .map(|l| {
            if l.trim().is_empty() {
                String::new()
            } else {
                format!("{target_indent}{}", &l[min_indent..])
            }
        })
        .collect::<Vec<_>>()
        .join(nl)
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
