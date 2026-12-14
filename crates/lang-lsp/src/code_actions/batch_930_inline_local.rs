//! SPEC-0392 §930: 语义安全的 `Inline local variable`（`REFACTOR_INLINE`）。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{CompilationUnitNames, SourceUnitId, UnitReferenceTarget, UnitSymbolId},
    parser::{
        BinaryOperator, Expression, Item, LiteralKind, NameMarker, ParsedFile, Statement,
        StringPart, VariableKind,
    },
    source::{SourceId, SourceMap, Span},
    type_checking::{CompilationUnitTypes, UnitExpressionId},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{build_single_file_edits, ranges_overlap};
use crate::{
    navigation_extras::collect_assignment_write_spans,
    position_adapter::{PositionMappingError, span_range, utf16_position},
};

/// 为与 `requested_range` 重叠且满足语义安全条件的局部 `val` 声明提供 `Inline local variable`。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_inline_local_actions(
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
    let Some(unit_names) = names
        .source_units()
        .iter()
        .find(|u| u.source_unit() == source_unit)
    else {
        return Ok(());
    };
    let write_spans = collect_assignment_write_spans(Some(parsed), Some(typed), source_unit);
    let written_syms: BTreeSet<UnitSymbolId> = names
        .references()
        .iter()
        .filter(|r| {
            r.source_unit() == source_unit
                && write_spans.contains(&(r.span().start(), r.span().end()))
        })
        .filter_map(|r| match r.target() {
            UnitReferenceTarget::Symbol(sym) => Some(*sym),
            _ => None,
        })
        .collect();

    // Collect all `var` local/item symbols in this file so we never inline an expression
    // reading a mutable variable that could be mutated before a use site.
    let mut mutable_syms: BTreeSet<UnitSymbolId> = written_syms.clone();
    for (_, item_node) in parsed.ast().items().iter() {
        if let Item::Variable {
            kind: VariableKind::Var,
            name: NameMarker::Present(nspan),
            ..
        } = item_node.payload()
            && let Some(sym) = unit_names
                .resolution()
                .symbols()
                .iter()
                .find(|s| s.span() == *nspan)
        {
            mutable_syms.insert(UnitSymbolId::new(source_unit, sym.id()));
        }
    }

    for (stmt_id, stmt_node) in parsed.ast().statements().iter() {
        let Statement::LocalVariable { declaration } = stmt_node.payload() else {
            continue;
        };
        let stmt_range = span_range(sources, stmt_node.span())?;
        if !ranges_overlap(stmt_range, requested_range) {
            continue;
        }
        let Ok(item_node) = parsed.ast().items().get(*declaration) else {
            continue;
        };
        let Item::Variable {
            kind: VariableKind::Val,
            name: NameMarker::Present(name_span),
            type_ref,
            initializer,
            ..
        } = item_node.payload()
        else {
            continue;
        };
        let Ok(init_node) = parsed.ast().expressions().get(*initializer) else {
            continue;
        };
        if matches!(
            init_node.payload(),
            Expression::Error | Expression::Literal(LiteralKind::Null)
        ) {
            continue;
        }
        let Some(local_sym) = unit_names
            .resolution()
            .symbols()
            .iter()
            .find(|s| s.span() == *name_span)
        else {
            continue;
        };
        let target_sym = UnitSymbolId::new(source_unit, local_sym.id());

        // Type-preservation guard: if explicitly typed, require exact match with initializer type.
        if type_ref.is_some() {
            let sym_ty = typed.symbol_type(target_sym);
            let init_ty = typed.expression_type(UnitExpressionId::new(source_unit, *initializer));
            if sym_ty.is_none() || sym_ty != init_ty {
                continue;
            }
        }

        // Gather all references to `target_sym`.
        let use_spans: Vec<Span> = names
            .references()
            .iter()
            .filter(|r| {
                r.source_unit() == source_unit
                    && r.span() != *name_span
                    && matches!(r.target(), UnitReferenceTarget::Symbol(s) if *s == target_sym)
            })
            .map(|r| r.span())
            .collect();
        if use_spans.is_empty() {
            continue;
        }

        // Reject if any use is written to (defensive).
        if use_spans
            .iter()
            .any(|s| write_spans.contains(&(s.start(), s.end())))
        {
            continue;
        }

        // Locate enclosing statement container and declaration index.
        let Some((container_elements, decl_idx)) = find_enclosing_elements(parsed, stmt_id) else {
            continue;
        };

        // Check all symbol references inside `init_node.span()`.
        let init_span = init_node.span();
        let init_refs: Vec<(Span, UnitSymbolId)> = names
            .references()
            .iter()
            .filter(|r| {
                r.source_unit() == source_unit
                    && r.span().start() >= init_span.start()
                    && r.span().end() <= init_span.end()
            })
            .filter_map(|r| match r.target() {
                UnitReferenceTarget::Symbol(sym) => Some((r.span(), *sym)),
                _ => None,
            })
            .collect();

        // Mutation guard: reject if initializer reads any mutable or assigned symbol.
        if init_refs.iter().any(|(_, sym)| mutable_syms.contains(sym)) {
            continue;
        }

        // Shadowing guard: reject if any referenced identifier is shadowed at any use site.
        if has_shadowing_at_uses(
            parsed,
            unit_names,
            source_unit,
            text,
            stmt_node.span(),
            &init_refs,
            &use_spans,
        ) {
            continue;
        }

        // Purity / side-effect / loop-capture guard.
        let pure = is_pure_expr(parsed, *initializer);
        if !pure {
            if use_spans.len() != 1 {
                continue;
            }
            let Some(&next_stmt_id) = container_elements.get(decl_idx + 1) else {
                continue;
            };
            let Ok(next_stmt) = parsed.ast().statements().get(next_stmt_id) else {
                continue;
            };
            let use_span = use_spans[0];
            if use_span.start() < next_stmt.span().start()
                || use_span.end() > next_stmt.span().end()
            {
                continue;
            }
            if is_inside_conditional_or_loop(parsed, next_stmt.span(), use_span) {
                continue;
            }
        }

        // Compute full-line removal span for the declaration.
        let Some((rm_start, rm_end)) = standalone_line_offsets(text, stmt_node.span()) else {
            continue;
        };
        let Some(init_text) = text.get(init_span.start()..init_span.end()) else {
            continue;
        };
        let init_trimmed = init_text.trim();
        let compound = needs_parens_when_embedded(parsed, *initializer);

        let mut edits = Vec::with_capacity(use_spans.len() + 1);
        edits.push(TextEdit::new(
            Range::new(
                utf16_position(sources, source_id, rm_start)?,
                utf16_position(sources, source_id, rm_end)?,
            ),
            String::new(),
        ));
        for use_span in &use_spans {
            let replacement = if compound && is_embedded_operand(parsed, *use_span) {
                format!("({init_trimmed})")
            } else {
                init_trimmed.to_owned()
            };
            edits.push(TextEdit::new(span_range(sources, *use_span)?, replacement));
        }

        let edit = build_single_file_edits(uri, doc_version, edits, supports_document_changes);
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: "Inline local variable".to_owned(),
            kind: Some(CodeActionKind::REFACTOR_INLINE),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }
    Ok(())
}

