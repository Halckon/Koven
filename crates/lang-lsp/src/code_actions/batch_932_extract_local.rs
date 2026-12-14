//! SPEC-0392 §932: 语义安全的 `Extract local variable` 重构（`CodeActionKind::REFACTOR_EXTRACT`）。
//!
//! 仅当选区精确匹配一个非平凡、非 `Unit`/`Nothing` 表达式，且提升到最近块级语句前不会跨越短路求值、
//! 空安全调用、条件分支、循环或 lambda 边界时提供；自动选择不与当前文件符号冲突的局部变量名。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{CompilationUnitNames, SourceUnitId},
    parser::{BinaryOperator, Expression, Item, ParsedFile, Statement},
    source::{SourceId, SourceMap, Span},
    type_checking::{BuiltinType, CompilationUnitTypes, UnitExpressionId, UnitTypeKind},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Position, Range, TextEdit, Uri};

use super::build_single_file_edits;
use crate::position_adapter::{PositionMappingError, span_range, utf16_position};

#[allow(clippy::too_many_arguments)]
pub(super) fn add_extract_local_actions(
    typed: &CompilationUnitTypes,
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
    if requested_range.start == requested_range.end {
        return Ok(());
    }
    let Some(raw_start) = utf16_position_to_byte(text, requested_range.start) else {
        return Ok(());
    };
    let Some(raw_end) = utf16_position_to_byte(text, requested_range.end) else {
        return Ok(());
    };
    if raw_start >= raw_end || raw_end > text.len() {
        return Ok(());
    }
    let (sel_start, sel_end) = trim_byte_range(text, raw_start, raw_end);
    if sel_start >= sel_end {
        return Ok(());
    }

    let Some((expr_id, expr_span)) = find_exact_expression(parsed, source_id, sel_start, sel_end)
    else {
        return Ok(());
    };

    if !is_extractable_expression(typed, parsed, source_unit, source_id, expr_id, expr_span) {
        return Ok(());
    }

    let Some((_, stmt_span)) = innermost_block_statement(parsed, source_id, expr_span) else {
        return Ok(());
    };

    // Guard: never hoist across short-circuit RHS, safe-call args, conditionals, lambdas, or loops.
    if crosses_conditional_or_deferred_boundary(parsed, source_id, stmt_span, expr_span) {
        return Ok(());
    }

    // Require the enclosing statement to start cleanly on its own line (only leading indentation).
    let line_start = text[..stmt_span.start()]
        .rfind('\n')
        .map_or(0, |idx| idx + 1);
    let indent = &text[line_start..stmt_span.start()];
    if !indent.bytes().all(|b| b == b' ' || b == b'\t') {
        return Ok(());
    }

    let Some(expr_text) = text.get(expr_span.start()..expr_span.end()) else {
        return Ok(());
    };
    let var_name =
        choose_fresh_local_name(names, parsed, sources, source_unit, source_id, stmt_span);
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };

    let insert_pos = utf16_position(sources, source_id, line_start)?;
    let replace_range = span_range(sources, expr_span)?;
    let edit = build_single_file_edits(
        uri,
        doc_version,
        vec![
            TextEdit::new(
                Range::new(insert_pos, insert_pos),
                format!("{indent}val {var_name} = {expr_text}{nl}"),
            ),
            TextEdit::new(replace_range, var_name),
        ],
        supports_document_changes,
    );
    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
        title: "Extract local variable".to_owned(),
        kind: Some(CodeActionKind::REFACTOR_EXTRACT),
        edit: Some(edit),
        ..CodeAction::default()
    }));
    Ok(())
}

fn find_exact_expression(
    parsed: &ParsedFile,
    source_id: SourceId,
    sel_start: usize,
    sel_end: usize,
) -> Option<(ExpressionId, Span)> {
    parsed.ast().expressions().iter().find_map(|(id, node)| {
        let span = node.span();
        (span.source_id() == source_id
            && span.start() == sel_start
            && span.end() == sel_end
            && !matches!(node.payload(), Expression::Error))
        .then_some((id, span))
    })
}

