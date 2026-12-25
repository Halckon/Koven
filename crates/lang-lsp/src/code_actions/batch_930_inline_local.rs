//! SPEC-0392 §930: 语义安全的 `Inline local variable`（`REFACTOR_INLINE`）。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{CompilationUnitNames, SourceUnitId, UnitReferenceTarget, UnitSymbolId},
    parser::{
        BinaryOperator, Expression, Item, LiteralKind, NameMarker, ParameterModeMarker, ParsedFile,
        Statement, StringPart, VariableKind,
    },
    source::{SourceId, SourceMap, Span},
    type_checking::{CompilationUnitTypes, UnitExpressionId},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{
    build_single_file_edits,
    equivalence_guards::{
        annotation_is_redundant, contains_checked_arithmetic, is_checked_arithmetic,
    },
    ranges_overlap, type_may_have_deinit,
};
use crate::{
    completion::intrinsic_members::is_copyable_type,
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

    // Collect all `var` local/item symbols, `inout` parameters, and symbols passed via `&arg`
    // or mutated through field/index assignment roots, plus all `var` field names in this file.
    let mut mutable_syms: BTreeSet<UnitSymbolId> = written_syms.clone();
    let mut mutable_field_names: BTreeSet<String> = BTreeSet::new();
    for (_, item_node) in parsed.ast().items().iter() {
        match item_node.payload() {
            Item::Variable {
                kind: VariableKind::Var,
                name: NameMarker::Present(nspan),
                ..
            } => {
                if let Some(sym) = unit_names
                    .resolution()
                    .symbols()
                    .iter()
                    .find(|s| s.span() == *nspan)
                {
                    mutable_syms.insert(UnitSymbolId::new(source_unit, sym.id()));
                }
                if let Some(fname) = text.get(nspan.start()..nspan.end()) {
                    mutable_field_names.insert(fname.to_owned());
                }
            }
            Item::Function { parameters, .. } => {
                for param in parameters {
                    if matches!(param.mode_marker, Some(ParameterModeMarker::Inout(_)))
                        && let NameMarker::Present(nspan) = param.name
                        && let Some(sym) = unit_names
                            .resolution()
                            .symbols()
                            .iter()
                            .find(|s| s.span() == nspan)
                    {
                        mutable_syms.insert(UnitSymbolId::new(source_unit, sym.id()));
                    }
                }
            }
            Item::Classifier(decl) => {
                if let Some(ctor) = &decl.primary_constructor {
                    for field in &ctor.fields {
                        if field.kind == VariableKind::Var
                            && let NameMarker::Present(nspan) = field.name
                            && let Some(fname) = text.get(nspan.start()..nspan.end())
                        {
                            mutable_field_names.insert(fname.to_owned());
                        }
                    }
                }
            }
            _ => {}
        }
    }
    for (_, expr_node) in parsed.ast().expressions().iter() {
        match expr_node.payload() {
            Expression::Assignment { target, .. } => {
                if let Some(root_span) = place_root_span(parsed, *target) {
                    insert_ref_symbol_at(names, source_unit, root_span, &mut mutable_syms);
                }
            }
            Expression::Call { arguments, .. } => {
                for arg in arguments {
                    if matches!(arg.mode_marker, Some(ParameterModeMarker::Inout(_)))
                        && let Some(root_span) = place_root_span(parsed, arg.value)
                    {
                        insert_ref_symbol_at(names, source_unit, root_span, &mut mutable_syms);
                    }
                }
            }
            _ => {}
        }
    }

    for (stmt_id, stmt_node) in parsed.ast().statements().iter() {
        let Statement::LocalVariable { declaration } = stmt_node.payload() else {
            continue;
        };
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

        // Gather all references to `target_sym`.
        let mut use_spans: Vec<Span> = names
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
        use_spans.sort_by_key(|span| span.start());

        // 光标位于声明或任一引用处时触发。
        let on_declaration =
            ranges_overlap(span_range(sources, stmt_node.span())?, requested_range);
        let mut triggered = on_declaration;
        for use_span in &use_spans {
            triggered |= ranges_overlap(span_range(sources, *use_span)?, requested_range);
        }
        if !triggered {
            continue;
        }

        // 类型保持守卫：显式标注若参与了初始化式的定型，内联到使用处会丢失它。
        if type_ref.is_some()
            && !typed.symbol_type(target_sym).is_some_and(|symbol_type| {
                annotation_is_redundant(typed, parsed, source_unit, *initializer, symbol_type)
            })
        {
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
        let Some((container_span, container_elements, decl_idx)) =
            find_enclosing_elements(parsed, stmt_id)
        else {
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

        let is_simple_name = matches!(init_node.payload(), Expression::Name | Expression::This);

        // Smart-cast / flow-narrowing guard: Koven narrows local names (e.g. `if (x != null)`),
        // not member accesses or compound expressions.
        if !is_simple_name && any_use_participates_in_narrowing(parsed, &use_spans) {
            continue;
        }

        // Resource destruction-order guard (§930–932): refuse inlining when the local's type
        // may hold `deinit` or compiler resources (converting named resource to temporary drops early).
        let Some(init_ty) = typed.expression_type(UnitExpressionId::new(source_unit, *initializer))
        else {
            continue;
        };
        if type_may_have_deinit(typed, init_ty) {
            continue;
        }

        // Non-Copyable / move-only guard: duplicating or looping a non-Copyable non-name
        // initializer duplicates allocations or triggers move errors (L0131).
        if !is_simple_name
            && !is_copyable_type(init_ty, typed)
            && (use_spans.len() > 1
                || use_spans
                    .iter()
                    .any(|u| is_inside_loop_or_lambda(parsed, container_span, *u)))
        {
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

        // Purity / side-effect / evaluation-order / loop-capture guard.
        let pure = is_pure_expr(parsed, text, &mutable_field_names, *initializer);
        // 整数运算没有副作用但可能 abort：首个使用点必须紧接声明且无条件求值，此后重复求值
        // 不会再新增 abort，因此允许多处使用。
        if !pure || contains_checked_arithmetic(typed, parsed, source_unit, init_span) {
            if !pure && use_spans.len() != 1 {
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
            if has_earlier_effectful_sibling(
                typed,
                parsed,
                names,
                source_unit,
                &mutable_syms,
                next_stmt.span(),
                use_span,
            ) {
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
            // 引用处常与另一条 `val` 声明重叠，标题带变量名以区分。
            title: if on_declaration {
                "Inline local variable".to_owned()
            } else {
                format!("Inline variable '{}'", local_sym.name())
            },
            kind: Some(CodeActionKind::REFACTOR_INLINE),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }
    Ok(())
}

fn place_root_span(parsed: &ParsedFile, mut expr_id: ExpressionId) -> Option<Span> {
    let exprs = parsed.ast().expressions();
    loop {
        let node = exprs.get(expr_id).ok()?;
        match node.payload() {
            Expression::Group { expression } => expr_id = *expression,
            Expression::Member { receiver, .. } | Expression::Index { receiver, .. } => {
                expr_id = *receiver;
            }
            Expression::Name => return Some(node.span()),
            _ => return None,
        }
    }
}

fn insert_ref_symbol_at(
    names: &CompilationUnitNames,
    source_unit: SourceUnitId,
    span: Span,
    out: &mut BTreeSet<UnitSymbolId>,
) {
    for r in names.references() {
        if r.source_unit() == source_unit
            && r.span() == span
            && let UnitReferenceTarget::Symbol(sym) = r.target()
        {
            out.insert(*sym);
        }
    }
}

fn find_enclosing_elements(
    parsed: &ParsedFile,
    target: StatementId,
) -> Option<(Span, &[StatementId], usize)> {
    for (_, node) in parsed.ast().statements().iter() {
        let elems = match node.payload() {
            Statement::Block { elements }
            | Statement::ControlBody { elements }
            | Statement::LambdaBody { elements } => elements.as_slice(),
            _ => continue,
        };
        if let Some(pos) = elems.iter().position(|id| *id == target) {
            return Some((node.span(), elems, pos));
        }
    }
    None
}

fn any_use_participates_in_narrowing(parsed: &ParsedFile, use_spans: &[Span]) -> bool {
    let exprs = parsed.ast().expressions();
    let use_ids: Vec<ExpressionId> = exprs
        .iter()
        .filter(|(_, n)| matches!(n.payload(), Expression::Name) && use_spans.contains(&n.span()))
        .map(|(id, _)| id)
        .collect();
    if use_ids.is_empty() {
        return false;
    }
    for (_, node) in exprs.iter() {
        match node.payload() {
            Expression::Binary {
                operator: BinaryOperator::Equal | BinaryOperator::NotEqual,
                left,
                right,
                ..
            } => {
                let left_is_null = exprs
                    .get(*left)
                    .is_ok_and(|n| matches!(n.payload(), Expression::Literal(LiteralKind::Null)));
                let right_is_null = exprs
                    .get(*right)
                    .is_ok_and(|n| matches!(n.payload(), Expression::Literal(LiteralKind::Null)));
                if (use_ids.contains(left) && right_is_null)
                    || (use_ids.contains(right) && left_is_null)
                {
                    return true;
                }
            }
            Expression::TypeTest { expression, .. } if use_ids.contains(expression) => {
                return true;
            }
            Expression::When {
                subject: Some(subj),
                ..
            } if use_ids.contains(subj) => {
                return true;
            }
            _ => {}
        }
    }
    false
}

fn is_inside_loop_or_lambda(parsed: &ParsedFile, outer_span: Span, use_span: Span) -> bool {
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
        if matches!(expr.payload(), Expression::Lambda { .. })
            && s.start() <= use_span.start()
            && use_span.end() <= s.end()
        {
            return true;
        }
    }
    false
}

fn has_earlier_effectful_sibling(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    names: &CompilationUnitNames,
    source_unit: SourceUnitId,
    mutable_syms: &BTreeSet<UnitSymbolId>,
    stmt_span: Span,
    use_span: Span,
) -> bool {
    let exprs = parsed.ast().expressions();
    // Collect callees of `Call` expressions that wrap `use_span` (e.g. `foo(x)` where `foo` is
    // merely the target identifier of the call evaluating `x`).
    let mut wrapping_callees: Vec<ExpressionId> = Vec::new();
    for (_, node) in exprs.iter() {
        let sp = node.span();
        if sp.start() >= stmt_span.start()
            && sp.end() <= stmt_span.end()
            && sp.start() <= use_span.start()
            && use_span.end() <= sp.end()
            && let Expression::Call { callee, .. } = node.payload()
        {
            wrapping_callees.push(*callee);
        }
    }

    for (id, node) in exprs.iter() {
        let sp = node.span();
        if sp.start() < stmt_span.start() || sp.end() > use_span.start() {
            continue;
        }
        if wrapping_callees.contains(&id) && matches!(node.payload(), Expression::Name) {
            continue;
        }
        if is_checked_arithmetic(typed, parsed, source_unit, id) {
            return true;
        }
        match node.payload() {
            Expression::Call { .. }
            | Expression::Assignment { .. }
            | Expression::Member { .. }
            | Expression::Index { .. }
            | Expression::NonNullAssert { .. }
            | Expression::Propagate { .. } => return true,
            Expression::Name => {
                let reads_mutable = names.references().iter().any(|r| {
                    r.source_unit() == source_unit
                        && r.span() == sp
                        && matches!(r.target(), UnitReferenceTarget::Symbol(s) if mutable_syms.contains(s))
                });
                if reads_mutable {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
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

fn is_pure_expr(
    parsed: &ParsedFile,
    text: &str,
    mutable_field_names: &BTreeSet<String>,
    expr_id: ExpressionId,
) -> bool {
    let Ok(node) = parsed.ast().expressions().get(expr_id) else {
        return false;
    };
    match node.payload() {
        Expression::Name | Expression::This | Expression::Literal(_) => true,
        Expression::Group { expression } => {
            is_pure_expr(parsed, text, mutable_field_names, *expression)
        }
        Expression::Prefix { operand, .. } => {
            is_pure_expr(parsed, text, mutable_field_names, *operand)
        }
        Expression::Member {
            receiver,
            name_span,
            ..
        } => {
            let field_mutable = text
                .get(name_span.start()..name_span.end())
                .is_none_or(|n| mutable_field_names.contains(n));
            !field_mutable && is_pure_expr(parsed, text, mutable_field_names, *receiver)
        }
        Expression::Binary {
            operator,
            left,
            right,
            ..
        } => {
            !matches!(operator, BinaryOperator::Divide | BinaryOperator::Remainder)
                && is_pure_expr(parsed, text, mutable_field_names, *left)
                && is_pure_expr(parsed, text, mutable_field_names, *right)
        }
        Expression::String { parts } => parts.iter().all(|part| match part {
            StringPart::Text(_) => true,
            StringPart::Interpolation { expression, .. } => {
                is_pure_expr(parsed, text, mutable_field_names, *expression)
            }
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
            Expression::NonNullAssert { operand, .. } => *operand == use_expr_id,
            Expression::Propagate { value, .. } => *value == use_expr_id,
            Expression::CallableReference {
                receiver: Some(receiver),
                ..
            } => *receiver == use_expr_id,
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