fn find_enclosing_elements(
    parsed: &ParsedFile,
    target: StatementId,
) -> Option<(&[StatementId], usize)> {
    for (_, node) in parsed.ast().statements().iter() {
        let elems = match node.payload() {
            Statement::Block { elements }
            | Statement::ControlBody { elements }
            | Statement::LambdaBody { elements } => elements.as_slice(),
            _ => continue,
        };
        if let Some(pos) = elems.iter().position(|id| *id == target) {
            return Some((elems, pos));
        }
    }
    None
}

fn has_shadowing_at_uses(
    parsed: &ParsedFile,
    unit_names: &lang_frontend::name_resolution::SourceUnitNames,
    source_unit: SourceUnitId,
    text: &str,
    decl_span: Span,
    init_refs: &[(Span, UnitSymbolId)],
    use_spans: &[Span],
) -> bool {
    for (ref_span, orig_sym) in init_refs {
        let Some(ref_name) = text.get(ref_span.start()..ref_span.end()) else {
            continue;
        };
        for sym in unit_names.resolution().symbols() {
            if sym.name() != ref_name {
                continue;
            }
            let cand_sym = UnitSymbolId::new(source_unit, sym.id());
            if cand_sym == *orig_sym {
                continue;
            }
            let sym_span = sym.span();
            // Check if this different symbol with the same name is declared in a scope
            // that encloses any use site (and after the original `val` declaration).
            for use_span in use_spans {
                if sym_span.start() < use_span.start()
                    && scope_of_symbol_encloses(parsed, sym_span, *use_span)
                    && !scope_of_symbol_encloses(parsed, sym_span, decl_span)
                {
                    return true;
                }
            }
        }
    }
    false
}

fn scope_of_symbol_encloses(parsed: &ParsedFile, sym_span: Span, target_span: Span) -> bool {
    // Find innermost block/control/lambda/for statement containing `sym_span`.
    let scope_span = parsed
        .ast()
        .statements()
        .iter()
        .filter(|(_, node)| {
            matches!(
                node.payload(),
                Statement::Block { .. }
                    | Statement::ControlBody { .. }
                    | Statement::LambdaBody { .. }
                    | Statement::For { .. }
            ) && node.span().start() <= sym_span.start()
                && sym_span.end() <= node.span().end()
        })
        .min_by_key(|(_, node)| node.span().len())
        .map(|(_, node)| node.span());

    scope_span.is_some_and(|s| s.start() <= target_span.start() && target_span.end() <= s.end())
}