fn is_extractable_expression(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    source_id: SourceId,
    expr_id: ExpressionId,
    expr_span: Span,
) -> bool {
    let Ok(expr_node) = parsed.ast().expressions().get(expr_id) else {
        return false;
    };
    if matches!(
        expr_node.payload(),
        Expression::Error
            | Expression::Name
            | Expression::This
            | Expression::Return { .. }
            | Expression::Break { .. }
            | Expression::Continue { .. }
            | Expression::Assignment { .. }
            | Expression::SuperMember { .. }
    ) {
        return false;
    }

    // Reject if the expression is a call callee or assignment target.
    for (_, node) in parsed.ast().expressions().iter() {
        match node.payload() {
            Expression::Call { callee, .. } if *callee == expr_id => return false,
            Expression::Assignment { target, .. } if *target == expr_id => return false,
            _ => {}
        }
    }

    // Reject if the expression is already the entire initializer of a variable/constant/destructuring.
    for (_, item_node) in parsed.ast().items().iter() {
        match item_node.payload() {
            Item::Variable { initializer, .. } | Item::Constant { initializer, .. }
                if *initializer == expr_id =>
            {
                return false;
            }
            _ => {}
        }
    }
    for (_, stmt_node) in parsed.ast().statements().iter() {
        if let Statement::LocalDestructuring { initializer, .. } = stmt_node.payload()
            && *initializer == expr_id
        {
            return false;
        }
    }

    // Reject non-value or unresolved types (Unit, Nothing, Error, Deferred).
    let Some(ty_id) = typed.expression_type(UnitExpressionId::new(source_unit, expr_id)) else {
        return false;
    };
    match typed.types().get(ty_id) {
        None
        | Some(UnitTypeKind::Error)
        | Some(UnitTypeKind::Builtin(BuiltinType::Unit | BuiltinType::Nothing)) => return false,
        Some(_) => {}
    }

    // Reject expressions containing control-flow exits, assignments, or syntax errors.
    for (_, node) in parsed.ast().expressions().iter() {
        let sp = node.span();
        if sp.source_id() == source_id
            && sp.start() >= expr_span.start()
            && sp.end() <= expr_span.end()
            && matches!(
                node.payload(),
                Expression::Error
                    | Expression::Return { .. }
                    | Expression::Break { .. }
                    | Expression::Continue { .. }
                    | Expression::Assignment { .. }
            )
        {
            return false;
        }
    }

    true
}

fn innermost_block_statement(
    parsed: &ParsedFile,
    source_id: SourceId,
    expr_span: Span,
) -> Option<(StatementId, Span)> {
    let mut best: Option<(StatementId, Span)> = None;
    for (_, block_node) in parsed.ast().statements().iter() {
        let elements = match block_node.payload() {
            Statement::Block { elements }
            | Statement::ControlBody { elements }
            | Statement::LambdaBody { elements } => elements,
            _ => continue,
        };
        for &stmt_id in elements {
            let Ok(stmt_node) = parsed.ast().statements().get(stmt_id) else {
                continue;
            };
            let sp = stmt_node.span();
            if sp.source_id() == source_id
                && sp.start() <= expr_span.start()
                && expr_span.end() <= sp.end()
            {
                let len = sp.end() - sp.start();
                if best.is_none_or(|(_, prev)| len < prev.end() - prev.start()) {
                    best = Some((stmt_id, sp));
                }
            }
        }
    }
    best
}

fn crosses_conditional_or_deferred_boundary(
    parsed: &ParsedFile,
    source_id: SourceId,
    stmt_span: Span,
    expr_span: Span,
) -> bool {
    let exprs = parsed.ast().expressions();
    for (_, node) in exprs.iter() {
        let sp = node.span();
        if sp.source_id() != source_id
            || sp.start() < stmt_span.start()
            || sp.end() > stmt_span.end()
            || sp.start() > expr_span.start()
            || expr_span.end() > sp.end()
            || sp == expr_span
        {
            continue;
        }
        match node.payload() {
            Expression::Binary {
                operator:
                    BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr | BinaryOperator::Elvis,
                right,
                ..
            } => {
                if let Ok(rhs_node) = exprs.get(*right) {
                    let rhs_span = rhs_node.span();
                    if rhs_span.start() <= expr_span.start() && expr_span.end() <= rhs_span.end() {
                        return true;
                    }
                }
            }
            Expression::If { condition, .. } => {
                let in_cond = exprs.get(*condition).is_ok_and(|cond_node| {
                    let cond_span = cond_node.span();
                    cond_span.start() <= expr_span.start() && expr_span.end() <= cond_span.end()
                });
                if !in_cond {
                    return true;
                }
            }
            Expression::When { subject, .. } => {
                let in_subject = subject.is_some_and(|subj| {
                    exprs.get(subj).is_ok_and(|subj_node| {
                        let subj_span = subj_node.span();
                        subj_span.start() <= expr_span.start() && expr_span.end() <= subj_span.end()
                    })
                });
                if !in_subject {
                    return true;
                }
            }
            Expression::Lambda { .. } => return true,
            Expression::Call {
                callee, arguments, ..
            } if expr_contains_safe_member(parsed, *callee)
                && arguments.iter().any(|arg| {
                    exprs.get(arg.value).is_ok_and(|an| {
                        let asp = an.span();
                        asp.start() <= expr_span.start() && expr_span.end() <= asp.end()
                    })
                }) =>
            {
                return true;
            }
            _ => {}
        }
    }

    for (_, stmt_node) in parsed.ast().statements().iter() {
        let sp = stmt_node.span();
        if sp.source_id() != source_id
            || sp.start() < stmt_span.start()
            || sp.end() > stmt_span.end()
            || sp.start() > expr_span.start()
            || expr_span.end() > sp.end()
        {
            continue;
        }
        if matches!(
            stmt_node.payload(),
            Statement::While { .. } | Statement::For { .. } | Statement::Loop { .. }
        ) {
            return true;
        }
    }
    false
}

