//! SPEC-0392 §885：`L0098`（具体类型成员缺少方法体）QuickFix。

use std::collections::BTreeSet;

use lang_frontend::{
    name_resolution::SourceUnitId,
    parser::{FunctionBody, FunctionForm, Item, NameMarker, ParsedFile},
    source::{SourceId, SourceMap},
    type_checking::{BuiltinType, CompilationUnitTypes, UnitTypeKind, UnitTypeRefId},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

use super::{build_single_file_edit, ranges_overlap};

const CONCRETE_MEMBER_BODY_CODE: &str = "L0098";

/// 针对 `L0098` 为具体类型（`class` / `value class` / `enum class` / `object`）中缺少方法体的函数补充 `{}` 或 `{ error("TODO") }`。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_concrete_member_body_l0098_quickfixes(
    snapshot: &UnitAnalysisSnapshot,
    typed: &CompilationUnitTypes,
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
    let mut handled: BTreeSet<(usize, usize)> = BTreeSet::new();

    for diag in snapshot.diagnostics() {
        if diag.code().to_string() != CONCRETE_MEMBER_BODY_CODE
            || diag.primary_span().source_id() != source_id
        {
            continue;
        }
        let primary = diag.primary_span();
        let diag_range = span_range(sources, primary)?;
        if !ranges_overlap(diag_range, requested_range) {
            continue;
        }
        if !handled.insert((primary.start(), primary.end())) {
            continue;
        }

        let Some((fn_name, insert_offset, is_unit)) =
            find_bodyless_function(typed, parsed, source_unit, text, primary)
        else {
            continue;
        };

        let (title, body_text) = if is_unit {
            (format!("Add empty body to '{fn_name}'"), " {}")
        } else {
            (
                format!("Add stub body to '{fn_name}'"),
                " { error(\"TODO\") }",
            )
        };

        let insert_pos = utf16_position(sources, source_id, insert_offset)?;
        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(Range::new(insert_pos, insert_pos), body_text.to_owned()),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title,
            kind: Some(CodeActionKind::QUICKFIX),
            is_preferred: Some(true),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }

    Ok(())
}

fn find_bodyless_function(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    text: &str,
    name_span: lang_frontend::source::Span,
) -> Option<(String, usize, bool)> {
    for (_, node) in parsed.ast().items().iter() {
        let Item::Function { name, form, .. } = node.payload() else {
            continue;
        };
        let NameMarker::Present(span) = *name else {
            continue;
        };
        if span != name_span {
            continue;
        }
        let is_unit = match *form {
            FunctionForm::ImplicitUnitAbsent => true,
            FunctionForm::Explicit {
                type_ref,
                result_source,
                body: FunctionBody::Absent,
                ..
            } => {
                if result_source.is_some() {
                    false
                } else {
                    let ref_id = UnitTypeRefId::new(source_unit, type_ref);
                    typed
                        .type_ref_type(ref_id)
                        .or_else(|| typed.signatures().type_ref_type(ref_id))
                        .and_then(|ty| typed.types().get(ty))
                        .is_some_and(|kind| {
                            matches!(kind, UnitTypeKind::Builtin(BuiltinType::Unit))
                        })
                }
            }
            _ => return None,
        };
        let fn_name = text.get(span.start()..span.end())?.to_owned();
        return Some((fn_name, node.span().end(), is_unit));
    }
    None
}
