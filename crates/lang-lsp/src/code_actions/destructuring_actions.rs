//! SPEC-0392 §888：`L0118`（`value class` 解构元数不匹配）QuickFix。

use std::collections::BTreeSet;

use lang_frontend::{
    name_resolution::{CompilationUnitNames, DeclarationVisibility, SourceUnitId},
    parser::{NameMarker, ParsedFile, Statement},
    source::{SourceId, SourceMap},
    type_checking::{CompilationUnitTypes, NominalKind, UnitExpressionId, UnitTypeKind},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

use super::{build_single_file_edit, ranges_overlap};

const DESTRUCTURING_ARITY_CODE: &str = "L0118";

/// 针对 `L0118` 为 `value class` 局部解构补齐缺失字段或清理重复绑定。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_destructuring_arity_l0118_quickfixes(
    snapshot: &UnitAnalysisSnapshot,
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
    let mut handled: BTreeSet<(usize, usize)> = BTreeSet::new();

    for diag in snapshot.diagnostics() {
        if diag.code().to_string() != DESTRUCTURING_ARITY_CODE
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

        let Some((bindings, right_paren_span, initializer)) =
            find_local_destructuring(parsed, primary)
        else {
            continue;
        };
        let Some(init_ty) = typed.expression_type(UnitExpressionId::new(source_unit, initializer))
        else {
            continue;
        };
        let Some(UnitTypeKind::Nominal { declaration, .. }) = typed.types().get(init_ty) else {
            continue;
        };
        let Some(nominal) = typed
            .signatures()
            .declaration(*declaration)
            .and_then(|s| s.nominal())
        else {
            continue;
        };
        if nominal.kind() != NominalKind::ValueClass {
            continue;
        }

        // Skip if any field is private and declared in another source unit (inaccessible here).
        let same_unit = names
            .index()
            .declarations()
            .get(declaration.index())
            .is_some_and(|d| d.source_unit() == source_unit);
        if !same_unit
            && nominal
                .fields()
                .iter()
                .any(|f| f.visibility() == DeclarationVisibility::Private)
        {
            continue;
        }

        let field_names: Vec<&str> = nominal.fields().iter().map(|f| f.name()).collect();
        let mut existing: Vec<&str> = Vec::with_capacity(bindings.len());
        let mut all_valid = true;
        for marker in bindings {
            let NameMarker::Present(span) = *marker else {
                all_valid = false;
                break;
            };
            let Some(name) = text.get(span.start()..span.end()) else {
                all_valid = false;
                break;
            };
            if !field_names.contains(&name) {
                all_valid = false;
                break;
            }
            existing.push(name);
        }
        if !all_valid {
            continue;
        }

        let mut deduped: Vec<&str> = Vec::with_capacity(existing.len());
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for &name in &existing {
            if seen.insert(name) {
                deduped.push(name);
            }
        }
        let has_duplicates = deduped.len() < existing.len();
        let missing: Vec<&str> = field_names
            .iter()
            .copied()
            .filter(|name| !seen.contains(name))
            .collect();

        if !has_duplicates && !missing.is_empty() {
            let title = if missing.len() == 1 {
                format!("Add missing field '{}'", missing[0])
            } else {
                format!("Add missing fields '{}'", missing.join(", "))
            };
            let insertion = if existing.is_empty() {
                missing.join(", ")
            } else {
                format!(", {}", missing.join(", "))
            };
            let insert_pos = utf16_position(sources, source_id, right_paren_span.start())?;
            let edit = build_single_file_edit(
                uri,
                doc_version,
                TextEdit::new(Range::new(insert_pos, insert_pos), insertion),
                supports_document_changes,
            );
            actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                title,
                kind: Some(CodeActionKind::QUICKFIX),
                is_preferred: Some(true),
                edit: Some(edit),
                ..CodeAction::default()
            }));
        } else if has_duplicates && missing.is_empty() {
            let replacement = format!("({})", deduped.join(", "));
            let edit = build_single_file_edit(
                uri,
                doc_version,
                TextEdit::new(diag_range, replacement),
                supports_document_changes,
            );
            actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                title: "Remove duplicate destructuring bindings".to_owned(),
                kind: Some(CodeActionKind::QUICKFIX),
                is_preferred: Some(true),
                edit: Some(edit),
                ..CodeAction::default()
            }));
        }
    }

    Ok(())
}

fn find_local_destructuring(
    parsed: &ParsedFile,
    primary: lang_frontend::source::Span,
) -> Option<(
    &[NameMarker],
    lang_frontend::source::Span,
    lang_frontend::ast::ExpressionId,
)> {
    for (_, node) in parsed.ast().statements().iter() {
        let Statement::LocalDestructuring {
            bindings,
            left_paren_span,
            right_paren_span: Some(right_paren_span),
            initializer,
            ..
        } = node.payload()
        else {
            continue;
        };
        if left_paren_span.start() == primary.start() && right_paren_span.end() == primary.end() {
            return Some((bindings.as_slice(), *right_paren_span, *initializer));
        }
    }
    None
}
