//! SPEC-0392 §883 `L0100` 无效覆写 QuickFix：
//! - 缺失 `override`：`Add 'override' modifier`（按 `[visibility] override [receiver_mode] fun` 规范顺序插入）
//! - 无匹配接口成员的冗余 `override`：`Remove redundant 'override' modifier`
//! - 非 `public` 覆写可见性错误：`Change visibility to 'public'`
//! - 守护签名/契约冲突场景：不误删必要 `override` 修饰符

use std::collections::BTreeSet;

use lang_frontend::{
    diagnostic::DiagnosticDetail,
    parser::{
        DeclarationModifiers, Item, NameMarker, ParameterModeMarker, ParsedFile, VisibilityModifier,
    },
    source::{SourceId, SourceMap, Span},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

use super::{build_single_file_edit, ranges_overlap};

const INVALID_OVERRIDE_CODE: &str = "L0100";

/// 为当前文档内与 `requested_range` 重叠的 `L0100` 诊断生成覆写修饰符与可见性 QuickFix。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_invalid_override_l0100_quickfixes(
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
    let members = collect_classifier_member_functions(parsed);
    let mut emitted: BTreeSet<(usize, usize, &'static str)> = BTreeSet::new();

    for diag in snapshot.diagnostics() {
        if diag.code().to_string() != INVALID_OVERRIDE_CODE
            || diag.primary_span().source_id() != source_id
        {
            continue;
        }
        let diag_span = diag.primary_span();
        let diag_range = span_range(sources, diag_span)?;
        if !ranges_overlap(diag_range, requested_range) {
            continue;
        }
        let related_label_span = diag.details().iter().find_map(|detail| match detail {
            DiagnosticDetail::Label(label)
                if label.message() == "related interface member or owner declared here" =>
            {
                Some(label.span())
            }
            _ => None,
        });

        for member in &members {
            match member.modifiers.override_span {
                None if member.fn_name_span == diag_span => {
                    // Missing `override` modifier: only offer when visibility is already public
                    // (default or explicit `public`) so inserting `override ` directly resolves L0100.
                    if !matches!(
                        member.modifiers.visibility,
                        None | Some(VisibilityModifier::Public(_))
                    ) {
                        continue;
                    }
                    let insert_offset = member
                        .modifiers
                        .receiver_mode
                        .map(mode_marker_start)
                        .unwrap_or(member.fn_start);
                    let title = "Add 'override' modifier";
                    if !emitted.insert((insert_offset, insert_offset, title)) {
                        continue;
                    }
                    let pos = utf16_position(sources, source_id, insert_offset)?;
                    let edit = build_single_file_edit(
                        uri,
                        doc_version,
                        TextEdit::new(Range::new(pos, pos), "override ".to_owned()),
                        supports_document_changes,
                    );
                    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                        title: title.to_owned(),
                        kind: Some(CodeActionKind::QUICKFIX),
                        is_preferred: Some(true),
                        edit: Some(edit),
                        ..CodeAction::default()
                    }));
                }
                Some(ov_span) if ov_span == diag_span => {
                    let Some(label_span) = related_label_span else {
                        continue;
                    };
                    if label_span == member.owner_name_span {
                        // Label points to the owning classifier -> no matching interface member exists.
                        let mut delete_end = ov_span.end();
                        let bytes = text.as_bytes();
                        while delete_end < bytes.len() && matches!(bytes[delete_end], b' ' | b'\t')
                        {
                            delete_end += 1;
                        }
                        let title = "Remove redundant 'override' modifier";
                        if !emitted.insert((ov_span.start(), delete_end, title)) {
                            continue;
                        }
                        let start_pos = utf16_position(sources, source_id, ov_span.start())?;
                        let end_pos = utf16_position(sources, source_id, delete_end)?;
                        let edit = build_single_file_edit(
                            uri,
                            doc_version,
                            TextEdit::new(Range::new(start_pos, end_pos), String::new()),
                            supports_document_changes,
                        );
                        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                            title: title.to_owned(),
                            kind: Some(CodeActionKind::QUICKFIX),
                            is_preferred: Some(true),
                            edit: Some(edit),
                            ..CodeAction::default()
                        }));
                    } else if let Some(
                        VisibilityModifier::Private(vis_span)
                        | VisibilityModifier::Internal(vis_span),
                    ) = member.modifiers.visibility
                    {
                        // Matching interface member exists, but override has non-public visibility.
                        let title = "Change visibility to 'public'";
                        if !emitted.insert((vis_span.start(), vis_span.end(), title)) {
                            continue;
                        }
                        let vis_range = span_range(sources, vis_span)?;
                        let edit = build_single_file_edit(
                            uri,
                            doc_version,
                            TextEdit::new(vis_range, "public".to_owned()),
                            supports_document_changes,
                        );
                        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                            title: title.to_owned(),
                            kind: Some(CodeActionKind::QUICKFIX),
                            is_preferred: Some(true),
                            edit: Some(edit),
                            ..CodeAction::default()
                        }));
                    }
                }
                _ => {}
            }
        }
    }

    Ok(())
}

struct MemberFunctionInfo {
    owner_name_span: Span,
    fn_start: usize,
    fn_name_span: Span,
    modifiers: DeclarationModifiers,
}

fn collect_classifier_member_functions(parsed: &ParsedFile) -> Vec<MemberFunctionInfo> {
    let mut out = Vec::new();
    for (_, node) in parsed.ast().items().iter() {
        let Item::Classifier(classifier) = node.payload() else {
            continue;
        };
        let NameMarker::Present(owner_name_span) = classifier.name else {
            continue;
        };
        let Some(body) = &classifier.body else {
            continue;
        };
        for &member_id in &body.members {
            let Ok(member_node) = parsed.ast().items().get(member_id) else {
                continue;
            };
            let (modifiers, inner_id) = match member_node.payload() {
                Item::Modified {
                    modifiers,
                    declaration,
                } => (*modifiers, *declaration),
                _ => (DeclarationModifiers::default(), member_id),
            };
            let Ok(inner_node) = parsed.ast().items().get(inner_id) else {
                continue;
            };
            let Item::Function {
                name: NameMarker::Present(fn_name_span),
                ..
            } = inner_node.payload()
            else {
                continue;
            };
            out.push(MemberFunctionInfo {
                owner_name_span,
                fn_start: inner_node.span().start(),
                fn_name_span: *fn_name_span,
                modifiers,
            });
        }
    }
    out
}

const fn mode_marker_start(marker: ParameterModeMarker) -> usize {
    match marker {
        ParameterModeMarker::Own(span)
        | ParameterModeMarker::Borrow(span)
        | ParameterModeMarker::Inout(span) => span.start(),
    }
}
