//! SPEC-0392 §919: 控制流关键字（`return`/`break`/`continue`）与数值/字符字面量富悬停。

use lang_frontend::{
    lexer::{
        FloatLiteralSuffix, IntegerLiteralSuffix, Keyword, LexemeKind, Symbol, TokenKind, lex,
    },
    name_resolution::SourceUnitId,
    parser::{Expression, Item, ParsedFile, Statement},
    source::Span,
    type_checking::{CompilationUnitTypes, UnitExpressionId},
};
use lsp_types::{Hover, HoverContents, MarkupContent, MarkupKind};

use crate::{
    ide_features::{extract_declaration_header, format_unit_type},
    position_adapter::{PositionMappingError, span_range},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

/// 当悬停位置既非符号引用也非内置成员时，为控制流关键字与数值/字符字面量提供富悬停说明。
pub(super) fn keyword_or_literal_hover_at(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    offset: usize,
) -> Result<Option<Hover>, PositionMappingError> {
    let sources = snapshot.name_snapshot().sources();
    let names = snapshot.name_snapshot().names();
    let Some(source_id) = names
        .index()
        .source_units()
        .iter()
        .find(|u| u.id() == source_unit)
        .map(|u| u.source_id())
    else {
        return Ok(None);
    };
    let Ok(text) = sources.source_text(source_id) else {
        return Ok(None);
    };
    let Ok(lexed) = lex(sources, source_id) else {
        return Ok(None);
    };
    let Some(tok) = lexed.lexemes().iter().find(|l| {
        !matches!(l.kind(), LexemeKind::Trivia(_) | LexemeKind::Eof)
            && l.span().start() <= offset
            && offset < l.span().end()
    }) else {
        return Ok(None);
    };
    let parsed_file = snapshot
        .name_snapshot()
        .parsed_files()
        .iter()
        .find(|p| p.source_id() == source_id);
    if let Some(parsed) = parsed_file
        && let Some(hover) =
            super::construct_hover::construct_hover_at(snapshot, source_unit, parsed, text, offset)?
    {
        return Ok(Some(hover));
    }
    let typed = snapshot.typed();

    let markdown = match tok.kind() {
        LexemeKind::Token(TokenKind::Keyword(Keyword::Return)) => {
            return_keyword_markdown(parsed_file, text, tok.span())
        }
        LexemeKind::Token(TokenKind::Keyword(Keyword::Break)) => {
            loop_keyword_markdown(parsed_file, text, tok.span(), "Exits enclosing loop")
        }
        LexemeKind::Token(TokenKind::Keyword(Keyword::Continue)) => loop_keyword_markdown(
            parsed_file,
            text,
            tok.span(),
            "Continues next iteration of enclosing loop",
        ),
        LexemeKind::Token(TokenKind::IntegerLiteral(suffix)) => integer_literal_markdown(
            parsed_file,
            typed,
            names,
            source_unit,
            text,
            tok.span(),
            suffix,
        ),
        LexemeKind::Token(TokenKind::FloatLiteral(suffix)) => float_literal_markdown(
            parsed_file,
            typed,
            names,
            source_unit,
            text,
            tok.span(),
            suffix,
        ),
        LexemeKind::Token(TokenKind::CharLiteral) => char_literal_markdown(text, tok.span()),
        _ => None,
    };

    let Some(value) = markdown else {
        return Ok(None);
    };
    let range = span_range(sources, tok.span())?;
    Ok(Some(Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value,
        }),
        range: Some(range),
    }))
}

fn return_keyword_markdown(
    parsed_file: Option<&ParsedFile>,
    text: &str,
    tok_span: Span,
) -> Option<String> {
    let parsed = parsed_file?;
    let enclosing_item = parsed
        .ast()
        .items()
        .iter()
        .filter(|(_, node)| {
            matches!(node.payload(), Item::Function { .. } | Item::Deinit { .. })
                && span_contains(node.span(), tok_span)
        })
        .min_by_key(|(_, node)| node.span().len());

    let enclosing_lambda = parsed
        .ast()
        .expressions()
        .iter()
        .filter(|(_, node)| {
            matches!(node.payload(), Expression::Lambda { .. })
                && span_contains(node.span(), tok_span)
        })
        .min_by_key(|(_, node)| node.span().len());

    if let Some((_, lam)) = enclosing_lambda
        && enclosing_item.is_none_or(|(_, item)| lam.span().len() < item.span().len())
    {
        return Some("```koven\nlambda\n```\n\nReturns from enclosing lambda.".to_owned());
    }

    let (_, item) = enclosing_item?;
    let header = extract_declaration_header(text, Some(item.span()), item.span().start());
    if header.is_empty() {
        return None;
    }
    Some(format!(
        "```koven\n{header}\n```\n\nReturns from enclosing function."
    ))
}

fn loop_keyword_markdown(
    parsed_file: Option<&ParsedFile>,
    text: &str,
    tok_span: Span,
    note: &str,
) -> Option<String> {
    let parsed = parsed_file?;
    let enclosing_loop = parsed
        .ast()
        .statements()
        .iter()
        .filter(|(_, node)| {
            matches!(
                node.payload(),
                Statement::While { .. } | Statement::For { .. } | Statement::Loop { .. }
            ) && span_contains(node.span(), tok_span)
        })
        .min_by_key(|(_, node)| node.span().len())?;

    let loop_span = enclosing_loop.1.span();
    // Ensure no nested callable/lambda boundary sits between the loop and `break`/`continue`.
    let blocked_by_callable = parsed.ast().items().iter().any(|(_, node)| {
        matches!(node.payload(), Item::Function { .. } | Item::Deinit { .. })
            && span_contains(loop_span, node.span())
            && span_contains(node.span(), tok_span)
    }) || parsed.ast().expressions().iter().any(|(_, node)| {
        matches!(node.payload(), Expression::Lambda { .. })
            && span_contains(loop_span, node.span())
            && span_contains(node.span(), tok_span)
    });
    if blocked_by_callable {
        return None;
    }

    let header = extract_loop_header(text, loop_span)?;
    Some(format!("```koven\n{header}\n```\n\n{note}."))
}

