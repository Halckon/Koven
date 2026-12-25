//! SPEC-0392 §918: 类型守卫后缀补全（`.if` / `.not` / `.return` / `.val` / `.var`）。

use std::collections::BTreeMap;

use lang_frontend::{
    lexer::{Keyword, Lexeme, LexemeKind, Symbol, TokenKind},
    name_resolution::SourceUnitId,
    parser::{Expression, FunctionForm, Item, ParsedFile},
    source::{SourceId, SourceMap},
    type_checking::{BuiltinType, CompilationUnitTypes, UnitTypeId, UnitTypeKind, UnitTypeRefId},
};
use lsp_types::{
    CompletionItem, CompletionItemKind, CompletionTextEdit, InsertTextFormat, Range, TextEdit,
};

use super::matches_prefix;
use crate::{position_adapter::utf16_position, scope_query::find_receiver_expression_start};

/// 为值表达式接收者补充类型守卫后缀补全（不覆盖已有成员名，跳过 `?.`）。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_postfix_completions(
    typed: &CompilationUnitTypes,
    sources: &SourceMap,
    parsed_file: Option<&ParsedFile>,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    tokens_before_dot: &[Lexeme],
    receiver_tokens: &[Lexeme],
    dot_symbol: Symbol,
    receiver_ty: UnitTypeId,
    cursor_offset: usize,
    prefix_lower: &str,
    snippet_support: bool,
    items: &mut BTreeMap<String, CompletionItem>,
) {
    if dot_symbol != Symbol::Dot {
        return;
    }
    let Some(recv_last) = receiver_tokens.last() else {
        return;
    };
    let expr_start =
        find_receiver_expression_start(receiver_tokens).unwrap_or_else(|| recv_last.span().start());
    let expr_end = recv_last.span().end();
    if expr_start >= expr_end || expr_end > cursor_offset || cursor_offset > text.len() {
        return;
    }
    let expr_text = text[expr_start..expr_end].trim();
    if expr_text.is_empty() {
        return;
    }
    let (Ok(start_pos), Ok(end_pos)) = (
        utf16_position(sources, source_id, expr_start),
        utf16_position(sources, source_id, cursor_offset),
    ) else {
        return;
    };
    let replace_range = Range::new(start_pos, end_pos);

    let is_boolean = matches!(
        typed.types().get(receiver_ty),
        Some(UnitTypeKind::Builtin(BuiltinType::Boolean))
    );
    let is_value_type = !matches!(
        typed.types().get(receiver_ty),
        None | Some(
            UnitTypeKind::Error
                | UnitTypeKind::Deferred(_)
                | UnitTypeKind::Builtin(BuiltinType::Unit | BuiltinType::Nothing)
        )
    );
    let stmt_start = is_statement_start(text, tokens_before_dot, expr_start);
    let can_return_value = is_value_type
        && enclosing_function_returns_value(parsed_file, typed, source_unit, expr_start);
    let indent = line_indent_at(text, expr_start);

    // 1. `.not` — Boolean receiver in any expression or statement position, preserving precedence.
    if is_boolean && matches_prefix("not", prefix_lower) {
        let negated = if needs_parens_for_not(receiver_tokens, expr_start) {
            format!("!({expr_text})")
        } else {
            format!("!{expr_text}")
        };
        insert_postfix_item(
            items,
            "not",
            format!("postfix: {negated}"),
            format!("{expr_text}.not"),
            TextEdit::new(replace_range, negated),
            false,
        );
    }

    if !stmt_start {
        return;
    }

    let inserted_text = if snippet_support {
        escape_snippet_text(expr_text)
    } else {
        expr_text.to_owned()
    };

    // 2. `.if` — Boolean receiver at statement start.
    if is_boolean && matches_prefix("if", prefix_lower) {
        let body = if snippet_support {
            format!("if ({inserted_text}) {{\n{indent}    $0\n{indent}}}")
        } else {
            format!("if ({expr_text}) {{\n{indent}    \n{indent}}}")
        };
        insert_postfix_item(
            items,
            "if",
            format!("postfix: if ({expr_text}) {{ ... }}"),
            format!("{expr_text}.if"),
            TextEdit::new(replace_range, body),
            snippet_support,
        );
    }

    // 3. `.return` — Statement start inside a non-Unit function body.
    if can_return_value && matches_prefix("return", prefix_lower) {
        let replacement = format!("return {expr_text}");
        insert_postfix_item(
            items,
            "return",
            format!("postfix: {replacement}"),
            format!("{expr_text}.return"),
            TextEdit::new(replace_range, replacement),
            false,
        );
    }

    // 4. `.val` / `.var` — Statement start binding for value expressions.
    if is_value_type && matches_prefix("val", prefix_lower) {
        let replacement = if snippet_support {
            format!("val ${{1:value}} = {inserted_text}")
        } else {
            format!("val value = {expr_text}")
        };
        insert_postfix_item(
            items,
            "val",
            format!("postfix: val value = {expr_text}"),
            format!("{expr_text}.val"),
            TextEdit::new(replace_range, replacement),
            snippet_support,
        );
    }
    if is_value_type && matches_prefix("var", prefix_lower) {
        let replacement = if snippet_support {
            format!("var ${{1:value}} = {inserted_text}")
        } else {
            format!("var value = {expr_text}")
        };
        insert_postfix_item(
            items,
            "var",
            format!("postfix: var value = {expr_text}"),
            format!("{expr_text}.var"),
            TextEdit::new(replace_range, replacement),
            snippet_support,
        );
    }
}

