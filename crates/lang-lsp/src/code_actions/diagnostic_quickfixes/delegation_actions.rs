//! SPEC-0392 §890 `L0103` 无效委托目标 QuickFix：
//! - 普通 `class` 主构造器中未发生二次赋值的 `var` 委托字段 -> `Change field '<name>' from 'var' to 'val'`。
//! - 严格守护非普通 `class`（如 `value class`）及非主构造器字段，避免生成无效修改。

use std::collections::BTreeSet;

use lang_frontend::{
    parser::{ClassifierKind, Expression, Item, NameMarker, ParsedFile, VariableKind},
    source::{SourceId, SourceMap, Span},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    code_actions::{build_single_file_edit, ranges_overlap},
    position_adapter::{PositionMappingError, span_range, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

const INVALID_DELEGATION_TARGET_CODE: &str = "L0103";

/// 为当前文档内与 `requested_range` 重叠的 `L0103` 诊断生成委托字段不可变修复。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_delegation_target_l0103_quickfixes(
    snapshot: &UnitAnalysisSnapshot,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let mut emitted: BTreeSet<(usize, usize)> = BTreeSet::new();

    for diag in snapshot.diagnostics() {
        if diag.code().to_string() != INVALID_DELEGATION_TARGET_CODE
            || diag.primary_span().source_id() != source_id
        {
            continue;
        }
        let diag_span = diag.primary_span();
        let diag_range = span_range(sources, diag_span)?;
        if !ranges_overlap(diag_range, requested_range) {
            continue;
        }

        let Some((field_kw_span, field_name)) = find_var_delegation_field(parsed, diag_span, text)
        else {
            continue;
        };
        if !emitted.insert((field_kw_span.start(), field_kw_span.end())) {
            continue;
        }
        let start_pos = utf16_position(sources, source_id, field_kw_span.start())?;
        let end_pos = utf16_position(sources, source_id, field_kw_span.end())?;
        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(Range::new(start_pos, end_pos), "val".to_owned()),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: format!("Change field '{field_name}' from 'var' to 'val'"),
            kind: Some(CodeActionKind::QUICKFIX),
            is_preferred: Some(true),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }

    Ok(())
}

fn find_var_delegation_field(
    parsed: &ParsedFile,
    target_span: Span,
    text: &str,
) -> Option<(Span, String)> {
    let target_name = text.get(target_span.start()..target_span.end())?;
    for (_, node) in parsed.ast().items().iter() {
        let Item::Classifier(classifier) = node.payload() else {
            continue;
        };
        if !matches!(classifier.kind, ClassifierKind::Class { .. }) {
            continue;
        }
        let matches_delegation = classifier.supertypes.iter().any(|entry| {
            entry.delegation.is_some_and(
                |deleg| matches!(deleg.target, NameMarker::Present(span) if span == target_span),
            )
        });
        if !matches_delegation {
            continue;
        }
        let ctor = classifier.primary_constructor.as_ref()?;
        let field = ctor.fields.iter().find(|field| {
            field.kind == VariableKind::Var
                && matches!(
                    field.name,
                    NameMarker::Present(name_span)
                        if text.get(name_span.start()..name_span.end()) == Some(target_name)
                )
        })?;
        if text.get(field.keyword_span.start()..field.keyword_span.end()) != Some("var") {
            continue;
        }
        // Guard: do not change `var` -> `val` if the class body mutates this field.
        if let Some(body) = &classifier.body
            && body_assigns_field(
                parsed,
                body.left_brace_span,
                body.right_brace_span,
                target_name,
                text,
            )
        {
            continue;
        }
        return Some((field.keyword_span, target_name.to_owned()));
    }
    None
}

fn body_assigns_field(
    parsed: &ParsedFile,
    left_brace: Span,
    right_brace: Option<Span>,
    field_name: &str,
    text: &str,
) -> bool {
    let body_start = left_brace.start();
    let body_end = right_brace.map_or(text.len(), |s| s.end());
    let exprs = parsed.ast().expressions();
    exprs.iter().any(|(_, node)| {
        let span = node.span();
        if span.start() < body_start || span.end() > body_end {
            return false;
        }
        let Expression::Assignment { target, .. } = node.payload() else {
            return false;
        };
        let Ok(target_node) = exprs.get(*target) else {
            return false;
        };
        match target_node.payload() {
            Expression::Name => {
                text.get(target_node.span().start()..target_node.span().end()) == Some(field_name)
            }
            Expression::Member {
                receiver,
                name_span,
                safe: false,
                ..
            } => {
                text.get(name_span.start()..name_span.end()) == Some(field_name)
                    && exprs
                        .get(*receiver)
                        .ok()
                        .is_some_and(|r| matches!(r.payload(), Expression::This))
            }
            _ => false,
        }
    })
}
