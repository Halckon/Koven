//! SPEC-0392 §917: LSP 3.17 `completionItem/resolve` 延迟补全完整声明头、包路径与 KDoc 文档。

use lang_frontend::{name_resolution::SourceUnitId, source::Span};
use lsp_types::{CompletionItem, Documentation, MarkupContent, MarkupKind, Uri};

use crate::unit_analysis_snapshot::UnitAnalysisSnapshot;

/// 构造 `completionItem/resolve` 所需的紧凑 `data` 元数据。
pub(super) fn completion_item_data(
    doc_uri: &Uri,
    target_unit: SourceUnitId,
    target_offset: usize,
) -> serde_json::Value {
    serde_json::json!({
        "uri": doc_uri.as_str(),
        "target_unit": target_unit.index(),
        "target_offset": target_offset,
    })
}

/// 解析 `completionItem/resolve`：补全包路径、完整声明头代码块与 KDoc Markdown 文档。
pub(crate) fn resolve_completion_item(
    mut item: CompletionItem,
    snapshot: &UnitAnalysisSnapshot,
) -> CompletionItem {
    let Some(data) = item.data.as_ref() else {
        return item;
    };
    let Some(target_unit_idx) = data
        .get("target_unit")
        .and_then(serde_json::Value::as_u64)
        .map(|v| v as usize)
    else {
        return item;
    };
    let Some(target_offset) = data
        .get("target_offset")
        .and_then(serde_json::Value::as_u64)
        .map(|v| v as usize)
    else {
        return item;
    };

    let names = snapshot.name_snapshot().names();
    let Some(target_source) = names
        .index()
        .source_units()
        .iter()
        .find(|u| u.id().index() == target_unit_idx)
    else {
        return item;
    };
    let target_unit = target_source.id();
    let target_span = find_target_span(snapshot, target_unit, target_offset);
    let Some(target_span) = target_span else {
        return item;
    };

    if let Some(md) = describe_target_markdown(snapshot, target_unit, target_span) {
        item.documentation = Some(Documentation::MarkupContent(MarkupContent {
            kind: MarkupKind::Markdown,
            value: md,
        }));
    }
    item
}

fn find_target_span(
    snapshot: &UnitAnalysisSnapshot,
    target_unit: SourceUnitId,
    target_offset: usize,
) -> Option<Span> {
    let names = snapshot.name_snapshot().names();
    if let Some(decl) = names
        .index()
        .declarations()
        .iter()
        .find(|d| d.source_unit() == target_unit && d.name_span().start() == target_offset)
    {
        return Some(decl.name_span());
    }
    if let Some(unit_names) = names
        .source_units()
        .iter()
        .find(|u| u.source_unit() == target_unit)
        && let Some(sym) = unit_names
            .resolution()
            .symbols()
            .iter()
            .find(|s| s.span().start() == target_offset)
    {
        return Some(sym.span());
    }
    if let Some(typed) = snapshot.typed() {
        for decl in names.index().declarations() {
            if decl.source_unit() != target_unit {
                continue;
            }
            if let Some(nominal) = typed
                .signatures()
                .declaration(decl.id())
                .and_then(|s| s.nominal())
            {
                if let Some(m) = nominal
                    .members()
                    .iter()
                    .chain(nominal.companion_members().iter())
                    .find(|m| m.name_span().start() == target_offset)
                {
                    return Some(m.name_span());
                }
                if let Some(c) = nominal
                    .enum_cases()
                    .iter()
                    .find(|c| c.name_span().start() == target_offset)
                {
                    return Some(c.name_span());
                }
            }
        }
    }
    None
}

fn describe_target_markdown(
    snapshot: &UnitAnalysisSnapshot,
    target_unit: SourceUnitId,
    target_span: Span,
) -> Option<String> {
    let sources = snapshot.name_snapshot().sources();
    let names = snapshot.name_snapshot().names();
    let typed = snapshot.typed();
    let parsed_files = snapshot.name_snapshot().parsed_files();
    let target_source = names
        .index()
        .source_units()
        .iter()
        .find(|u| u.id() == target_unit)?;
    let target_text = sources.source_text(target_source.source_id()).ok()?;
    let (signature, doc_comment) = crate::ide_features::describe_target(
        sources,
        names,
        typed,
        parsed_files,
        target_unit,
        target_span,
        target_text,
        None,
        None,
        None,
    );
    let sig = signature?;
    let pkg_line = names
        .index()
        .packages()
        .get(target_source.package().index())
        .and_then(|pkg| pkg.name())
        .filter(|name| !name.is_default())
        .map(|name| format!("`package {}`", name.segments().join(".")));
    let mut markdown = String::new();
    if let Some(pkg) = pkg_line {
        markdown.push_str(&pkg);
        markdown.push_str("\n\n");
    }
    markdown.push_str("```koven\n");
    markdown.push_str(&sig);
    markdown.push_str("\n```");
    if let Some(doc) = doc_comment {
        markdown.push_str("\n\n---\n\n");
        markdown.push_str(&doc);
    }
    Some(markdown)
}