/// 转义 snippet 语法字符，使源码片段按原文插入。
fn escape_snippet_text(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        if matches!(ch, '\\' | '$' | '}') {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}

fn insert_postfix_item(
    items: &mut BTreeMap<String, CompletionItem>,
    label: &str,
    detail: String,
    filter_text: String,
    edit: TextEdit,
    is_snippet: bool,
) {
    items
        .entry(label.to_owned())
        .or_insert_with(|| CompletionItem {
            label: label.to_owned(),
            kind: Some(CompletionItemKind::SNIPPET),
            detail: Some(detail),
            filter_text: Some(filter_text),
            text_edit: Some(CompletionTextEdit::Edit(edit)),
            insert_text_format: Some(if is_snippet {
                InsertTextFormat::SNIPPET
            } else {
                InsertTextFormat::PLAIN_TEXT
            }),
            sort_text: Some(format!("9_postfix_{label}")),
            ..CompletionItem::default()
        });
}

fn is_statement_start(text: &str, tokens_before_dot: &[Lexeme], expr_start: usize) -> bool {
    let prev = tokens_before_dot
        .iter()
        .rev()
        .find(|t| t.span().end() <= expr_start);
    let Some(prev) = prev else {
        return true;
    };
    if matches!(
        prev.kind(),
        LexemeKind::Token(TokenKind::Symbol(
            Symbol::LeftBrace | Symbol::RightBrace | Symbol::Semicolon
        ))
    ) {
        return true;
    }
    let between = &text[prev.span().end()..expr_start];
    if !between.contains('\n') {
        return false;
    }
    !matches!(
        prev.kind(),
        LexemeKind::Token(TokenKind::Symbol(
            Symbol::Equal
                | Symbol::Plus
                | Symbol::Minus
                | Symbol::Star
                | Symbol::Slash
                | Symbol::Percent
                | Symbol::AndAnd
                | Symbol::OrOr
                | Symbol::EqualEqual
                | Symbol::BangEqual
                | Symbol::Less
                | Symbol::LessEqual
                | Symbol::Greater
                | Symbol::GreaterEqual
                | Symbol::LeftParen
                | Symbol::LeftBracket
                | Symbol::Comma
                | Symbol::Dot
                | Symbol::QuestionDot
                | Symbol::QuestionColon
                | Symbol::Arrow
                | Symbol::Colon
                | Symbol::Bang
                | Symbol::PlusEqual
                | Symbol::MinusEqual
                | Symbol::StarEqual
                | Symbol::SlashEqual
                | Symbol::PercentEqual
        )) | LexemeKind::Token(TokenKind::Keyword(
            Keyword::Return
                | Keyword::Val
                | Keyword::Var
                | Keyword::If
                | Keyword::While
                | Keyword::When
                | Keyword::In
                | Keyword::Is
                | Keyword::As
        ))
    )
}

fn enclosing_function_returns_value(
    parsed_file: Option<&ParsedFile>,
    typed: &CompilationUnitTypes,
    source_unit: SourceUnitId,
    offset: usize,
) -> bool {
    let Some(parsed) = parsed_file else {
        return false;
    };
    let innermost_item = parsed
        .ast()
        .items()
        .iter()
        .filter(|(_, node)| {
            matches!(node.payload(), Item::Function { .. } | Item::Deinit { .. })
                && node.span().start() <= offset
                && offset <= node.span().end()
        })
        .min_by_key(|(_, node)| node.span().len())
        .map(|(_, node)| node);
    let Some(item_node) = innermost_item else {
        return false;
    };
    // Reject if an inner lambda sits inside the enclosing function around `offset`.
    let inside_inner_lambda = parsed.ast().expressions().iter().any(|(_, expr)| {
        matches!(expr.payload(), Expression::Lambda { .. })
            && expr.span().start() >= item_node.span().start()
            && expr.span().end() <= item_node.span().end()
            && expr.span().start() <= offset
            && offset <= expr.span().end()
    });
    if inside_inner_lambda {
        return false;
    }
    let Item::Function { form, .. } = item_node.payload() else {
        return false;
    };
    let FunctionForm::Explicit { type_ref, .. } = form else {
        return false;
    };
    typed
        .signatures()
        .type_ref_type(UnitTypeRefId::new(source_unit, *type_ref))
        .is_some_and(|ret_ty| {
            !matches!(
                typed.types().get(ret_ty),
                None | Some(UnitTypeKind::Error | UnitTypeKind::Builtin(BuiltinType::Unit))
            )
        })
}

fn line_indent_at(text: &str, offset: usize) -> &str {
    let line_start = text[..offset].rfind('\n').map_or(0, |i| i + 1);
    let line_prefix = &text[line_start..offset];
    let ws_len = line_prefix
        .bytes()
        .take_while(|b| *b == b' ' || *b == b'\t')
        .count();
    &line_prefix[..ws_len]
}

fn needs_parens_for_not(receiver_tokens: &[Lexeme], expr_start: usize) -> bool {
    let slice: Vec<Lexeme> = receiver_tokens
        .iter()
        .copied()
        .filter(|t| t.span().start() >= expr_start)
        .collect();
    if slice.is_empty() {
        return false;
    }
    let mut depth = 0usize;
    for tok in &slice {
        match tok.kind() {
            LexemeKind::Token(TokenKind::Symbol(
                Symbol::LeftParen | Symbol::LeftBracket | Symbol::LeftBrace,
            )) => depth += 1,
            LexemeKind::Token(TokenKind::Symbol(
                Symbol::RightParen | Symbol::RightBracket | Symbol::RightBrace,
            )) => depth = depth.saturating_sub(1),
            LexemeKind::Token(TokenKind::Symbol(
                Symbol::AndAnd
                | Symbol::OrOr
                | Symbol::EqualEqual
                | Symbol::BangEqual
                | Symbol::Less
                | Symbol::LessEqual
                | Symbol::Greater
                | Symbol::GreaterEqual
                | Symbol::QuestionColon
                | Symbol::Plus
                | Symbol::Minus
                | Symbol::Star
                | Symbol::Slash
                | Symbol::Percent
                | Symbol::BangIn
                | Symbol::BangIs
                | Symbol::AsQuestion,
            ))
            | LexemeKind::Token(TokenKind::Keyword(
                Keyword::In | Keyword::Is | Keyword::As | Keyword::If | Keyword::When,
            )) if depth == 0 => return true,
            _ => {}
        }
    }
    false
}
