//! 局部 `val` 变量内联重构：`Inline variable '<name>'`（`refactor.inline`，SPEC-0392 §861）。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{CompilationUnitNames, SourceUnitId, UnitReferenceTarget, UnitSymbolId},
    parser::{
        Expression, Item, NameMarker, ParameterModeMarker, ParsedFile, Statement, StringPart,
        VariableKind,
    },
    source::{SourceId, SourceMap, Span},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{build_single_file_edits, ranges_overlap};
use crate::position_adapter::{PositionMappingError, span_range, utf16_position};

#[allow(clippy::too_many_arguments)]
pub(super) fn add_inline_variable_refactor_actions(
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
    let Some(unit_res) = names
        .source_units()
        .iter()
        .find(|u| u.source_unit() == source_unit)
    else {
        return Ok(());
    };
    let stmts = parsed.ast().statements();
    let items = parsed.ast().items();
    let exprs = parsed.ast().expressions();

    let mut seen_decls: BTreeSet<usize> = BTreeSet::new();
    for (_, blk_node) in stmts.iter() {
        let elements = match blk_node.payload() {
            Statement::Block { elements }
            | Statement::LambdaBody { elements }
            | Statement::ControlBody { elements } => elements.as_slice(),
            _ => continue,
        };
        for (stmt_idx, &stmt_id) in elements.iter().enumerate() {
            let Ok(stmt_node) = stmts.get(stmt_id) else {
                continue;
            };
            let Statement::LocalVariable {
                declaration: item_id,
            } = *stmt_node.payload()
            else {
                continue;
            };
            let Ok(item_node) = items.get(item_id) else {
                continue;
            };
            let Item::Variable {
                kind: VariableKind::Val,
                name: NameMarker::Present(name_span),
                initializer,
                ..
            } = *item_node.payload()
            else {
                continue;
            };
            if name_span.source_id() != source_id
                || name_span.end() > text.len()
                || !seen_decls.insert(name_span.start())
            {
                continue;
            }
            let Some(symbol) = unit_res
                .resolution()
                .symbols()
                .iter()
                .find(|s| s.span() == name_span)
            else {
                continue;
            };
            let unit_sym = UnitSymbolId::new(source_unit, symbol.id());
            let mut ref_spans: Vec<Span> = names
                .references()
                .iter()
                .filter(|r| {
                    r.source_unit() == source_unit
                        && r.span().source_id() == source_id
                        && r.target() == &UnitReferenceTarget::Symbol(unit_sym)
                })
                .map(|r| r.span())
                .collect();
            if ref_spans.is_empty() {
                continue;
            }
            ref_spans.sort_by_key(|s| (s.start(), s.end()));
            ref_spans.dedup();

            // Trigger when cursor overlaps the `val` statement OR any reference to it.
            let decl_stmt_span = stmt_node.span();
            let decl_range = span_range(sources, decl_stmt_span)?;
            let mut triggered = ranges_overlap(decl_range, requested_range);
            if !triggered {
                for &rs in &ref_spans {
                    if ranges_overlap(span_range(sources, rs)?, requested_range) {
                        triggered = true;
                        break;
                    }
                }
            }
            if !triggered {
                continue;
            }

            let Ok(init_node) = exprs.get(initializer) else {
                continue;
            };
            let init_span = init_node.span();
            if init_span.source_id() != source_id || init_span.end() > text.len() {
                continue;
            }
            let init_text = text[init_span.start()..init_span.end()].trim();
            if init_text.is_empty()
                || init_text.contains(['\n', '\r'])
                || init_text.contains("//")
                || init_text.contains("/*")
                || expr_has_error_or_jump(parsed, initializer)
            {
                continue;
            }

            let is_pure = is_pure_repeatable(parsed, initializer);
            if !is_pure {
                // Allow single-use inlining of a call/impure initializer ONLY into the immediately
                // following statement in the same block (not inside a loop or lambda).
                if ref_spans.len() != 1 {
                    continue;
                }
                let ref_span = ref_spans[0];
                let Some(&next_stmt_id) = elements.get(stmt_idx + 1) else {
                    continue;
                };
                let Ok(next_stmt_node) = stmts.get(next_stmt_id) else {
                    continue;
                };
                let next_span = next_stmt_node.span();
                if !(next_span.start() <= ref_span.start() && ref_span.end() <= next_span.end()) {
                    continue;
                }
                if is_inside_lambda_or_loop(parsed, ref_span, next_span) {
                    continue;
                }
            }

            let max_ref_end = ref_spans.iter().map(|s| s.end()).max().unwrap_or(0);
            if !is_dependency_safe(
                names,
                parsed,
                source_unit,
                source_id,
                text,
                init_span,
                decl_stmt_span.end(),
                max_ref_end,
            ) {
                continue;
            }

            let needs_parens = expr_needs_parens_in_tight_context(parsed, initializer);
            let mut edits = Vec::with_capacity(ref_spans.len() + 1);

            // Delete the `val x = expr` declaration line cleanly.
            let del_range = statement_delete_range(sources, source_id, text, decl_stmt_span)?;
            edits.push(TextEdit::new(del_range, String::new()));

            // Replace every reference with `init_text` (or `(init_text)` if precedence requires it).
            for ref_span in ref_spans {
                let wrap = needs_parens && use_requires_parens(parsed, ref_span);
                let replacement = if wrap {
                    format!("({init_text})")
                } else {
                    init_text.to_owned()
                };
                edits.push(TextEdit::new(span_range(sources, ref_span)?, replacement));
            }

            let var_name = &text[name_span.start()..name_span.end()];
            actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                title: format!("Inline variable '{var_name}'"),
                kind: Some(CodeActionKind::REFACTOR_INLINE),
                edit: Some(build_single_file_edits(
                    uri,
                    doc_version,
                    edits,
                    supports_document_changes,
                )),
                ..CodeAction::default()
            }));
        }
    }
    Ok(())
}

