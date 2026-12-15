//! 成员与调用诊断 QuickFix：`L0098`（具体类无体方法补全方法体）与 `L0120`（具名实参纠错与内建去标签）（SPEC-0392 §840–§841）。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::TypeRefId,
    name_resolution::SourceUnitId,
    parser::{
        CallArgument, Expression, FunctionBody, FunctionForm, Item, NameMarker,
        ParameterModeMarker, ParsedFile,
    },
    source::{SourceId, SourceMap, Span},
};
use lsp_types::{
    CodeAction, CodeActionKind, CodeActionOrCommand, ParameterLabel, Range, TextEdit, Uri,
};

use super::{build_single_file_edit, ranges_overlap};
use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

const CONCRETE_MEMBER_BODY_CODE: &str = "L0098";
const INVALID_NAMED_ARGUMENT_CODE: &str = "L0120";

fn is_unit_type_ref(parsed: &ParsedFile, sources: &SourceMap, type_ref: TypeRefId) -> bool {
    parsed
        .ast()
        .type_refs()
        .get(type_ref)
        .ok()
        .and_then(|node| sources.slice(node.span()).ok())
        .is_some_and(|s| matches!(s.trim(), "Unit" | "koven.core.Unit"))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn add_call_and_member_quickfixes(
    snapshot: &UnitAnalysisSnapshot,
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
    let mut handled_l0098: BTreeSet<usize> = BTreeSet::new();
    let mut handled_l0120: BTreeSet<usize> = BTreeSet::new();

    for diag in snapshot.diagnostics() {
        if diag.primary_span().source_id() != source_id {
            continue;
        }
        let diag_range = span_range(sources, diag.primary_span())?;
        if !ranges_overlap(diag_range, requested_range) {
            continue;
        }
        let code = diag.code().to_string();
        match code.as_str() {
            CONCRETE_MEMBER_BODY_CODE if handled_l0098.insert(diag.primary_span().start()) => {
                add_concrete_member_body_fix(
                    parsed,
                    sources,
                    source_id,
                    diag.primary_span(),
                    uri,
                    doc_version,
                    supports_document_changes,
                    actions,
                )?;
            }
            INVALID_NAMED_ARGUMENT_CODE if handled_l0120.insert(diag.primary_span().start()) => {
                add_invalid_named_argument_fixes(
                    snapshot,
                    parsed,
                    sources,
                    source_unit,
                    source_id,
                    text,
                    diag.primary_span(),
                    diag.message(),
                    uri,
                    doc_version,
                    supports_document_changes,
                    actions,
                )?;
            }
            _ => {}
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn add_concrete_member_body_fix(
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_id: SourceId,
    name_span: Span,
    uri: &Uri,
    doc_version: Option<i32>,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    for (_, node) in parsed.ast().items().iter() {
        let Item::Function {
            name: NameMarker::Present(fn_name_span),
            form,
            ..
        } = node.payload()
        else {
            continue;
        };
        if *fn_name_span != name_span {
            continue;
        }
        let stub = match *form {
            FunctionForm::ImplicitUnitAbsent => " {}",
            FunctionForm::Explicit {
                type_ref,
                body: FunctionBody::Absent,
                ..
            } => {
                if is_unit_type_ref(parsed, sources, type_ref) {
                    " {}"
                } else {
                    " { error(\"TODO\") }"
                }
            }
            _ => continue,
        };
        let insert_pos = utf16_position(sources, source_id, node.span().end())?;
        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(Range::new(insert_pos, insert_pos), stub.to_owned()),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: "Add method body".to_owned(),
            kind: Some(CodeActionKind::QUICKFIX),
            is_preferred: Some(true),
            edit: Some(edit),
            ..CodeAction::default()
        }));
        break;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn add_invalid_named_argument_fixes(
    snapshot: &UnitAnalysisSnapshot,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    name_span: Span,
    message: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let Ok(bad_name) = sources.slice(name_span) else {
        return Ok(());
    };
    let Some((arguments, arg_idx)) = find_enclosing_call_arg(parsed, name_span) else {
        return Ok(());
    };
    let arg = &arguments[arg_idx];

    // Case 1: Intrinsic (`replace`/`swap`) rejects named arguments -> offer removing `name = `.
    if message.contains("does not accept named arguments") {
        let value_start = match arg.mode_marker {
            Some(
                ParameterModeMarker::Inout(s)
                | ParameterModeMarker::Own(s)
                | ParameterModeMarker::Borrow(s),
            ) => s.start(),
            None => {
                let Ok(val_node) = parsed.ast().expressions().get(arg.value) else {
                    return Ok(());
                };
                val_node.span().start()
            }
        };
        if name_span.start() < value_start && value_start <= text.len() {
            let del_range = Range::new(
                utf16_position(sources, source_id, name_span.start())?,
                utf16_position(sources, source_id, value_start)?,
            );
            let edit = build_single_file_edit(
                uri,
                doc_version,
                TextEdit::new(del_range, String::new()),
                supports_document_changes,
            );
            actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                title: format!("Remove argument label '{bad_name}'"),
                kind: Some(CodeActionKind::QUICKFIX),
                is_preferred: Some(true),
                edit: Some(edit),
                ..CodeAction::default()
            }));
        }
        return Ok(());
    }

    // Case 2: Callable call with mistyped named argument -> suggest closest unused parameter name.
    let Some(help) = crate::signature_help::signature_help_at(
        snapshot,
        source_unit,
        source_id,
        name_span.start(),
    ) else {
        return Ok(());
    };
    let positional_count = arguments
        .iter()
        .take_while(|a| a.named_prefix.is_none())
        .count();
    let used_names: BTreeSet<&str> = arguments
        .iter()
        .enumerate()
        .filter_map(|(i, a)| {
            if i == arg_idx {
                return None;
            }
            let prefix = a.named_prefix?;
            sources.slice(prefix.name_span).ok()
        })
        .collect();

    let mut candidate_names: BTreeSet<String> = BTreeSet::new();
    for sig in help.signatures {
        let Some(params) = sig.parameters else {
            continue;
        };
        let sig_names: Vec<String> = params
            .into_iter()
            .filter_map(|p| match p.label {
                ParameterLabel::Simple(label) => {
                    extract_param_name_from_label(&label).map(str::to_owned)
                }
                ParameterLabel::LabelOffsets(_) => None,
            })
            .collect();
        for (idx, pname) in sig_names.into_iter().enumerate() {
            if idx < positional_count
                || pname.is_empty()
                || pname == "_"
                || used_names.contains(pname.as_str())
            {
                continue;
            }
            candidate_names.insert(pname);
        }
    }

    let bad_lower = bad_name.to_ascii_lowercase();
    let mut ranked: Vec<(usize, usize, String)> = candidate_names
        .into_iter()
        .filter_map(|cand| {
            let d_ci = levenshtein(&bad_lower, &cand.to_ascii_lowercase());
            let max_len = bad_name.len().max(cand.len());
            if d_ci <= 2 && d_ci < max_len {
                let d_exact = levenshtein(bad_name, &cand);
                Some((d_ci, d_exact, cand))
            } else {
                None
            }
        })
        .collect();
    ranked.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });

    let Some(best_ci) = ranked.first().map(|r| r.0) else {
        return Ok(());
    };
    let unique_best = ranked.len() == 1 || ranked[1].0 > best_ci;
    let replace_range = span_range(sources, name_span)?;
    for (idx, (d_ci, _, cand)) in ranked.into_iter().take(3).enumerate() {
        if d_ci > best_ci + 1 {
            break;
        }
        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(replace_range, cand.clone()),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: format!("Change named argument to '{cand}'"),
            kind: Some(CodeActionKind::QUICKFIX),
            is_preferred: (idx == 0 && unique_best).then_some(true),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }
    Ok(())
}

fn find_enclosing_call_arg(
    parsed: &ParsedFile,
    name_span: Span,
) -> Option<(&[CallArgument], usize)> {
    for (_, node) in parsed.ast().expressions().iter() {
        if let Expression::Call { arguments, .. } = node.payload()
            && let Some(idx) = arguments
                .iter()
                .position(|a| a.named_prefix.is_some_and(|p| p.name_span == name_span))
        {
            return Some((arguments.as_slice(), idx));
        }
    }
    None
}

fn extract_param_name_from_label(label: &str) -> Option<&str> {
    let (lhs, _) = label.split_once(':')?;
    let trimmed = lhs.trim();
    let name = trimmed
        .strip_prefix("inout ")
        .or_else(|| trimmed.strip_prefix("own "))
        .or_else(|| trimmed.strip_prefix("borrow "))
        .unwrap_or(trimmed)
        .trim();
    (!name.is_empty()).then_some(name)
}

fn levenshtein(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let m = a_chars.len();
    let n = b_chars.len();
    if m == 0 {
        return n;
    }
    if n == 0 {
        return m;
    }
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut curr = vec![0usize; n + 1];
    for (i, &ca) in a_chars.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in b_chars.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[n]
}
