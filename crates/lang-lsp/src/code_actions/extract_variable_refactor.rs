//! 选中表达式提取局部 `val` 变量重构：`Extract local variable`（`refactor.extract`，SPEC-0392 §863）。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{CompilationUnitNames, SourceUnitId},
    parser::{Expression, Item, ParsedFile, Statement, StringPart},
    source::{SourceId, SourceMap, Span},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Position, Range, TextEdit, Uri};

use super::build_single_file_edits;
use crate::position_adapter::{PositionMappingError, span_range, utf16_position};

#[allow(clippy::too_many_arguments)]
pub(super) fn add_extract_variable_refactor_actions(
    names: &CompilationUnitNames,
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
    if !position_lt(requested_range.start, requested_range.end) {
        return Ok(());
    }
    let (Some(raw_start), Some(raw_end)) = (
        utf16_pos_to_byte(text, requested_range.start),
        utf16_pos_to_byte(text, requested_range.end),
    ) else {
        return Ok(());
    };
    if raw_start >= raw_end || raw_end > text.len() {
        return Ok(());
    }

    let bytes = text.as_bytes();
    let mut sel_start = raw_start;
    let mut sel_end = raw_end;
    while sel_start < sel_end && bytes[sel_start].is_ascii_whitespace() {
        sel_start += 1;
    }
    while sel_end > sel_start && bytes[sel_end - 1].is_ascii_whitespace() {
        sel_end -= 1;
    }
    if sel_start >= sel_end || text[sel_start..sel_end].contains(['\n', '\r']) {
        return Ok(());
    }

    let exprs = parsed.ast().expressions();
    let Some((expr_id, expr_span)) = exprs.iter().find_map(|(id, node)| {
        let s = node.span();
        (s.source_id() == source_id && s.start() == sel_start && s.end() == sel_end)
            .then_some((id, s))
    }) else {
        return Ok(());
    };

    if !is_extractable_expression(parsed, expr_id) {
        return Ok(());
    }
    if is_full_variable_initializer(parsed, expr_id) || is_call_callee(parsed, expr_id) {
        return Ok(());
    }

    let Some((blk_span, enclosing_stmt_span)) =
        find_innermost_enclosing_block_statement(parsed, source_id, expr_span)
    else {
        return Ok(());
    };
    if enclosing_stmt_span.start() > text.len() {
        return Ok(());
    }

    // Require the enclosing statement to start cleanly on its own line so insertion is well-formatted.
    let line_start = text[..enclosing_stmt_span.start()]
        .rfind('\n')
        .map_or(0, |i| i + 1);
    if !bytes[line_start..enclosing_stmt_span.start()]
        .iter()
        .all(|&b| matches!(b, b' ' | b'\t'))
    {
        return Ok(());
    }
    let indent = &text[line_start..enclosing_stmt_span.start()];
    let expr_text = text[expr_span.start()..expr_span.end()].trim();
    if expr_text.is_empty() {
        return Ok(());
    }

    let var_name = choose_fresh_variable_name(names, parsed, source_unit, source_id, blk_span);
    let insert_pos = utf16_position(sources, source_id, line_start)?;
    let insert_edit = TextEdit::new(
        Range::new(insert_pos, insert_pos),
        format!("{indent}val {var_name} = {expr_text}\n"),
    );
    let replace_edit = TextEdit::new(span_range(sources, expr_span)?, var_name);

    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
        title: "Extract local variable".to_owned(),
        kind: Some(CodeActionKind::REFACTOR_EXTRACT),
        edit: Some(build_single_file_edits(
            uri,
            doc_version,
            vec![insert_edit, replace_edit],
            supports_document_changes,
        )),
        ..CodeAction::default()
    }));
    Ok(())
}

fn is_extractable_expression(parsed: &ParsedFile, expr_id: ExpressionId) -> bool {
    let Ok(node) = parsed.ast().expressions().get(expr_id) else {
        return false;
    };
    match node.payload() {
        Expression::Error
        | Expression::Name
        | Expression::This
        | Expression::Assignment { .. }
        | Expression::Return { .. }
        | Expression::Break { .. }
        | Expression::Continue { .. }
        | Expression::Lambda { .. } => false,
        _ => !contains_error_or_jump(parsed, expr_id),
    }
}

