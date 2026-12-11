//! `textDocument/selectionRange`（智能扩展选区）实现：按 AST 层级由内向外构建严格嵌套的选区链。

use lang_frontend::{
    lexer::{LexemeKind, lex},
    parser::{Expression, ParsedFile},
    source::{SourceId, Span},
};
use lsp_types::{Position, Range, SelectionRange};

use crate::{
    position_adapter::{PositionMappingError, byte_offset, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

/// 为一组光标位置分别生成由内向外严格嵌套的 `SelectionRange` 链表。
pub(crate) fn selection_ranges(
    snapshot: &UnitAnalysisSnapshot,
    source_id: SourceId,
    positions: &[Position],
) -> Result<Vec<SelectionRange>, PositionMappingError> {
    let sources = snapshot.name_snapshot().sources();
    let Ok(text) = sources.source_text(source_id) else {
        return Ok(Vec::new());
    };
    let parsed_file = snapshot
        .name_snapshot()
        .parsed_files()
        .iter()
        .find(|p| p.source_id() == source_id);
    let tokens: Vec<Span> = lex(sources, source_id)
        .map(|lexed| {
            lexed
                .lexemes()
                .iter()
                .filter(|tok| !matches!(tok.kind(), LexemeKind::Trivia(_) | LexemeKind::Eof))
                .map(|tok| tok.span())
                .filter(|span| !span.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let mut out = Vec::with_capacity(positions.len());
    for &position in positions {
        let Some(offset) = byte_offset(sources, source_id, position)? else {
            out.push(SelectionRange {
                range: Range::new(position, position),
                parent: None,
            });
            continue;
        };
        let chain = collect_nested_spans(parsed_file, &tokens, text.len(), offset);
        let mut current: Option<SelectionRange> = None;
        for (start, end) in chain.into_iter().rev() {
            let range = Range::new(
                utf16_position(sources, source_id, start)?,
                utf16_position(sources, source_id, end)?,
            );
            current = Some(SelectionRange {
                range,
                parent: current.map(Box::new),
            });
        }
        out.push(current.unwrap_or_else(|| SelectionRange {
            range: Range::new(position, position),
            parent: None,
        }));
    }
    Ok(out)
}

fn collect_nested_spans(
    parsed_file: Option<&ParsedFile>,
    tokens: &[Span],
    text_len: usize,
    offset: usize,
) -> Vec<(usize, usize)> {
    let mut candidates: Vec<(usize, usize)> = Vec::new();

    // 1. Prefer the token strictly covering `offset` (`start <= offset < end`);
    //    when present, anchor AST containment to that token so a left-adjacent token/AST
    //    ending at `offset` (e.g., `a` at `a|+b`) cannot hijack the innermost selection.
    let strict_tok = tokens
        .iter()
        .copied()
        .find(|s| s.start() <= offset && offset < s.end());
    let anchor_tok = strict_tok.or_else(|| {
        tokens
            .iter()
            .copied()
            .find(|s| s.start() <= offset && offset <= s.end())
    });

    let mut push_span = |span: Span| {
        if span.is_empty() {
            return;
        }
        let covers = match strict_tok {
            Some(tok) => span.start() <= tok.start() && tok.end() <= span.end(),
            None => span.start() <= offset && offset <= span.end(),
        };
        if covers {
            candidates.push((span.start(), span.end()));
        }
    };

    if let Some(tok) = anchor_tok {
        push_span(tok);
    }

    // 2. Collect all AST node spans containing `offset`.
    if let Some(parsed) = parsed_file {
        if let Some(pkg) = parsed.package() {
            push_span(pkg.span);
        }
        for imp in parsed.imports() {
            push_span(imp.span);
        }
        for (_, node) in parsed.ast().expressions().iter() {
            match node.payload() {
                Expression::Member { name_span, .. }
                | Expression::SuperMember { name_span, .. } => {
                    push_span(*name_span);
                }
                _ => {}
            }
            push_span(node.span());
        }
        for (_, node) in parsed.ast().statements().iter() {
            push_span(node.span());
        }
        for (_, node) in parsed.ast().type_refs().iter() {
            push_span(node.span());
        }
        for (_, node) in parsed.ast().items().iter() {
            push_span(node.span());
        }
    }

    // 3. Full document root span.
    if text_len > 0 {
        candidates.push((0, text_len));
    }

    // Sort from narrowest to widest and retain a strictly monotonic enclosing chain.
    candidates.sort_by_key(|&(start, end)| (end.saturating_sub(start), start));
    candidates.dedup();

    let mut chain: Vec<(usize, usize)> = Vec::new();
    for span in candidates {
        match chain.last().copied() {
            None => chain.push(span),
            Some(prev) => {
                if span.0 <= prev.0 && prev.1 <= span.1 && span != prev {
                    chain.push(span);
                }
            }
        }
    }
    chain
}
