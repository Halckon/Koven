//! SPEC-0392 §901：`L0133`/`L0138`（从借用参数移出或被 `move` 闭包拥有捕获）QuickFix。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::ItemId,
    name_resolution::{CompilationUnitNames, SourceUnitId, UnitReferenceTarget},
    parser::{ClassifierKind, Item, NameMarker, ParameterModeMarker, ParsedFile, ValueParameter},
    source::{SourceId, SourceMap, Span},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

use super::super::{build_single_file_edit, ranges_overlap};

const MOVE_FROM_BORROWED_CODE: &str = "L0133";
const ILLEGAL_OWNED_CAPTURE_CODE: &str = "L0138";

/// 针对 `L0133` 与 `L0138` 提供将借用函数参数改为 `own` 的确定性 QuickFix。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_borrowed_param_l0133_l0138_quickfixes(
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
    let Some(unit_names) = names
        .source_units()
        .iter()
        .find(|u| u.source_unit() == source_unit)
    else {
        return Ok(());
    };
    let mut handled_params: BTreeSet<(usize, usize)> = BTreeSet::new();

    for diag in snapshot.diagnostics() {
        let code = diag.code().to_string();
        let is_supported_msg = (code == MOVE_FROM_BORROWED_CODE
            && diag.message() == "cannot move a non-Copyable value out of a borrowed binding")
            || (code == ILLEGAL_OWNED_CAPTURE_CODE
                && diag.message() == "move closure cannot own a non-Copyable borrowed capture");
        if !is_supported_msg || diag.primary_span().source_id() != source_id {
            continue;
        }
        let primary = diag.primary_span();
        let diag_range = span_range(sources, primary)?;
        if !ranges_overlap(diag_range, requested_range) {
            continue;
        }

        let Some(local_sym) = names.references().iter().find_map(|r| {
            (r.source_unit() == source_unit && r.span() == primary).then(|| match r.target() {
                UnitReferenceTarget::Symbol(sym) if sym.source_unit() == source_unit => Some(*sym),
                _ => None,
            })?
        }) else {
            continue;
        };
        let Some(sym) = unit_names
            .resolution()
            .symbols()
            .iter()
            .find(|s| s.id() == local_sym.symbol())
        else {
            continue;
        };

        let Some((fn_item_id, param)) = find_function_parameter_by_name_span(parsed, sym.span())
        else {
            continue;
        };
        if function_is_override(parsed, fn_item_id)
            || function_is_interface_member(parsed, fn_item_id)
        {
            continue;
        }
        if !handled_params.insert((param.span.start(), param.span.end())) {
            continue;
        }

        let text_edit = match param.mode_marker {
            None => {
                let pos = utf16_position(sources, source_id, param.span.start())?;
                TextEdit::new(Range::new(pos, pos), "own ".to_owned())
            }
            Some(ParameterModeMarker::Borrow(borrow_span)) => {
                TextEdit::new(span_range(sources, borrow_span)?, "own".to_owned())
            }
            Some(ParameterModeMarker::Own(_) | ParameterModeMarker::Inout(_)) => continue,
        };
        let param_name = match param.name {
            NameMarker::Present(name_span) => text
                .get(name_span.start()..name_span.end())
                .unwrap_or(sym.name()),
            NameMarker::Missing(_) | NameMarker::Error(_) => sym.name(),
        };
        let edit = build_single_file_edit(uri, doc_version, text_edit, supports_document_changes);
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: format!("Change parameter '{param_name}' to 'own'"),
            kind: Some(CodeActionKind::QUICKFIX),
            is_preferred: Some(true),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }

    Ok(())
}

fn find_function_parameter_by_name_span(
    parsed: &ParsedFile,
    name_span: Span,
) -> Option<(ItemId, ValueParameter)> {
    for (item_id, node) in parsed.ast().items().iter() {
        let Item::Function { parameters, .. } = node.payload() else {
            continue;
        };
        for param in parameters {
            if matches!(param.name, NameMarker::Present(span) if span == name_span) {
                return Some((item_id, param.clone()));
            }
        }
    }
    None
}

fn function_is_override(parsed: &ParsedFile, fn_item_id: ItemId) -> bool {
    parsed.ast().items().iter().any(|(_, node)| {
        matches!(
            node.payload(),
            Item::Modified {
                modifiers,
                declaration,
            } if *declaration == fn_item_id && modifiers.override_span.is_some()
        )
    })
}

fn function_is_interface_member(parsed: &ParsedFile, fn_item_id: ItemId) -> bool {
    let wrapped_id = parsed
        .ast()
        .items()
        .iter()
        .find_map(|(id, node)| match node.payload() {
            Item::Modified { declaration, .. } if *declaration == fn_item_id => Some(id),
            _ => None,
        });
    parsed.ast().items().iter().any(|(_, node)| {
        let Item::Classifier(classifier) = node.payload() else {
            return false;
        };
        if !matches!(classifier.kind, ClassifierKind::Interface { .. }) {
            return false;
        }
        classifier.body.as_ref().is_some_and(|body| {
            body.members
                .iter()
                .any(|&m| m == fn_item_id || wrapped_id == Some(m))
        })
    })
}