fn contains_error_or_jump(parsed: &ParsedFile, expr_id: ExpressionId) -> bool {
    let Ok(node) = parsed.ast().expressions().get(expr_id) else {
        return true;
    };
    match node.payload() {
        Expression::Error
        | Expression::Return { .. }
        | Expression::Break { .. }
        | Expression::Continue { .. }
        | Expression::Assignment { .. } => true,
        Expression::Group { expression } => contains_error_or_jump(parsed, *expression),
        Expression::Prefix { operand, .. } => contains_error_or_jump(parsed, *operand),
        Expression::Binary { left, right, .. } => {
            contains_error_or_jump(parsed, *left) || contains_error_or_jump(parsed, *right)
        }
        Expression::Cast { expression, .. } | Expression::TypeTest { expression, .. } => {
            contains_error_or_jump(parsed, *expression)
        }
        Expression::Member { receiver, .. } => contains_error_or_jump(parsed, *receiver),
        Expression::Call {
            callee, arguments, ..
        } => {
            contains_error_or_jump(parsed, *callee)
                || arguments
                    .iter()
                    .any(|a| contains_error_or_jump(parsed, a.value))
        }
        Expression::String { parts } => parts.iter().any(|p| match p {
            StringPart::Error(_) => true,
            StringPart::Interpolation { expression, .. } => {
                contains_error_or_jump(parsed, *expression)
            }
            StringPart::Text(_) => false,
        }),
        _ => false,
    }
}

fn is_full_variable_initializer(parsed: &ParsedFile, expr_id: ExpressionId) -> bool {
    let exprs = parsed.ast().expressions();
    for (_, item_node) in parsed.ast().items().iter() {
        if let Item::Variable { initializer, .. } | Item::Constant { initializer, .. } =
            *item_node.payload()
        {
            let mut cur = initializer;
            for _ in 0..8 {
                if cur == expr_id {
                    return true;
                }
                match exprs.get(cur).ok().map(|n| n.payload()) {
                    Some(Expression::Group { expression }) => cur = *expression,
                    _ => break,
                }
            }
        }
    }
    false
}

fn is_call_callee(parsed: &ParsedFile, expr_id: ExpressionId) -> bool {
    parsed.ast().expressions().iter().any(|(_, node)| {
        matches!(
            node.payload(),
            Expression::Call { callee, .. } if *callee == expr_id
        )
    })
}

fn find_innermost_enclosing_block_statement(
    parsed: &ParsedFile,
    source_id: SourceId,
    expr_span: Span,
) -> Option<(Span, Span)> {
    let stmts = parsed.ast().statements();
    let mut best: Option<(usize, Span, Span)> = None;
    for (_, blk_node) in stmts.iter() {
        let elements = match blk_node.payload() {
            Statement::Block { elements }
            | Statement::LambdaBody { elements }
            | Statement::ControlBody { elements } => elements.as_slice(),
            _ => continue,
        };
        let blk_span = blk_node.span();
        if blk_span.source_id() != source_id
            || blk_span.start() > expr_span.start()
            || expr_span.end() > blk_span.end()
        {
            continue;
        }
        for &stmt_id in elements {
            let Ok(stmt_node) = stmts.get(stmt_id) else {
                continue;
            };
            let ss = stmt_node.span();
            if ss.source_id() == source_id
                && ss.start() <= expr_span.start()
                && expr_span.end() <= ss.end()
            {
                let width = blk_span.end() - blk_span.start();
                if best.is_none_or(|(best_w, _, _)| width < best_w) {
                    best = Some((width, blk_span, ss));
                }
                break;
            }
        }
    }
    best.map(|(_, blk, stmt)| (blk, stmt))
}

fn choose_fresh_variable_name(
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    source_id: SourceId,
    blk_span: Span,
) -> String {
    let scope_span = parsed
        .ast()
        .items()
        .iter()
        .filter_map(|(_, node)| {
            let s = node.span();
            (s.source_id() == source_id
                && s.start() <= blk_span.start()
                && blk_span.end() <= s.end())
            .then_some(s)
        })
        .min_by_key(|s| s.end() - s.start())
        .unwrap_or(blk_span);

    let mut used: BTreeSet<String> = BTreeSet::new();
    if let Some(unit_res) = names
        .source_units()
        .iter()
        .find(|u| u.source_unit() == source_unit)
    {
        for sym in unit_res.resolution().symbols() {
            let s = sym.span();
            if s.source_id() == source_id
                && scope_span.start() <= s.start()
                && s.end() <= scope_span.end()
            {
                used.insert(sym.name().to_owned());
            }
        }
    }
    if !used.contains("extracted") {
        return "extracted".to_owned();
    }
    for n in 1usize.. {
        let candidate = format!("extracted{n}");
        if !used.contains(&candidate) {
            return candidate;
        }
    }
    "extracted".to_owned()
}

fn position_lt(a: Position, b: Position) -> bool {
    a.line < b.line || (a.line == b.line && a.character < b.character)
}

fn utf16_pos_to_byte(text: &str, pos: Position) -> Option<usize> {
    let mut line_start = 0usize;
    for _ in 0..pos.line {
        let nl = text[line_start..].find('\n')?;
        line_start += nl + 1;
    }
    let line_end = text[line_start..]
        .find('\n')
        .map_or(text.len(), |nl| line_start + nl);
    let mut utf16 = 0u32;
    for (rel, ch) in text[line_start..line_end].char_indices() {
        if utf16 == pos.character {
            return Some(line_start + rel);
        }
        utf16 += ch.len_utf16() as u32;
    }
    (utf16 == pos.character).then_some(line_end)
}
