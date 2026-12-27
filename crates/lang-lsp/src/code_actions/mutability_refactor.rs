//! SPEC-0392 §876 局部可变性切换重构：`Convert 'val' to 'var'` 与 `Convert 'var' to 'val'`。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::{ExpressionId, ItemId},
    name_resolution::{SourceUnitId, UnitSymbolId},
    parser::{
        Expression, Item, NameMarker, ParameterModeMarker, ParsedFile, Statement, VariableKind,
    },
    source::{SourceId, Span},
    type_checking::{BuiltinType, CompilationUnitTypes, ParameterMode, UnitTypeKind},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{build_single_file_edit, ranges_overlap};
use crate::{
    navigation_extras::collect_assignment_write_spans,
    position_adapter::{PositionMappingError, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn add_mutability_toggle_refactors(
    snapshot: &UnitAnalysisSnapshot,
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    sources: &lang_frontend::source::SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let local_var_items: Vec<ItemId> = parsed
        .ast()
        .statements()
        .iter()
        .filter_map(|(_, stmt)| match stmt.payload() {
            Statement::LocalVariable { declaration } => Some(*declaration),
            _ => None,
        })
        .collect();
    if local_var_items.is_empty() {
        return Ok(());
    }

    let mut mutated_spans = collect_assignment_write_spans(Some(parsed), Some(typed), source_unit);
    collect_root_mutation_spans(parsed, typed, source_unit, &mut mutated_spans);

    let mut seen_offsets: BTreeSet<usize> = BTreeSet::new();
    for item_id in local_var_items {
        let Ok(node) = parsed.ast().items().get(item_id) else {
            continue;
        };
        let Item::Variable {
            kind,
            name: NameMarker::Present(name_span),
            ..
        } = node.payload()
        else {
            continue;
        };
        if !matches!(kind, VariableKind::Val | VariableKind::Var) {
            continue;
        }
        let item_span = node.span();
        if item_span.source_id() != source_id || !seen_offsets.insert(item_span.start()) {
            continue;
        }

        let (expected_kw, replacement_kw, title) = match kind {
            VariableKind::Val => ("val", "var", "Convert 'val' to 'var'"),
            VariableKind::Var => ("var", "val", "Convert 'var' to 'val'"),
            VariableKind::BorrowVal(_) | VariableKind::BorrowVar(_) => continue,
        };
        let kw_end = item_span.start().saturating_add(expected_kw.len());
        if kw_end > item_span.end() || text.get(item_span.start()..kw_end) != Some(expected_kw) {
            continue;
        }
        let kw_range = Range::new(
            utf16_position(sources, source_id, item_span.start())?,
            utf16_position(sources, source_id, kw_end)?,
        );
        if !ranges_overlap(kw_range, requested_range) {
            continue;
        }
        if is_diverging_or_error_binding(snapshot, typed, source_unit, *name_span) {
            continue;
        }

        if matches!(kind, VariableKind::Var)
            && is_local_var_mutated(snapshot, source_unit, *name_span, &mutated_spans)
        {
            continue;
        }

        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(kw_range, replacement_kw.to_owned()),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: title.to_owned(),
            kind: Some(CodeActionKind::REFACTOR_REWRITE),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }

    Ok(())
}

fn is_diverging_or_error_binding(
    snapshot: &UnitAnalysisSnapshot,
    typed: &CompilationUnitTypes,
    source_unit: SourceUnitId,
    decl_name_span: Span,
) -> bool {
    let Some(unit_names) = snapshot
        .name_snapshot()
        .names()
        .source_units()
        .iter()
        .find(|u| u.source_unit() == source_unit)
    else {
        return false;
    };
    let Some(sym) = unit_names
        .resolution()
        .symbols()
        .iter()
        .find(|s| s.span() == decl_name_span)
    else {
        return false;
    };
    let Some(ty_id) = typed.symbol_type(UnitSymbolId::new(source_unit, sym.id())) else {
        return false;
    };
    matches!(
        typed.types().get(ty_id),
        Some(UnitTypeKind::Builtin(BuiltinType::Nothing) | UnitTypeKind::Error)
    )
}

fn is_local_var_mutated(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    decl_name_span: Span,
    mutated_spans: &BTreeSet<(usize, usize)>,
) -> bool {
    let defs = snapshot.definitions();
    for target in defs.references_at(source_unit, decl_name_span.start(), false) {
        if target.source_unit == source_unit
            && target.span != decl_name_span
            && mutated_spans.contains(&(target.span.start(), target.span.end()))
        {
            return true;
        }
    }
    for &(start, end) in mutated_spans {
        if start == decl_name_span.start() && end == decl_name_span.end() {
            continue;
        }
        if let Some((_, targets)) = defs.entry_at(source_unit, start)
            && targets
                .iter()
                .any(|t| t.source_unit == source_unit && t.span == decl_name_span)
        {
            return true;
        }
    }
    false
}

/// 沿成员/下标链向上追踪根局部绑定，确保 `box.field = 1` 等写入也阻止 `var` -> `val`。
fn collect_root_mutation_spans(
    parsed: &ParsedFile,
    typed: &CompilationUnitTypes,
    source_unit: SourceUnitId,
    writes: &mut BTreeSet<(usize, usize)>,
) {
    for (_, node) in parsed.ast().expressions().iter() {
        match node.payload() {
            &Expression::Assignment { target, .. } => {
                record_root_name(parsed, target, writes);
            }
            Expression::Call { arguments, .. } => {
                for arg in arguments {
                    if matches!(arg.mode_marker, Some(ParameterModeMarker::Inout(_))) {
                        record_root_name(parsed, arg.value, writes);
                    }
                }
            }
            _ => {}
        }
    }
    for call in typed.calls() {
        if call.expression().source_unit() != source_unit {
            continue;
        }
        let Some(callable) = crate::definition::callable_signature_for_target(typed, call.target())
        else {
            continue;
        };
        if callable.receiver().map(|r| r.mode()) != Some(ParameterMode::Inout) {
            continue;
        }
        let Ok(call_node) = parsed
            .ast()
            .expressions()
            .get(call.expression().expression())
        else {
            continue;
        };
        let Expression::Call { mut callee, .. } = *call_node.payload() else {
            continue;
        };
        while let Ok(callee_node) = parsed.ast().expressions().get(callee) {
            match callee_node.payload() {
                Expression::Group { expression } => callee = *expression,
                Expression::Member { receiver, .. } => {
                    record_root_name(parsed, *receiver, writes);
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
        if recv.source_unit() == source_unit {
            record_root_name(parsed, recv.expression(), writes);
        }
    }
}

fn record_root_name(
    parsed: &ParsedFile,
    mut expr_id: ExpressionId,
    writes: &mut BTreeSet<(usize, usize)>,
) {
    while let Ok(node) = parsed.ast().expressions().get(expr_id) {
        match node.payload() {
            Expression::Group { expression } => expr_id = *expression,
            Expression::Member { receiver, .. } | Expression::Index { receiver, .. } => {
                expr_id = *receiver;
            }
            Expression::NonNullAssert { operand, .. } => expr_id = *operand,
            Expression::Name => {
                let s = node.span();
                writes.insert((s.start(), s.end()));
                break;
            }
            _ => break,
        }
    }
}
