//! SPEC-0392 §927: `when (enum)` 分支条件位置智能补全缺失枚举分支。

use std::collections::BTreeMap;

use lang_frontend::{
    name_resolution::{DeclarationId, Namespace, SourceUnitId},
    parser::{Expression, ParsedFile},
};
use lsp_types::{CompletionItem, CompletionItemKind, InsertTextFormat};

use crate::{
    scope_query::visible_declarations,
    unit_analysis_snapshot::UnitAnalysisSnapshot,
    when_exhaustiveness::{MissingWhenBranch, missing_when_branches},
};

/// 若光标位于无 `else` 的闭合域 `when` 表达式条件位置，注入尚未覆盖的枚举分支补全项。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_when_branch_completions(
    snapshot: &UnitAnalysisSnapshot,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    text: &str,
    offset: usize,
    prefix: &str,
    snippet_support: bool,
    items: &mut BTreeMap<String, CompletionItem>,
) {
    let Some(typed) = snapshot.typed() else {
        return;
    };
    let names = snapshot.name_snapshot().names();
    let sources = snapshot.name_snapshot().sources();

    // Find innermost `when (subject) { ... }` whose braces strictly enclose `offset`.
    let innermost = parsed
        .ast()
        .expressions()
        .iter()
        .filter_map(|(_, node)| {
            let Expression::When {
                subject: Some(subj),
                entries,
                ..
            } = node.payload()
            else {
                return None;
            };
            let span = node.span();
            if offset < span.start() || offset > span.end() {
                return None;
            }
            let subj_end = parsed
                .ast()
                .expressions()
                .get(*subj)
                .ok()
                .map(|s| s.span().end())
                .unwrap_or(span.start());
            let slice = text.get(subj_end..span.end())?;
            let open_brace = subj_end + slice.find('{')?;
            let close_brace = span.start() + text.get(span.start()..span.end())?.rfind('}')?;
            if offset <= open_brace || offset > close_brace {
                return None;
            }
            Some((span.len(), *subj, entries))
        })
        .min_by_key(|(len, _, _)| *len);

    let Some((_, subj, entries)) = innermost else {
        return;
    };
    if entries.iter().any(|e| e.else_span.is_some()) {
        return;
    }

    // Reject cursor positions inside any branch body or on the same line after `->`.
    for entry in entries {
        let body_end = parsed
            .ast()
            .statements()
            .get(entry.body)
            .ok()
            .map(|s| s.span().end())
            .unwrap_or(entry.span.end());
        if offset >= entry.arrow_span.start() && offset <= body_end {
            return;
        }
        if offset >= entry.arrow_span.end() {
            let between = text.get(entry.arrow_span.end()..offset).unwrap_or("");
            if !between.contains('\n') {
                return;
            }
        }
    }

    let visible_types: Vec<(String, DeclarationId)> =
        visible_declarations(names, Some(parsed), sources, source_unit)
            .into_iter()
            .filter(|(_, d)| d.namespace() == Namespace::Type)
            .map(|(n, d)| (n, d.id()))
            .collect();

    let missing = missing_when_branches(
        typed,
        names,
        parsed,
        source_unit,
        subj,
        entries,
        &visible_types,
    );
    if missing.is_empty() {
        return;
    }

    let prefix_lower = prefix.to_ascii_lowercase();
    for (idx, branch) in missing.iter().enumerate() {
        let kind = match branch {
            MissingWhenBranch::UnitEnumCase { .. } | MissingWhenBranch::PayloadEnumCase { .. } => {
                CompletionItemKind::ENUM_MEMBER
            }
            MissingWhenBranch::Bool(_) | MissingWhenBranch::Null => CompletionItemKind::KEYWORD,
        };
        let pattern = branch.pattern();
        if !prefix_lower.is_empty() && !pattern.to_ascii_lowercase().contains(&prefix_lower) {
            continue;
        }
        let label = format!("{pattern} -> ...");
        let insert_text = if snippet_support {
            format!("{pattern} -> $0")
        } else {
            format!("{pattern} -> ")
        };
        items.insert(
            label.clone(),
            CompletionItem {
                label,
                kind: Some(kind),
                detail: Some("missing when branch".to_owned()),
                sort_text: Some(format!("00_when_{idx:03}_{pattern}")),
                insert_text: Some(insert_text),
                insert_text_format: snippet_support.then_some(InsertTextFormat::SNIPPET),
                ..CompletionItem::default()
            },
        );
    }
}