fn expr_contains_safe_member(parsed: &ParsedFile, mut expr_id: ExpressionId) -> bool {
    let exprs = parsed.ast().expressions();
    loop {
        let Ok(node) = exprs.get(expr_id) else {
            return false;
        };
        match node.payload() {
            Expression::Member { safe: true, .. } => return true,
            Expression::Member {
                receiver,
                safe: false,
                ..
            } => expr_id = *receiver,
            Expression::Call { callee, .. } => expr_id = *callee,
            Expression::Group { expression } => expr_id = *expression,
            _ => return false,
        }
    }
}

fn choose_fresh_local_name(
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    stmt_span: Span,
) -> String {
    // Scope collision check to the innermost enclosing function/deinit (plus any non-function
    // symbols and referenced identifiers inside the enclosing function) so sibling functions'
    // locals do not force numbered names.
    let mut fn_spans: Vec<Span> = Vec::new();
    let mut enclosing_fn: Option<Span> = None;
    for (_, item_node) in parsed.ast().items().iter() {
        let sp = item_node.span();
        if sp.source_id() != source_id {
            continue;
        }
        if matches!(
            item_node.payload(),
            Item::Function { .. } | Item::Deinit { .. }
        ) {
            fn_spans.push(sp);
            if sp.start() <= stmt_span.start() && stmt_span.end() <= sp.end() {
                let len = sp.end() - sp.start();
                if enclosing_fn.is_none_or(|prev| len < prev.end() - prev.start()) {
                    enclosing_fn = Some(sp);
                }
            }
        }
    }

    let mut used: BTreeSet<String> = BTreeSet::new();
    if let Some(unit_names) = names
        .source_units()
        .iter()
        .find(|u| u.source_unit() == source_unit)
    {
        for sym in unit_names.resolution().symbols() {
            let sp = sym.span();
            if sp.source_id() != source_id {
                continue;
            }
            let relevant = match enclosing_fn {
                Some(enc) => {
                    (enc.start() <= sp.start() && sp.end() <= enc.end())
                        || !fn_spans
                            .iter()
                            .any(|f| f.start() <= sp.start() && sp.end() <= f.end())
                }
                None => true,
            };
            if relevant && let Ok(name) = sources.slice(sp) {
                used.insert(name.to_owned());
            }
        }
    }
    if let Some(enc) = enclosing_fn {
        for r in names.references() {
            let sp = r.span();
            if r.source_unit() == source_unit
                && sp.source_id() == source_id
                && enc.start() <= sp.start()
                && sp.end() <= enc.end()
                && let Ok(name) = sources.slice(sp)
            {
                used.insert(name.to_owned());
            }
        }
    }

    if !used.contains("value") {
        return "value".to_owned();
    }
    for idx in 1.. {
        let candidate = format!("value{idx}");
        if !used.contains(&candidate) {
            return candidate;
        }
    }
    unreachable!()
}

fn trim_byte_range(text: &str, mut start: usize, mut end: usize) -> (usize, usize) {
    let bytes = text.as_bytes();
    while start < end && bytes[start].is_ascii_whitespace() {
        start += 1;
    }
    while end > start && bytes[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    (start, end)
}

fn utf16_position_to_byte(text: &str, pos: Position) -> Option<usize> {
    let mut line_start = 0usize;
    let mut cur_line = 0u32;
    while cur_line < pos.line {
        let nl = text[line_start..].find('\n')?;
        line_start += nl + 1;
        cur_line += 1;
    }
    let line_end = text[line_start..]
        .find('\n')
        .map_or(text.len(), |nl| line_start + nl);
    let line_str = &text[line_start..line_end];
    let mut utf16 = 0u32;
    for (byte_idx, ch) in line_str.char_indices() {
        if utf16 == pos.character {
            return Some(line_start + byte_idx);
        }
        utf16 += ch.len_utf16() as u32;
        if utf16 > pos.character {
            return None;
        }
    }
    (utf16 == pos.character).then_some(line_end)
}
