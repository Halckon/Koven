//! 显式类型标注重构：添加（`Add explicit type ': T'`）与安全移除（`Remove explicit type annotation`，SPEC-0392 §852）。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{CompilationUnitNames, DeclarationId, Namespace, SourceUnitId, UnitSymbolId},
    parser::{Expression, Item, LiteralKind, NameMarker, ParsedFile},
    source::{SourceId, SourceMap},
    type_checking::{
        BuiltinType, CompilationUnitTypes, UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{build_single_file_edit, format_type_in_scope, ranges_overlap};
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
                let Some(init_ty) =
                    typed.expression_type(UnitExpressionId::new(source_unit, *init_expr_id))
                else {
                    continue;
                };
                if !is_safe_to_remove_explicit_type(parsed, typed, *init_expr_id, init_ty, sym_ty) {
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

fn is_safe_to_remove_explicit_type(
    parsed: &ParsedFile,
    typed: &CompilationUnitTypes,
    init_expr_id: ExpressionId,
    init_ty: UnitTypeId,
    sym_ty: UnitTypeId,
) -> bool {
    if init_ty != sym_ty {
        return false;
    }
    let Some(sym_kind) = typed.types().get(sym_ty) else {
        return false;
    };
    if matches!(
        sym_kind,
        UnitTypeKind::Error
            | UnitTypeKind::Deferred(_)
            | UnitTypeKind::IntegerLiteral(_)
            | UnitTypeKind::Builtin(BuiltinType::Nothing)
    ) {
        return false;
    }

    let mut cur = init_expr_id;
    let init_node = loop {
        let Ok(node) = parsed.ast().expressions().get(cur) else {
            return false;
        };
        if let Expression::Group { expression } = *node.payload() {
            cur = expression;
        } else {
            break node;
        }
    };

    let unwrapped_for_literal = match *init_node.payload() {
        Expression::Prefix { operand, .. } => parsed
            .ast()
            .expressions()
            .get(operand)
            .ok()
            .unwrap_or(init_node),
        _ => init_node,
    };

    match unwrapped_for_literal.payload() {
        Expression::Error | Expression::Lambda { .. } | Expression::Literal(LiteralKind::Null) => {
            return false;
        }
        Expression::Literal(LiteralKind::Integer(_)) => {
            if !matches!(sym_kind, UnitTypeKind::Builtin(BuiltinType::Int)) {
                return false;
            }
        }
        Expression::Literal(LiteralKind::Float(_)) => {
            if !matches!(sym_kind, UnitTypeKind::Builtin(BuiltinType::Double)) {
                return false;
            }
        }
        Expression::Literal(_) if matches!(sym_kind, UnitTypeKind::Nullable(_)) => {
            return false;
        }
        _ => {}
    }

    if matches!(sym_kind, UnitTypeKind::Nullable(_))
        && matches!(
            init_node.payload(),
            Expression::Literal(_) | Expression::Prefix { .. } | Expression::Call { .. }
        )
    {
        return false;
    }

    if let (
        UnitTypeKind::Nominal { arguments, .. } | UnitTypeKind::Intrinsic { arguments, .. },
        Expression::Call {
            arguments: call_args,
            ..
        },
    ) = (sym_kind, init_node.payload())
        && !arguments.is_empty()
        && call_args.is_empty()
    {
        return false;
    }

    true
}
