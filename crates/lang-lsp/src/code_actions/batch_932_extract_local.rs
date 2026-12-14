//! SPEC-0392 §932: 语义安全的 `Extract local variable` 重构（`CodeActionKind::REFACTOR_EXTRACT`）。
//!
//! 仅当选区精确匹配一个非平凡、非 `Unit`/`Nothing` 表达式，且提升到最近块级语句前不会跨越短路求值、
//! 空安全调用、条件分支、循环、lambda、求值顺序或所有权/可变位置边界时提供；自动选择不与当前文件符号冲突的局部变量名。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{CompilationUnitNames, SourceUnitId},
    parser::{
        BinaryOperator, Expression, Item, LiteralKind, ParameterModeMarker, ParsedFile, Statement,
    },
    source::{SourceId, SourceMap, Span},
    type_checking::{
        BuiltinType, CompilationUnitTypes, ParameterMode, UnitExpressionId, UnitTypeKind,
    },
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Position, Range, TextEdit, Uri};

use super::{build_single_file_edits, type_may_have_deinit};
use crate::{
    completion::intrinsic_members::is_copyable_type,
    definition::callable_signature_for_target,
    position_adapter::{PositionMappingError, span_range, utf16_position},
};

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

    // Guard: never hoist an expression past earlier side-effecting subexpressions in the same statement.
    if hoisting_reorders_side_effects(parsed, source_id, stmt_span, expr_span) {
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

fn span_contains(outer: Span, inner: Span) -> bool {
    outer.source_id() == inner.source_id()
        && outer.start() <= inner.start()
        && inner.end() <= outer.end()
}

fn is_extractable_expression(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    source_id: SourceId,
    expr_id: ExpressionId,
    expr_span: Span,
) -> bool {
    let exprs = parsed.ast().expressions();
    let Ok(expr_node) = exprs.get(expr_id) else {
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
            | Expression::Literal(LiteralKind::Null)
            | Expression::Lambda { .. }
    ) {
        return false;
    }

    // Reject if the expression is a call callee, lies inside any assignment target, or lies
    // inside an `&arg` (`inout`) call argument.
    for (_, node) in exprs.iter() {
        match node.payload() {
            Expression::Call {
                callee, arguments, ..
            } => {
                if *callee == expr_id {
                    return false;
                }
                for arg in arguments {
                    if matches!(arg.mode_marker, Some(ParameterModeMarker::Inout(_)))
                        && let Ok(arg_node) = exprs.get(arg.value)
                        && span_contains(arg_node.span(), expr_span)
                    {
                        return false;
                    }
                }
            }
            Expression::Assignment { target, .. } => {
                if let Ok(target_node) = exprs.get(*target)
                    && span_contains(target_node.span(), expr_span)
                {
                    return false;
                }
            }
            _ => {}
        }
    }

    // Reject if the expression lies inside the receiver of an `inout`-receiver call or mutating
    // container intrinsic.
    if is_inside_mutating_receiver(typed, parsed, source_unit, expr_span) {
        return false;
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
    let Some(ty_kind) = typed.types().get(ty_id) else {
        return false;
    };
    if matches!(
        ty_kind,
        UnitTypeKind::Error
            | UnitTypeKind::Deferred(_)
            | UnitTypeKind::Builtin(BuiltinType::Unit | BuiltinType::Nothing)
    ) {
        return false;
    }

    // Contextual literal guard: extracting `1` when expected type is `Long` (or float literal
    // when expected type is not `Double`) changes its inferred type in `val value = 1`.
    match expr_node.payload() {
        Expression::Literal(LiteralKind::Integer(_))
            if !matches!(
                ty_kind,
                UnitTypeKind::Builtin(BuiltinType::Int) | UnitTypeKind::IntegerLiteral(_)
            ) =>
        {
            return false;
        }
        Expression::Literal(LiteralKind::Float(_))
            if !matches!(ty_kind, UnitTypeKind::Builtin(BuiltinType::Double)) =>
        {
            return false;
        }
        _ => {}
    }

    // Resource destruction-order guard (§930–932): extracting a resource (or unproved generic
    // resource) turns a statement-scoped temporary into a block-scoped named local, delaying `deinit`.
    if type_may_have_deinit(typed, ty_id) {
        return false;
    }

    // Ownership guard: extracting a non-Copyable field/index place (e.g. `o.inner`) attempts to
    // move out of a borrowed receiver (`L0133`).
    if matches!(
        expr_node.payload(),
        Expression::Member { .. } | Expression::Index { .. }
    ) && !is_copyable_type(ty_id, typed)
    {
        return false;
    }

    // Reject expressions containing control-flow exits, assignments, or syntax errors.
    for (_, node) in exprs.iter() {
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

fn is_inside_mutating_receiver(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    expr_span: Span,
) -> bool {
    let exprs = parsed.ast().expressions();
    for call in typed.calls() {
        if call.expression().source_unit() != source_unit {
            continue;
        }
        let Some(callable) = callable_signature_for_target(typed, call.target()) else {
            continue;
        };
        if callable.receiver().map(|r| r.mode()) != Some(ParameterMode::Inout) {
            continue;
        }
        let Ok(call_node) = exprs.get(call.expression().expression()) else {
            continue;
        };
        let Expression::Call { mut callee, .. } = *call_node.payload() else {
            continue;
        };
        while let Ok(callee_node) = exprs.get(callee) {
            match callee_node.payload() {
                Expression::Group { expression } => callee = *expression,
                Expression::Member { receiver, .. } => {
                    if let Ok(recv_node) = exprs.get(*receiver)
                        && span_contains(recv_node.span(), expr_span)
                    {
                        return true;
                    }
                    break;
                }
                _ => break,
            }
        }
    }
    for recv in typed
        .container_appends()
        .iter()
        .map(|d| d.receiver())
        .chain(typed.container_clears().iter().map(|d| d.receiver()))
        .chain(typed.container_remove_ats().iter().map(|d| d.receiver()))
        .chain(typed.container_remove_lasts().iter().map(|d| d.receiver()))
        .chain(typed.container_remove_firsts().iter().map(|d| d.receiver()))
        .chain(typed.container_insert_ats().iter().map(|d| d.receiver()))
        .chain(typed.map_puts().iter().map(|d| d.receiver()))
        .chain(typed.map_removes().iter().map(|d| d.receiver()))
    {
        if recv.source_unit() == source_unit
            && let Ok(recv_node) = exprs.get(recv.expression())
            && span_contains(recv_node.span(), expr_span)
        {
            return true;
        }
    }
    false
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
            Expression::Index { receiver, index }
                if expr_contains_safe_member(parsed, *receiver)
                    && exprs
                        .get(*index)
                        .is_ok_and(|idx_node| span_contains(idx_node.span(), expr_span)) =>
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

fn hoisting_reorders_side_effects(
    parsed: &ParsedFile,
    source_id: SourceId,
    stmt_span: Span,
    expr_span: Span,
) -> bool {
    let exprs = parsed.ast().expressions();
    let mut extracted_has_effects = false;
    let mut extracted_observes_state = false;
    for (_, node) in exprs.iter() {
        let sp = node.span();
        if sp.source_id() != source_id
            || sp.start() < expr_span.start()
            || sp.end() > expr_span.end()
        {
            continue;
        }
        match node.payload() {
            Expression::Call { .. }
            | Expression::Propagate { .. }
            | Expression::NonNullAssert { .. }
            | Expression::Binary {
                operator: BinaryOperator::Divide | BinaryOperator::Remainder,
                ..
            } => {
                extracted_has_effects = true;
                extracted_observes_state = true;
            }
            Expression::Member { .. } | Expression::Index { .. } => {
                extracted_observes_state = true;
            }
            _ => {}
        }
    }
    if !extracted_has_effects && !extracted_observes_state {
        return false;
    }

    // Callees of calls wrapping `expr_span` are call targets, not independent side-effect siblings
    // when they are plain identifiers (e.g. `foo(bar())`).
    let mut wrapping_callees: Vec<ExpressionId> = Vec::new();
    for (_, node) in exprs.iter() {
        let sp = node.span();
        if sp.source_id() == source_id
            && sp.start() >= stmt_span.start()
            && sp.end() <= stmt_span.end()
            && sp.start() <= expr_span.start()
            && expr_span.end() <= sp.end()
            && let Expression::Call { callee, .. } = node.payload()
        {
            wrapping_callees.push(*callee);
        }
    }

    for (id, node) in exprs.iter() {
        let sp = node.span();
        if sp.source_id() != source_id
            || sp.start() < stmt_span.start()
            || sp.end() > expr_span.start()
        {
            continue;
        }
        if wrapping_callees.contains(&id) && matches!(node.payload(), Expression::Name) {
            continue;
        }
        let earlier_has_effects = matches!(
            node.payload(),
            Expression::Call { .. }
                | Expression::Assignment { .. }
                | Expression::Propagate { .. }
                | Expression::NonNullAssert { .. }
                | Expression::Binary {
                    operator: BinaryOperator::Divide | BinaryOperator::Remainder,
                    ..
                }
        );
        let earlier_reads_state = matches!(
            node.payload(),
            Expression::Name | Expression::Member { .. } | Expression::Index { .. }
        );
        if (extracted_observes_state && earlier_has_effects)
            || (extracted_has_effects && (earlier_has_effects || earlier_reads_state))
        {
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
            }
            | Expression::Index { receiver, .. } => expr_id = *receiver,
            Expression::Call { callee, .. } => expr_id = *callee,
            Expression::Group { expression } => expr_id = *expression,
            Expression::NonNullAssert { operand, .. } => expr_id = *operand,
            Expression::Propagate { value, .. } => expr_id = *value,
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
