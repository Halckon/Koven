//! `textDocument/selectionRange` 智能扩选实现（按 AST 与词法层级由内向外构建严格嵌套选区链）。
//!
//! 在 token 边界处优先选择从光标起始或严格包含光标的 token（`start <= offset < end`），
//! 避免在 `a+b` 的 `+` 起始列错误回退到前一个 token `a`。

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
        return Ok(positions
            .iter()
            .map(|&p| SelectionRange {
                range: Range::new(p, p),
                parent: None,
            })
            .collect());
    };
    let parsed_file = snapshot
        .name_snapshot()
        .parsed_files()
        .iter()
        .find(|p| p.source_id() == source_id);

    // 1. Collect all non-trivia token byte spans.
    let token_spans: Vec<(usize, usize)> = lex(sources, source_id)
        .map(|lexed| {
            lexed
                .lexemes()
                .iter()
                .filter(|l| !matches!(l.kind(), LexemeKind::Trivia(_) | LexemeKind::Eof))
                .map(|l| (l.span().start(), l.span().end()))
                .filter(|&(s, e)| s < e && e <= text.len())
                .collect()
        })
        .unwrap_or_default();

    // 2. Collect all AST node byte spans + full document span.
    let mut ast_spans: Vec<(usize, usize)> = Vec::new();
    let mut push_span = |span: Span| {
        if span.source_id() == source_id && span.start() < span.end() && span.end() <= text.len() {
            ast_spans.push((span.start(), span.end()));
        }
    };
    if let Some(parsed) = parsed_file {
        if let Some(pkg) = parsed.package() {
            push_span(pkg.span);
        }
        for imp in parsed.imports() {
            push_span(imp.span);
        }
        for (_, node) in parsed.ast().items().iter() {
            push_span(node.span());
        }
        for (_, node) in parsed.ast().statements().iter() {
            push_span(node.span());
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
        for (_, node) in parsed.ast().type_refs().iter() {
            push_span(node.span());
        }
    }
    if !text.is_empty() {
        ast_spans.push((0, text.len()));
    }

    let mut out = Vec::with_capacity(positions.len());
    for &pos in positions {
        let Some(offset) = byte_offset(sources, source_id, pos)? else {
            out.push(SelectionRange {
                range: Range::new(pos, pos),
                parent: None,
            });
            continue;
        };
        let chain = collect_nested_spans(&token_spans, &ast_spans, offset);
        let mut parent: Option<Box<SelectionRange>> = None;
        for (start, end) in chain.into_iter().rev() {
            let range = Range::new(
                utf16_position(sources, source_id, start)?,
                utf16_position(sources, source_id, end)?,
            );
            parent = Some(Box::new(SelectionRange { range, parent }));
        }
        out.push(*parent.unwrap_or_else(|| {
            Box::new(SelectionRange {
                range: Range::new(pos, pos),
                parent: None,
            })
        }));
    }
    Ok(out)
}

fn collect_nested_spans(
    token_spans: &[(usize, usize)],
    ast_spans: &[(usize, usize)],
    offset: usize,
) -> Vec<(usize, usize)> {
    let interior_tok = token_spans
        .iter()
        .copied()
        .filter(|&(s, e)| s <= offset && offset < e)
        .min_by_key(|&(s, e)| e - s);

    let anchor = interior_tok.or_else(|| {
        token_spans
            .iter()
            .copied()
            .filter(|&(s, e)| s < offset && offset == e)
            .min_by_key(|&(s, e)| e - s)
    });

    let mut candidates: Vec<(usize, usize)> = Vec::new();
    if let Some(tok) = anchor {
        candidates.push(tok);
        for &(s, e) in ast_spans {
            if s <= tok.0 && tok.1 <= e {
                candidates.push((s, e));
            }
        }
    } else {
        let mut has_interior = false;
        for &(s, e) in ast_spans {
            if s <= offset && offset < e {
                has_interior = true;
                candidates.push((s, e));
            }
        }
        if !has_interior {
            for &(s, e) in ast_spans {
                if s <= offset && offset <= e {
                    candidates.push((s, e));
                }
            }
        }
    }

    if candidates.is_empty() {
        return Vec::new();
    }

    candidates.sort_by(|a, b| {
        (a.1 - a.0)
            .cmp(&(b.1 - b.0))
            .then_with(|| a.0.cmp(&b.0))
            .then_with(|| a.1.cmp(&b.1))
    });
    candidates.dedup();

    let mut chain: Vec<(usize, usize)> = Vec::new();
    for span in candidates {
        if let Some(&prev) = chain.last() {
            if span.0 <= prev.0 && prev.1 <= span.1 && span != prev {
                chain.push(span);
            }
        } else {
            chain.push(span);
        }
    }
    let _ = ParsedFile::ast;
    chain
}