fn statement_delete_range(
    sources: &SourceMap,
    source_id: SourceId,
    text: &str,
    stmt_span: Span,
) -> Result<Range, PositionMappingError> {
    let bytes = text.as_bytes();
    let line_start = text[..stmt_span.start()]
        .rfind(['\n', '\r'])
        .map_or(0, |i| i + 1);
    let only_ws_before = bytes[line_start..stmt_span.start()]
        .iter()
        .all(|&b| matches!(b, b' ' | b'\t'));
    let mut after = stmt_span.end();
    while after < bytes.len() && matches!(bytes[after], b' ' | b'\t' | b';') {
        after += 1;
    }
    let end_byte = crate::code_actions_kernel::unused_import_delete_end(bytes, after);
    let consumed_line_end = end_byte == bytes.len()
        || (end_byte > stmt_span.end() && matches!(bytes[end_byte - 1], b'\n' | b'\r'));
    let start_byte = if only_ws_before && consumed_line_end {
        line_start
    } else {
        stmt_span.start()
    };
    Ok(Range::new(
        utf16_position(sources, source_id, start_byte)?,
        utf16_position(sources, source_id, end_byte)?,
    ))
}

fn expr_has_error_or_jump(parsed: &ParsedFile, expr_id: ExpressionId) -> bool {
    let Ok(node) = parsed.ast().expressions().get(expr_id) else {
        return true;
    };
    match node.payload() {
        Expression::Error
        | Expression::Return { .. }
        | Expression::Break { .. }
        | Expression::Continue { .. }
        | Expression::Lambda { .. }
        | Expression::Assignment { .. } => true,
        Expression::Group { expression } => expr_has_error_or_jump(parsed, *expression),
        Expression::Prefix { operand, .. } => expr_has_error_or_jump(parsed, *operand),
        Expression::Binary { left, right, .. } => {
            expr_has_error_or_jump(parsed, *left) || expr_has_error_or_jump(parsed, *right)
        }
        Expression::Cast { expression, .. } | Expression::TypeTest { expression, .. } => {
            expr_has_error_or_jump(parsed, *expression)
        }
        Expression::Member { receiver, .. } => expr_has_error_or_jump(parsed, *receiver),
        Expression::Call {
            callee, arguments, ..
        } => {
            expr_has_error_or_jump(parsed, *callee)
                || arguments
                    .iter()
                    .any(|a| expr_has_error_or_jump(parsed, a.value))
        }
        Expression::String { parts } => parts.iter().any(|p| match p {
            StringPart::Error(_) => true,
            StringPart::Interpolation { expression, .. } => {
                expr_has_error_or_jump(parsed, *expression)
            }
            StringPart::Text(_) => false,
        }),
        Expression::If { .. } | Expression::When { .. } => true,
        _ => false,
    }
}

fn is_pure_repeatable(parsed: &ParsedFile, expr_id: ExpressionId) -> bool {
    let Ok(node) = parsed.ast().expressions().get(expr_id) else {
        return false;
    };
    match node.payload() {
        Expression::Name | Expression::This | Expression::Literal(_) => true,
        Expression::Group { expression } => is_pure_repeatable(parsed, *expression),
        Expression::Prefix { operand, .. } => is_pure_repeatable(parsed, *operand),
        Expression::Binary { left, right, .. } => {
            is_pure_repeatable(parsed, *left) && is_pure_repeatable(parsed, *right)
        }
        Expression::Cast { expression, .. } | Expression::TypeTest { expression, .. } => {
            is_pure_repeatable(parsed, *expression)
        }
        Expression::Member { receiver, .. } => is_pure_repeatable(parsed, *receiver),
        Expression::String { parts } => parts.iter().all(|p| match p {
            StringPart::Text(_) => true,
            StringPart::Interpolation { expression, .. } => is_pure_repeatable(parsed, *expression),
            StringPart::Error(_) => false,
        }),
        _ => false,
    }
}

