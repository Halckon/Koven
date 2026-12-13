//! 控制流出口与循环关键字的 `textDocument/documentHighlight`（SPEC-0392 §912）。
//!
//! - 光标位于 `return` 或 `fun`/`deinit` 关键字上时，按最近可调用边界（函数/析构函数/lambda）高亮同一出口作用域内的全部 `return` 及所属函数关键字，不跨嵌套 lambda/函数串扰。
//! - 光标位于 `break`/`continue` 或 `while`/`for`/`loop` 关键字上时，按最近循环边界（且不跨越可调用边界）高亮所属循环关键字与对应全部 `break`/`continue`，不跨内外层循环串扰。

use std::collections::BTreeSet;

use lang_frontend::{
    lexer::{Keyword, LexemeKind, TokenKind, lex},
    parser::{Expression, Item, NameMarker, ParsedFile, Statement},
    source::{SourceId, SourceMap, Span},
};
use lsp_types::{DocumentHighlight, DocumentHighlightKind};

use crate::position_adapter::{PositionMappingError, span_range};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CallableScope {
    span: Span,
    keyword_span: Option<Span>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LoopScope {
    span: Span,
    keyword_span: Span,
}

/// 若光标落在控制流出口或循环关键字上，返回同作用域成组高亮结果；否则返回空列表。
pub(super) fn control_flow_highlights(
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_id: SourceId,
    offset: usize,
) -> Result<Vec<DocumentHighlight>, PositionMappingError> {
    let callables = collect_callable_scopes(parsed, sources, source_id);
    let loops = collect_loop_scopes(parsed, source_id);

    // 1. Check return / fun / deinit trigger.
    let return_trigger = parsed.ast().expressions().iter().find_map(|(_, node)| {
        let Expression::Return { keyword_span, .. } = node.payload() else {
            return None;
        };
        (keyword_span.source_id() == source_id && span_contains_offset(*keyword_span, offset))
            .then_some(*keyword_span)
    });
    let callable_kw_trigger = callables.iter().enumerate().find_map(|(idx, c)| {
        c.keyword_span
            .filter(|kw| kw.source_id() == source_id && span_contains_offset(*kw, offset))
            .map(|_| idx)
    });

    if let Some(target_idx) = callable_kw_trigger
        .or_else(|| return_trigger.and_then(|kw| innermost_callable(&callables, kw.start())))
    {
        let mut spans = Vec::new();
        if let Some(kw) = callables[target_idx].keyword_span {
            spans.push(kw);
        }
        for (_, node) in parsed.ast().expressions().iter() {
            if let Expression::Return { keyword_span, .. } = node.payload()
                && keyword_span.source_id() == source_id
                && !keyword_span.is_empty()
                && innermost_callable(&callables, keyword_span.start()) == Some(target_idx)
            {
                spans.push(*keyword_span);
            }
        }
        return spans_to_highlights(sources, spans);
    }

    // 2. Check break / continue / loop-keyword trigger.
    let loop_exit_trigger = parsed.ast().expressions().iter().find_map(|(_, node)| {
        let keyword_span = match node.payload() {
            Expression::Break { keyword_span } | Expression::Continue { keyword_span } => {
                *keyword_span
            }
            _ => return None,
        };
        (keyword_span.source_id() == source_id && span_contains_offset(keyword_span, offset))
            .then_some(keyword_span)
    });
    let loop_kw_trigger = loops.iter().enumerate().find_map(|(idx, lp)| {
        (lp.keyword_span.source_id() == source_id && span_contains_offset(lp.keyword_span, offset))
            .then_some(idx)
    });

    if let Some(target_loop_idx) = loop_kw_trigger.or_else(|| {
        loop_exit_trigger.and_then(|kw| innermost_loop_in_callable(&loops, &callables, kw.start()))
    }) {
        let mut spans = vec![loops[target_loop_idx].keyword_span];
        for (_, node) in parsed.ast().expressions().iter() {
            let keyword_span = match node.payload() {
                Expression::Break { keyword_span } | Expression::Continue { keyword_span } => {
                    *keyword_span
                }
                _ => continue,
            };
            if keyword_span.source_id() == source_id
                && !keyword_span.is_empty()
                && innermost_loop_in_callable(&loops, &callables, keyword_span.start())
                    == Some(target_loop_idx)
            {
                spans.push(keyword_span);
            }
        }
        return spans_to_highlights(sources, spans);
    }

    // 3. Check `super` receiver keyword trigger (SPEC-0392 §921): highlight enclosing nominal
    //    declaration name + all `super` keywords strictly within that nominal type.
    let nominals = collect_nominal_scopes(parsed, source_id);
    let super_trigger = parsed.ast().expressions().iter().find_map(|(_, node)| {
        let Expression::SuperMember { keyword_span, .. } = node.payload() else {
            return None;
        };
        (keyword_span.source_id() == source_id && span_contains_offset(*keyword_span, offset))
            .then_some(*keyword_span)
    });
    if let Some(kw) = super_trigger
        && let Some(target_idx) = innermost_nominal(&nominals, kw.start())
        && let Some(name_span) = nominals[target_idx].name_span
    {
        let mut spans = vec![name_span];
        for (_, node) in parsed.ast().expressions().iter() {
            if let Expression::SuperMember { keyword_span, .. } = node.payload()
                && keyword_span.source_id() == source_id
                && !keyword_span.is_empty()
                && innermost_nominal(&nominals, keyword_span.start()) == Some(target_idx)
            {
                spans.push(*keyword_span);
            }
        }
        return spans_to_highlights(sources, spans);
    }

    Ok(Vec::new())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NominalScope {
    span: Span,
    name_span: Option<Span>,
}

fn collect_nominal_scopes(parsed: &ParsedFile, source_id: SourceId) -> Vec<NominalScope> {
    let mut out = Vec::new();
    for (_, node) in parsed.ast().items().iter() {
        let span = node.span();
        if span.source_id() != source_id {
            continue;
        }
        match node.payload() {
            Item::Classifier(classifier) => {
                let name_span = match classifier.name {
                    NameMarker::Present(s) if !s.is_empty() => Some(s),
                    _ => None,
                };
                out.push(NominalScope { span, name_span });
            }
            Item::Companion(_) => {
                out.push(NominalScope {
                    span,
                    name_span: None,
                });
            }
            _ => {}
        }
    }
    out
}

fn innermost_nominal(nominals: &[NominalScope], offset: usize) -> Option<usize> {
    let mut best: Option<(usize, usize)> = None;
    for (idx, nom) in nominals.iter().enumerate() {
        if nom.span.start() <= offset && offset <= nom.span.end() {
            let len = nom.span.len();
            if best.is_none_or(|(_, best_len)| len < best_len) {
                best = Some((idx, len));
            }
        }
    }
    best.map(|(idx, _)| idx)
}

fn collect_callable_scopes(
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_id: SourceId,
) -> Vec<CallableScope> {
    let lexemes = lex(sources, source_id)
        .map(|f| f.lexemes().to_vec())
        .unwrap_or_default();
    let mut callables = Vec::new();
    for (_, node) in parsed.ast().items().iter() {
        let span = node.span();
        if span.source_id() != source_id {
            continue;
        }
        match node.payload() {
            Item::Function { .. } => {
                let keyword_span = find_fun_keyword_span(&lexemes, span);
                callables.push(CallableScope { span, keyword_span });
            }
            Item::Deinit { deinit_span, .. } => {
                callables.push(CallableScope {
                    span,
                    keyword_span: (!deinit_span.is_empty()).then_some(*deinit_span),
                });
            }
            _ => {}
        }
    }
    for (_, node) in parsed.ast().expressions().iter() {
        let span = node.span();
        if span.source_id() != source_id {
            continue;
        }
        if matches!(node.payload(), Expression::Lambda { .. }) {
            callables.push(CallableScope {
                span,
                keyword_span: None,
            });
        }
    }
    callables
}

fn find_fun_keyword_span(
    lexemes: &[lang_frontend::lexer::Lexeme],
    item_span: Span,
) -> Option<Span> {
    let start_idx = lexemes.partition_point(|l| l.span().start() < item_span.start());
    for lexeme in lexemes.get(start_idx..)? {
        if lexeme.span().start() >= item_span.end() {
            break;
        }
        if matches!(
            lexeme.kind(),
            LexemeKind::Token(TokenKind::Keyword(Keyword::Fun))
        ) {
            return Some(lexeme.span());
        }
    }
    None
}

fn collect_loop_scopes(parsed: &ParsedFile, source_id: SourceId) -> Vec<LoopScope> {
    let mut loops = Vec::new();
    for (_, node) in parsed.ast().statements().iter() {
        let span = node.span();
        if span.source_id() != source_id {
            continue;
        }
        let keyword_span = match node.payload() {
            Statement::While { keyword_span, .. }
            | Statement::For { keyword_span, .. }
            | Statement::Loop { keyword_span, .. } => *keyword_span,
            _ => continue,
        };
        if !keyword_span.is_empty() {
            loops.push(LoopScope { span, keyword_span });
        }
    }
    loops
}

fn innermost_callable(callables: &[CallableScope], offset: usize) -> Option<usize> {
    let mut best: Option<(usize, usize)> = None;
    for (idx, c) in callables.iter().enumerate() {
        if c.span.start() <= offset && offset <= c.span.end() {
            let len = c.span.len();
            if best.is_none_or(|(_, best_len)| len < best_len) {
                best = Some((idx, len));
            }
        }
    }
    best.map(|(idx, _)| idx)
}

fn innermost_loop_in_callable(
    loops: &[LoopScope],
    callables: &[CallableScope],
    offset: usize,
) -> Option<usize> {
    let target_callable = innermost_callable(callables, offset);
    let mut best: Option<(usize, usize)> = None;
    for (idx, lp) in loops.iter().enumerate() {
        if lp.span.start() <= offset
            && offset <= lp.span.end()
            && innermost_callable(callables, lp.keyword_span.start()) == target_callable
        {
            let len = lp.span.len();
            if best.is_none_or(|(_, best_len)| len < best_len) {
                best = Some((idx, len));
            }
        }
    }
    best.map(|(idx, _)| idx)
}

fn span_contains_offset(span: Span, offset: usize) -> bool {
    !span.is_empty() && span.start() <= offset && offset <= span.end()
}

fn spans_to_highlights(
    sources: &SourceMap,
    spans: Vec<Span>,
) -> Result<Vec<DocumentHighlight>, PositionMappingError> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for span in spans {
        let key = (span.start(), span.end());
        if span.is_empty() || !seen.insert(key) {
            continue;
        }
        let range = span_range(sources, span)?;
        out.push(DocumentHighlight {
            range,
            kind: Some(DocumentHighlightKind::TEXT),
        });
    }
    out.sort_by(|a, b| {
        (
            a.range.start.line,
            a.range.start.character,
            a.range.end.line,
            a.range.end.character,
        )
            .cmp(&(
                b.range.start.line,
                b.range.start.character,
                b.range.end.line,
                b.range.end.character,
            ))
    });
    Ok(out)
}
