//! 显式类型标注重构：添加（`Add explicit type ': T'`）与安全移除（`Remove explicit type annotation`，SPEC-0392 §852）。

use std::collections::BTreeSet;

use lang_frontend::{
    name_resolution::{CompilationUnitNames, DeclarationId, Namespace, SourceUnitId, UnitSymbolId},
    parser::{Item, NameMarker, ParsedFile},
    source::{SourceId, SourceMap},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{
    build_single_file_edit, equivalence_guards::annotation_is_redundant, format_type_in_scope,
    ranges_overlap,
};
use crate::{
    position_adapter::{PositionMappingError, span_range},
    scope_query::visible_declarations,
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

/// 为当前范围内未标注或冗余标注类型的 `val`/`var`/`const` 提供添加或安全移除显式类型标注的重构动作。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_type_annotation_refactor_actions(
    snapshot: &UnitAnalysisSnapshot,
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
    let Some(typed) = snapshot.typed() else {
        return Ok(());
    };
    let Some(unit_names) = names
        .source_units()
        .iter()
        .find(|u| u.source_unit() == source_unit)
    else {
        return Ok(());
    };
    let visible_types: Vec<(String, DeclarationId)> =
        visible_declarations(names, Some(parsed), sources, source_unit)
            .into_iter()
            .filter(|(_, d)| d.namespace() == Namespace::Type)
            .map(|(n, d)| (n, d.id()))
            .collect();
    let modified_spans: Vec<(lang_frontend::ast::ItemId, lang_frontend::source::Span)> = parsed
        .ast()
        .items()
        .iter()
        .filter_map(|(_, node)| match node.payload() {
            Item::Modified { declaration, .. } => Some((*declaration, node.span())),
            _ => None,
        })
        .collect();

    let mut seen_add_offsets: BTreeSet<usize> = BTreeSet::new();
    let mut seen_remove_offsets: BTreeSet<usize> = BTreeSet::new();

    for (item_id, node) in parsed.ast().items().iter() {
        let effective_span = modified_spans
            .iter()
            .find_map(|&(id, span)| (id == item_id).then_some(span))
            .unwrap_or_else(|| node.span());

        match node.payload() {
            Item::Variable {
                name: NameMarker::Present(name_span),
                type_ref: None,
                ..
            }
            | Item::Constant {
                name: NameMarker::Present(name_span),
                type_ref: None,
                ..
            } => {
                if name_span.source_id() != source_id || !seen_add_offsets.insert(name_span.start())
                {
                    continue;
                }
                let item_range = span_range(sources, effective_span)?;
                if !ranges_overlap(item_range, requested_range) {
                    continue;
                }
                let Some(sym) = unit_names
                    .resolution()
                    .symbols()
                    .iter()
                    .find(|s| s.span() == *name_span)
                else {
                    continue;
                };
                let Some(ty_id) = typed.symbol_type(UnitSymbolId::new(source_unit, sym.id()))
                else {
                    continue;
                };
                let Some(ty_text) = format_type_in_scope(
                    ty_id,
                    typed,
                    names,
                    source_unit,
                    &visible_types,
                    None,
                    None,
                    false,
                    0,
                ) else {
                    continue;
                };
                let name_end = span_range(sources, *name_span)?.end;
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(Range::new(name_end, name_end), format!(": {ty_text}")),
                    supports_document_changes,
                );
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: format!("Add explicit type ': {ty_text}'"),
                    kind: Some(CodeActionKind::REFACTOR_REWRITE),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
            }
            Item::Variable {
                name: NameMarker::Present(name_span),
                type_ref: Some(type_ref_id),
                initializer: init_expr_id,
                ..
            } => {
                if name_span.source_id() != source_id
                    || !seen_remove_offsets.insert(name_span.start())
                {
                    continue;
                }
                let item_range = span_range(sources, effective_span)?;
                if !ranges_overlap(item_range, requested_range) {
                    continue;
                }
                let Ok(type_ref_node) = parsed.ast().type_refs().get(*type_ref_id) else {
                    continue;
                };
                let type_span = type_ref_node.span();
                if type_span.source_id() != source_id
                    || name_span.end() >= type_span.start()
                    || type_span.end() > text.len()
                    || !text[name_span.end()..type_span.start()].contains(':')
                {
                    continue;
                }
                let Some(sym) = unit_names
                    .resolution()
                    .symbols()
                    .iter()
                    .find(|s| s.span() == *name_span)
                else {
                    continue;
                };
                let Some(sym_ty) = typed.symbol_type(UnitSymbolId::new(source_unit, sym.id()))
                else {
                    continue;
                };
                if !annotation_is_redundant(typed, parsed, source_unit, *init_expr_id, sym_ty) {
                    continue;
                }
                let del_start = span_range(sources, *name_span)?.end;
                let del_end = span_range(sources, type_span)?.end;
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(Range::new(del_start, del_end), String::new()),
                    supports_document_changes,
                );
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: "Remove explicit type annotation".to_owned(),
                    kind: Some(CodeActionKind::REFACTOR_REWRITE),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
            }
            _ => {}
        }
    }

    Ok(())
}