fn extract_loop_header(text: &str, loop_span: Span) -> Option<String> {
    if loop_span.end() > text.len() || loop_span.start() >= loop_span.end() {
        return None;
    }
    let slice = &text[loop_span.start()..loop_span.end()];
    let mut map = lang_frontend::source::SourceMap::new();
    let sid = map.add_source("<loop-header>", slice).ok()?;
    let lexed = lex(&map, sid).ok()?;
    let mut paren = 0usize;
    let mut end = slice.len();
    for lexeme in lexed.lexemes() {
        match lexeme.kind() {
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftParen)) => paren += 1,
            LexemeKind::Token(TokenKind::Symbol(Symbol::RightParen)) => {
                paren = paren.saturating_sub(1);
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBrace)) if paren == 0 => {
                end = lexeme.span().start();
                break;
            }
            _ => {}
        }
    }
    let header = slice[..end].trim();
    (!header.is_empty()).then(|| header.to_owned())
}

fn integer_literal_markdown(
    parsed_file: Option<&ParsedFile>,
    typed: Option<&CompilationUnitTypes>,
    names: &lang_frontend::name_resolution::CompilationUnitNames,
    source_unit: SourceUnitId,
    text: &str,
    span: Span,
    suffix: IntegerLiteralSuffix,
) -> Option<String> {
    let raw = text.get(span.start()..span.end())?;
    let inferred = lookup_literal_expr_type(parsed_file, typed, names, source_unit, span);
    let ty = inferred.unwrap_or_else(|| match suffix {
        IntegerLiteralSuffix::None => "Int".to_owned(),
        IntegerLiteralSuffix::Long => "Long".to_owned(),
        IntegerLiteralSuffix::Unsigned => "UInt".to_owned(),
        IntegerLiteralSuffix::UnsignedLong => "ULong".to_owned(),
    });
    let digits = raw.trim_end_matches(['u', 'U', 'l', 'L']).replace('_', "");
    let value_line = digits
        .parse::<u128>()
        .ok()
        .map(|v| format!("\n\nDecimal: `{v}` | Hex: `0x{v:x}`"))
        .unwrap_or_default();
    Some(format!("```koven\n{raw}: {ty}\n```{value_line}"))
}

fn float_literal_markdown(
    parsed_file: Option<&ParsedFile>,
    typed: Option<&CompilationUnitTypes>,
    names: &lang_frontend::name_resolution::CompilationUnitNames,
    source_unit: SourceUnitId,
    text: &str,
    span: Span,
    suffix: FloatLiteralSuffix,
) -> Option<String> {
    let raw = text.get(span.start()..span.end())?;
    let inferred = lookup_literal_expr_type(parsed_file, typed, names, source_unit, span);
    let ty = inferred.unwrap_or_else(|| match suffix {
        FloatLiteralSuffix::None => "Double".to_owned(),
        FloatLiteralSuffix::Float => "Float".to_owned(),
    });
    Some(format!("```koven\n{raw}: {ty}\n```"))
}

fn char_literal_markdown(text: &str, span: Span) -> Option<String> {
    let raw = text.get(span.start()..span.end())?;
    let inner = raw.strip_prefix('\'')?.strip_suffix('\'')?;
    let decoded = decode_char_literal(inner);
    let unicode_line = decoded
        .map(|ch| format!("\n\nUnicode: `U+{:04X}`", ch as u32))
        .unwrap_or_default();
    Some(format!("```koven\n{raw}: Char\n```{unicode_line}"))
}

fn decode_char_literal(inner: &str) -> Option<char> {
    let mut chars = inner.chars();
    let first = chars.next()?;
    if first != '\\' {
        return chars.next().is_none().then_some(first);
    }
    match chars.next()? {
        'n' => Some('\n'),
        'r' => Some('\r'),
        't' => Some('\t'),
        '\\' => Some('\\'),
        '\'' => Some('\''),
        '"' => Some('"'),
        '0' => Some('\0'),
        'u' => {
            let rest: String = chars.collect();
            let hex = rest
                .strip_prefix('{')
                .and_then(|s| s.strip_suffix('}'))
                .unwrap_or(&rest);
            u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
        }
        _ => None,
    }
}

fn lookup_literal_expr_type(
    parsed_file: Option<&ParsedFile>,
    typed: Option<&CompilationUnitTypes>,
    names: &lang_frontend::name_resolution::CompilationUnitNames,
    source_unit: SourceUnitId,
    span: Span,
) -> Option<String> {
    let parsed = parsed_file?;
    let typed = typed?;
    let (expr_id, _) = parsed
        .ast()
        .expressions()
        .iter()
        .find(|(_, node)| node.span() == span)?;
    let ty_id = typed.expression_type(UnitExpressionId::new(source_unit, expr_id))?;
    format_unit_type(ty_id, typed, names)
}

fn span_contains(outer: Span, inner: Span) -> bool {
    outer.source_id() == inner.source_id()
        && outer.start() <= inner.start()
        && inner.end() <= outer.end()
}