fn is_inside_lambda_or_loop(parsed: &ParsedFile, ref_span: Span, limit_span: Span) -> bool {
    for (_, node) in parsed.ast().expressions().iter() {
        if matches!(node.payload(), Expression::Lambda { .. }) {
            let s = node.span();
            if limit_span.start() <= s.start()
                && s.end() <= limit_span.end()
                && s.start() <= ref_span.start()
                && ref_span.end() <= s.end()
            {
                return true;
            }
        }
    }
    for (_, node) in parsed.ast().statements().iter() {
        if matches!(
            node.payload(),
            Statement::While { .. } | Statement::For { .. }
        ) {
            let s = node.span();
            if limit_span.start() <= s.start()
                && s.end() <= limit_span.end()
                && s.start() <= ref_span.start()
                && ref_span.end() <= s.end()
            {
                return true;
            }
        }
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn is_dependency_safe(
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    init_span: Span,
    after_decl_byte: usize,
    max_ref_end: usize,
) -> bool {
    let mut dep_names: BTreeSet<&str> = BTreeSet::new();
    let mut dep_syms: BTreeSet<UnitSymbolId> = BTreeSet::new();
    for r in names.references() {
        if r.source_unit() != source_unit || r.span().source_id() != source_id {
            continue;
        }
        let rs = r.span();
        if init_span.start() <= rs.start() && rs.end() <= init_span.end() && rs.end() <= text.len()
        {
            dep_names.insert(&text[rs.start()..rs.end()]);
            if let UnitReferenceTarget::Symbol(sym) = r.target() {
                dep_syms.insert(*sym);
            }
        }
    }
    if dep_names.is_empty() {
        return true;
    }

    // Reject if any intervening local variable shadows one of the initializer's dependencies.
    for (_, item_node) in parsed.ast().items().iter() {
        if let Item::Variable {
            name: NameMarker::Present(ns),
            ..
        } = *item_node.payload()
            && ns.source_id() == source_id
            && ns.start() >= after_decl_byte
            && ns.end() <= max_ref_end
            && ns.end() <= text.len()
            && dep_names.contains(&text[ns.start()..ns.end()])
        {
            return false;
        }
    }

    // Reject if any referenced symbol is assigned to or passed `&inout` between decl and last use.
    for (_, expr_node) in parsed.ast().expressions().iter() {
        let es = expr_node.span();
        if es.source_id() != source_id || es.start() < after_decl_byte || es.end() > max_ref_end {
            continue;
        }
        match expr_node.payload() {
            Expression::Assignment { target, .. } => {
                if let Ok(tn) = parsed.ast().expressions().get(*target)
                    && span_mentions_dep_sym(names, source_unit, tn.span(), &dep_syms)
                {
                    return false;
                }
            }
            Expression::Call { arguments, .. } => {
                for arg in arguments {
                    if matches!(arg.mode_marker, Some(ParameterModeMarker::Inout(_)))
                        && let Ok(vn) = parsed.ast().expressions().get(arg.value)
                        && span_mentions_dep_sym(names, source_unit, vn.span(), &dep_syms)
                    {
                        return false;
                    }
                }
            }
            _ => {}
        }
    }
    true
}

fn span_mentions_dep_sym(
    names: &CompilationUnitNames,
    source_unit: SourceUnitId,
    span: Span,
    dep_syms: &BTreeSet<UnitSymbolId>,
) -> bool {
    names.references().iter().any(|r| {
        r.source_unit() == source_unit
            && span.start() <= r.span().start()
            && r.span().end() <= span.end()
            && matches!(r.target(), UnitReferenceTarget::Symbol(sym) if dep_syms.contains(sym))
    })
}

fn expr_needs_parens_in_tight_context(parsed: &ParsedFile, mut expr_id: ExpressionId) -> bool {
    while let Ok(node) = parsed.ast().expressions().get(expr_id) {
        match node.payload() {
            Expression::Group { expression } => expr_id = *expression,
            Expression::Binary { .. }
            | Expression::Prefix { .. }
            | Expression::Cast { .. }
            | Expression::TypeTest { .. }
            | Expression::If { .. }
            | Expression::When { .. }
            | Expression::Lambda { .. } => return true,
            _ => return false,
        }
    }
    false
}

fn use_requires_parens(parsed: &ParsedFile, ref_span: Span) -> bool {
    let exprs = parsed.ast().expressions();
    let Some(ref_id) = exprs.iter().find_map(|(id, n)| {
        (n.span() == ref_span && matches!(n.payload(), Expression::Name)).then_some(id)
    }) else {
        return false;
    };
    for (_, node) in exprs.iter() {
        match node.payload() {
            Expression::Binary { left, right, .. } if *left == ref_id || *right == ref_id => {
                return true;
            }
            Expression::Prefix { operand, .. } if *operand == ref_id => return true,
            Expression::Member { receiver, .. } if *receiver == ref_id => return true,
            Expression::Call { callee, .. } if *callee == ref_id => return true,
            Expression::Cast { expression, .. } | Expression::TypeTest { expression, .. }
                if *expression == ref_id =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}