fn is_pure_expr(parsed: &ParsedFile, expr_id: ExpressionId) -> bool {
    let Ok(node) = parsed.ast().expressions().get(expr_id) else {
        return false;
    };
    match node.payload() {
        Expression::Name | Expression::This | Expression::Literal(_) => true,
        Expression::Group { expression } => is_pure_expr(parsed, *expression),
        Expression::Prefix { operand, .. } => is_pure_expr(parsed, *operand),
        Expression::Member { receiver, .. } => is_pure_expr(parsed, *receiver),
        Expression::Binary { left, right, .. } => {
            is_pure_expr(parsed, *left) && is_pure_expr(parsed, *right)
        }
        Expression::String { parts } => parts.iter().all(|part| match part {
            StringPart::Text(_) => true,
            StringPart::Interpolation { expression, .. } => is_pure_expr(parsed, *expression),
            StringPart::Error(_) => false,
        }),
        _ => false,
    }
}

fn is_inside_conditional_or_loop(parsed: &ParsedFile, outer_span: Span, use_span: Span) -> bool {
    for (_, stmt) in parsed.ast().statements().iter() {
        let s = stmt.span();
        if s.start() < outer_span.start() || s.end() > outer_span.end() {
            continue;
        }
        if matches!(
            stmt.payload(),
            Statement::For { .. } | Statement::While { .. } | Statement::Loop { .. }
        ) && s.start() <= use_span.start()
            && use_span.end() <= s.end()
        {
            return true;
        }
    }
    for (_, expr) in parsed.ast().expressions().iter() {
        let s = expr.span();
        if s.start() < outer_span.start() || s.end() > outer_span.end() {
            continue;
        }
        if s.start() > use_span.start() || use_span.end() > s.end() {
            continue;
        }
        match expr.payload() {
            Expression::Lambda { .. } | Expression::If { .. } | Expression::When { .. } => {
                return true;
            }
            Expression::Binary {
                operator:
                    BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr | BinaryOperator::Elvis,
                right,
                ..
            } => {
                if let Ok(rnode) = parsed.ast().expressions().get(*right)
                    && rnode.span().start() <= use_span.start()
                    && use_span.end() <= rnode.span().end()
                {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn needs_parens_when_embedded(parsed: &ParsedFile, expr_id: ExpressionId) -> bool {
    let Ok(node) = parsed.ast().expressions().get(expr_id) else {
        return true;
    };
    matches!(
        node.payload(),
        Expression::Binary { .. }
            | Expression::Prefix { .. }
            | Expression::Cast { .. }
            | Expression::TypeTest { .. }
            | Expression::If { .. }
            | Expression::When { .. }
    )
}

fn is_embedded_operand(parsed: &ParsedFile, use_span: Span) -> bool {
    let Some(use_expr_id) = parsed
        .ast()
        .expressions()
        .iter()
        .find(|(_, n)| n.span() == use_span && matches!(n.payload(), Expression::Name))
        .map(|(id, _)| id)
    else {
        return false;
    };
    parsed
        .ast()
        .expressions()
        .iter()
        .any(|(_, node)| match node.payload() {
            Expression::Binary { left, right, .. } => *left == use_expr_id || *right == use_expr_id,
            Expression::Prefix { operand, .. } => *operand == use_expr_id,
            Expression::Member { receiver, .. } => *receiver == use_expr_id,
            Expression::Call { callee, .. } => *callee == use_expr_id,
            Expression::Index { receiver, .. } => *receiver == use_expr_id,
            Expression::Cast { expression, .. } | Expression::TypeTest { expression, .. } => {
                *expression == use_expr_id
            }
            _ => false,
        })
}

fn standalone_line_offsets(text: &str, stmt_span: Span) -> Option<(usize, usize)> {
    let line_start = text[..stmt_span.start()]
        .rfind('\n')
        .map_or(0, |idx| idx + 1);
    if !text[line_start..stmt_span.start()]
        .bytes()
        .all(|b| b == b' ' || b == b'\t')
    {
        return None;
    }
    let tail = &text[stmt_span.end()..];
    let after_ws = tail
        .bytes()
        .take_while(|b| *b == b' ' || *b == b'\t')
        .count();
    let rest = &tail[after_ws..];
    let end = if rest.starts_with("\r\n") {
        stmt_span.end() + after_ws + 2
    } else if rest.starts_with('\n') {
        stmt_span.end() + after_ws + 1
    } else if rest.is_empty() {
        stmt_span.end() + after_ws
    } else {
        return None;
    };
    Some((line_start, end))
}
