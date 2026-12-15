//! `textDocument/documentLink` 导入路径跨文件跳转链接实现（SPEC-0392 §848）。

use lang_frontend::{
    name_resolution::{SourceUnitId, UnitReferenceTarget},
    source::SourceId,
};
use lsp_types::{DocumentLink, Range, Uri};

use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

/// 为当前源码文件内已解析的具名导入、别名导入与通配符导入生成确定性 `DocumentLink`。
pub(crate) fn document_links<F>(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    source_id: SourceId,
    uri_for_unit: F,
) -> Result<Vec<DocumentLink>, PositionMappingError>
where
    F: Fn(SourceUnitId) -> Option<Uri>,
{
    let sources = snapshot.name_snapshot().sources();
    let names = snapshot.name_snapshot().names();
    let Some(parsed) = snapshot
        .name_snapshot()
        .parsed_files()
        .iter()
        .find(|p| p.source_id() == source_id)
    else {
        return Ok(Vec::new());
    };

    let mut links = Vec::new();
    for import in parsed.imports() {
        let Some(first_seg) = import.segments.first() else {
            continue;
        };
        let Some(last_seg) = import.segments.last() else {
            continue;
        };
        let path_text: Vec<&str> = import
            .segments
            .iter()
            .filter_map(|seg| sources.slice(seg.span).ok())
            .collect();
        if path_text.len() != import.segments.len() {
            continue;
        }

        if let Some(wildcard_span) = import.wildcard_span {
            // Wildcard package import: `import pkg.*` -> deterministic first source file in package.
            let mut candidate_uris: Vec<Uri> = names
                .index()
                .source_units()
                .iter()
                .filter(|su| {
                    names
                        .index()
                        .packages()
                        .get(su.package().index())
                        .and_then(|p| p.name())
                        .is_some_and(|p| {
                            !p.is_default()
                                && p.segments().len() == path_text.len()
                                && p.segments()
                                    .iter()
                                    .zip(path_text.iter())
                                    .all(|(a, b)| a.as_str() == *b)
                        })
                })
                .filter_map(|su| uri_for_unit(su.id()))
                .collect();
            candidate_uris.sort_by(|a, b| a.as_str().cmp(b.as_str()));
            candidate_uris.dedup();
            let Some(target_uri) = candidate_uris.into_iter().next() else {
                continue;
            };
            let range = Range::new(
                utf16_position(sources, source_id, first_seg.span.start())?,
                utf16_position(sources, source_id, wildcard_span.end())?,
            );
            links.push(DocumentLink {
                range,
                target: Some(target_uri),
                tooltip: Some(format!("Open package {}", path_text.join("."))),
                data: None,
            });
            continue;
        }

        // Exact symbol or aliased import: resolve last segment to its target declaration.
        let mut target_loc = snapshot
            .definitions()
            .targets_at(source_unit, last_seg.span.start())
            .first()
            .copied();

        if target_loc.is_none()
            && let Some(reference) = names
                .references()
                .iter()
                .find(|r| r.source_unit() == source_unit && r.span() == last_seg.span)
            && let UnitReferenceTarget::Declaration(decl_id) = reference.target()
            && let Some(decl) = names
                .index()
                .declarations()
                .iter()
                .find(|d| d.id() == *decl_id)
        {
            target_loc = Some(crate::definition::UnitDefinitionTarget {
                source_unit: decl.source_unit(),
                span: decl.name_span(),
            });
        }

        let Some(target) = target_loc else {
            continue;
        };
        let Some(base_uri) = uri_for_unit(target.source_unit) else {
            continue;
        };
        let target_line_1based = span_range(sources, target.span)?.start.line + 1;
        let target_uri = format!("{}#L{target_line_1based}", base_uri.as_str())
            .parse::<Uri>()
            .unwrap_or(base_uri);
        let range = Range::new(
            utf16_position(sources, source_id, first_seg.span.start())?,
            utf16_position(sources, source_id, last_seg.span.end())?,
        );
        links.push(DocumentLink {
            range,
            target: Some(target_uri),
            tooltip: Some(format!("Go to {}", path_text.join("."))),
            data: None,
        });
    }

    Ok(links)
}
