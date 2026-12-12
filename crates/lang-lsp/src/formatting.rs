//! 全文与范围格式化适配现有 frontend 结果与 LSP UTF-16 编辑范围（SPEC-0392 §860）。

use lang_frontend::{
    ast::{ItemId, StatementId},
    formatting::{FormattingError, format_source},
    lexer::lex,
    parser::{FunctionBody, FunctionForm, Item, ParsedFile, Statement, parse_file},
    source::{SourceId, SourceMap},
};
use lsp_types::{Range, TextEdit};

use crate::position_adapter::{span_range, utf16_position};

type SpanPair = ((usize, usize), (usize, usize));
type BlockGroup = ((usize, usize), Vec<SpanPair>);

/// 借用同轮源码；用户语法错误不返回部分编辑，也不修改当前文档。
pub(crate) fn edits(
    sources: &SourceMap,
    source_id: SourceId,
) -> Result<Option<Vec<TextEdit>>, String> {
    let original = sources
        .source_text(source_id)
        .map_err(|error| error.to_string())?;
    let formatted = match format_source(sources, source_id) {
        Ok(text) => text,
        Err(FormattingError::Diagnostics(_)) => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    if formatted == original {
        return Ok(Some(Vec::new()));
    }
    let span = sources
        .span(source_id, 0, original.len())
        .map_err(|error| error.to_string())?;
    let range = span_range(sources, span).map_err(|error| error.to_string())?;
    Ok(Some(vec![TextEdit::new(range, formatted)]))
}

/// 仅针对与 `requested_range` 重叠的语句或顶层声明生成格式化编辑，不触碰范围外代码（SPEC-0392 §860）。
pub(crate) fn range_edits(
    sources: &SourceMap,
    source_id: SourceId,
    orig_parsed: Option<&ParsedFile>,
    requested_range: Range,
) -> Result<Option<Vec<TextEdit>>, String> {
    let original = sources
        .source_text(source_id)
        .map_err(|error| error.to_string())?;
    let formatted = match format_source(sources, source_id) {
        Ok(text) => text,
        Err(FormattingError::Diagnostics(_)) => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    if formatted == original {
        return Ok(Some(Vec::new()));
    }
    let Some(orig_parsed) = orig_parsed else {
        return edits(sources, source_id);
    };

    let mut fmt_sources = SourceMap::new();
    let fmt_id = fmt_sources
        .add_source("<formatted>", &formatted)
        .map_err(|e| e.to_string())?;
    let fmt_lexed = lex(&fmt_sources, fmt_id).map_err(|e| e.to_string())?;
    let fmt_parsed = parse_file(&fmt_sources, &fmt_lexed).map_err(|e| e.to_string())?;

    let mut top_pairs: Vec<SpanPair> = Vec::new();
    let mut block_groups: Vec<BlockGroup> = Vec::new();

    if let (Some(op), Some(fp)) = (orig_parsed.package(), fmt_parsed.package()) {
        top_pairs.push((
            (op.span.start(), op.span.end()),
            (fp.span.start(), fp.span.end()),
        ));
    }
    if orig_parsed.imports().len() == fmt_parsed.imports().len() {
        for (oi, fi) in orig_parsed.imports().iter().zip(fmt_parsed.imports()) {
            top_pairs.push((
                (oi.span.start(), oi.span.end()),
                (fi.span.start(), fi.span.end()),
            ));
        }
    }
    if orig_parsed.roots().len() == fmt_parsed.roots().len() {
        for (&orig_root, &fmt_root) in orig_parsed.roots().iter().zip(fmt_parsed.roots()) {
            let (Ok(on), Ok(fn_)) = (
                orig_parsed.ast().items().get(orig_root),
                fmt_parsed.ast().items().get(fmt_root),
            ) else {
                continue;
            };
            top_pairs.push((
                (on.span().start(), on.span().end()),
                (fn_.span().start(), fn_.span().end()),
            ));
            collect_item_block_groups(
                orig_parsed,
                &fmt_parsed,
                orig_root,
                fmt_root,
                &mut block_groups,
            );
        }
    }

    if top_pairs.is_empty() {
        return edits(sources, source_id);
    }

    // Prefer statement-level pairs when `requested_range` falls strictly inside a paired function block.
    let chosen_pairs: &[SpanPair] = block_groups
        .iter()
        .filter_map(|((blk_start, blk_end), stmts)| {
            let blk_range = byte_span_range(sources, source_id, *blk_start, *blk_end).ok()?;
            let contained = position_le(blk_range.start, requested_range.start)
                && position_le(requested_range.end, blk_range.end);
            let touches_stmt = stmts.iter().any(|((s, e), _)| {
                byte_span_range(sources, source_id, *s, *e)
                    .ok()
                    .is_some_and(|r| ranges_overlap(r, requested_range))
            });
            (contained && touches_stmt).then_some((blk_end - blk_start, stmts.as_slice()))
        })
        .min_by_key(|(len, _)| *len)
        .map_or(top_pairs.as_slice(), |(_, stmts)| stmts);

    let mut out = Vec::new();
    for &((os, oe), (fs, fe)) in chosen_pairs {
        let orig_range = byte_span_range(sources, source_id, os, oe)?;
        if !ranges_overlap(orig_range, requested_range) {
            continue;
        }
        let exp_os = expand_leading_indent(original, os);
        let exp_fs = expand_leading_indent(&formatted, fs);
        let orig_slice = &original[exp_os..oe];
        let fmt_slice = &formatted[exp_fs..fe];
        if orig_slice == fmt_slice {
            continue;
        }
        let edit_range = byte_span_range(sources, source_id, exp_os, oe)?;
        out.push(TextEdit::new(edit_range, fmt_slice.to_owned()));
    }
    Ok(Some(out))
}

/// 响应 `textDocument/onTypeFormatting`（`}` 格式化闭合声明，`;` 格式化当前语句；SPEC-0392 §866）。
pub(crate) fn on_type_edits(
    sources: &SourceMap,
    source_id: SourceId,
    orig_parsed: Option<&ParsedFile>,
    position: lsp_types::Position,
    ch: &str,
) -> Result<Option<Vec<TextEdit>>, String> {
    let trigger_range = if ch == "}"
        && let Some(parsed) = orig_parsed
        && let Some(root_range) = parsed.roots().iter().find_map(|&root_id| {
            let node = parsed.ast().items().get(root_id).ok()?;
            let r =
                byte_span_range(sources, source_id, node.span().start(), node.span().end()).ok()?;
            (position_le(r.start, position) && position_le(position, r.end)).then_some(r)
        }) {
        root_range
    } else {
        Range::new(
            lsp_types::Position::new(position.line, position.character.saturating_sub(1)),
            position,
        )
    };
    range_edits(sources, source_id, orig_parsed, trigger_range)
}

fn collect_item_block_groups(
    orig: &ParsedFile,
    fmt: &ParsedFile,
    orig_id: ItemId,
    fmt_id: ItemId,
    groups: &mut Vec<BlockGroup>,
) {
    let Some(orig_item) = unwrap_modified(orig, orig_id) else {
        return;
    };
    let Some(fmt_item) = unwrap_modified(fmt, fmt_id) else {
        return;
    };
    match (orig_item, fmt_item) {
        (Item::Function { form: oform, .. }, Item::Function { form: fform, .. }) => {
            let (Some(ob), Some(fb)) = (function_block_id(oform), function_block_id(fform)) else {
                return;
            };
            if let (Ok(on), Ok(fn_)) = (
                orig.ast().statements().get(ob),
                fmt.ast().statements().get(fb),
            ) && let (
                Statement::Block {
                    elements: orig_stmts,
                },
                Statement::Block {
                    elements: fmt_stmts,
                },
            ) = (on.payload(), fn_.payload())
                && orig_stmts.len() == fmt_stmts.len()
                && !orig_stmts.is_empty()
            {
                let mut pairs = Vec::with_capacity(orig_stmts.len());
                for (&os, &fs) in orig_stmts.iter().zip(fmt_stmts) {
                    if let (Ok(osn), Ok(fsn)) = (
                        orig.ast().statements().get(os),
                        fmt.ast().statements().get(fs),
                    ) {
                        pairs.push((
                            (osn.span().start(), osn.span().end()),
                            (fsn.span().start(), fsn.span().end()),
                        ));
                    }
                }
                if !pairs.is_empty() {
                    groups.push(((on.span().start(), on.span().end()), pairs));
                }
            }
        }
        (Item::Classifier(oc), Item::Classifier(fc)) => {
            if let (Some(ob), Some(fb)) = (&oc.body, &fc.body)
                && ob.members.len() == fb.members.len()
            {
                for (&om, &fm) in ob.members.iter().zip(&fb.members) {
                    collect_item_block_groups(orig, fmt, om, fm, groups);
                }
            }
        }
        _ => {}
    }
}

fn function_block_id(form: &FunctionForm) -> Option<StatementId> {
    match form {
        FunctionForm::ImplicitUnitBlock(id) => Some(*id),
        FunctionForm::Explicit {
            body: FunctionBody::Block(id),
            ..
        } => Some(*id),
        _ => None,
    }
}

fn unwrap_modified(parsed: &ParsedFile, mut id: ItemId) -> Option<&Item> {
    for _ in 0..4 {
        let node = parsed.ast().items().get(id).ok()?;
        match node.payload() {
            Item::Modified { declaration, .. } => id = *declaration,
            other => return Some(other),
        }
    }
    None
}

fn expand_leading_indent(text: &str, start: usize) -> usize {
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    if text[line_start..start]
        .bytes()
        .all(|b| matches!(b, b' ' | b'\t'))
    {
        line_start
    } else {
        start
    }
}

fn byte_span_range(
    sources: &SourceMap,
    source_id: SourceId,
    start: usize,
    end: usize,
) -> Result<Range, String> {
    let s = utf16_position(sources, source_id, start).map_err(|e| e.to_string())?;
    let e = utf16_position(sources, source_id, end).map_err(|e| e.to_string())?;
    Ok(Range::new(s, e))
}

fn position_le(a: lsp_types::Position, b: lsp_types::Position) -> bool {
    a.line < b.line || (a.line == b.line && a.character <= b.character)
}

fn ranges_overlap(a: Range, b: Range) -> bool {
    crate::code_actions_kernel::ranges_overlap_coords(
        (a.start.line, a.start.character),
        (a.end.line, a.end.character),
        (b.start.line, b.start.character),
        (b.end.line, b.end.character),
    )
}
