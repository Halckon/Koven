//! `textDocument/codeLens` 实现：为顶层函数与类型声明提供跨文件引用计数和接口实现计数（SPEC-0392 §851）。

use std::collections::BTreeMap;

use lang_frontend::{
    name_resolution::{Namespace, SourceUnitId, SymbolKind as FrontSymbolKind, UnitDeclaration},
    parser::{ClassifierKind, Item, ParsedFile},
    source::SourceId,
    type_checking::NominalKind,
};
use lsp_types::{CodeLens, Command, GotoDefinitionResponse, Location, Uri};

use crate::{
    position_adapter::{PositionMappingError, span_range},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

/// 为当前文件的顶层声明生成引用计数与接口实现计数 `CodeLens`。
pub(crate) fn code_lenses<F>(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    source_id: SourceId,
    doc_uri: &Uri,
    uri_for_unit: F,
) -> Result<Vec<CodeLens>, PositionMappingError>
where
    F: Fn(SourceUnitId) -> Option<Uri>,
{
    let sources = snapshot.name_snapshot().sources();
    let names = snapshot.name_snapshot().names();
    let typed = snapshot.typed();
    let parsed_file = snapshot
        .name_snapshot()
        .parsed_files()
        .iter()
        .find(|p| p.source_id() == source_id);

    let mut by_span: BTreeMap<(usize, usize), &UnitDeclaration> = BTreeMap::new();
    for decl in names.index().declarations() {
        if decl.source_unit() != source_unit || decl.name_span().source_id() != source_id {
            continue;
        }
        if !matches!(
            decl.kind(),
            FrontSymbolKind::Function | FrontSymbolKind::Classifier
        ) {
            continue;
        }
        let key = (decl.name_span().start(), decl.name_span().end());
        let replace = by_span
            .get(&key)
            .is_none_or(|existing| existing.namespace() != Namespace::Type);
        if replace {
            by_span.insert(key, decl);
        }
    }

    let mut lenses = Vec::new();
    for decl in by_span.into_values() {
        let name_span = decl.name_span();
        let range = span_range(sources, name_span)?;

        let ref_targets =
            snapshot
                .definitions()
                .references_at(source_unit, name_span.start(), false);
        let mut ref_locations = Vec::with_capacity(ref_targets.len());
        for target in ref_targets {
            if let Some(target_uri) = uri_for_unit(target.source_unit) {
                let target_range = span_range(sources, target.span)?;
                ref_locations.push(Location::new(target_uri, target_range));
            }
        }
        let ref_count = ref_locations.len();
        let ref_title = if ref_count == 1 {
            "1 reference".to_owned()
        } else {
            format!("{ref_count} references")
        };
        let ref_args = vec![
            serde_json::to_value(doc_uri).unwrap_or(serde_json::Value::Null),
            serde_json::to_value(range.start).unwrap_or(serde_json::Value::Null),
            serde_json::to_value(&ref_locations).unwrap_or(serde_json::Value::Null),
        ];
        lenses.push(CodeLens {
            range,
            command: Some(Command {
                title: ref_title,
                command: "koven.showReferences".to_owned(),
                arguments: Some(ref_args),
            }),
            data: None,
        });

        if is_interface_decl(decl, typed, parsed_file) {
            let impl_locations = match super::implementations(
                snapshot,
                source_unit,
                name_span.start(),
                &uri_for_unit,
            )? {
                Some(GotoDefinitionResponse::Scalar(loc)) => vec![loc],
                Some(GotoDefinitionResponse::Array(locs)) => locs,
                Some(GotoDefinitionResponse::Link(links)) => links
                    .into_iter()
                    .map(|l| Location::new(l.target_uri, l.target_selection_range))
                    .collect(),
                None => Vec::new(),
            };
            let impl_count = impl_locations.len();
            let impl_title = if impl_count == 1 {
                "1 implementation".to_owned()
            } else {
                format!("{impl_count} implementations")
            };
            let impl_args = vec![
                serde_json::to_value(doc_uri).unwrap_or(serde_json::Value::Null),
                serde_json::to_value(range.start).unwrap_or(serde_json::Value::Null),
                serde_json::to_value(&impl_locations).unwrap_or(serde_json::Value::Null),
            ];
            lenses.push(CodeLens {
                range,
                command: Some(Command {
                    title: impl_title,
                    command: "koven.showImplementations".to_owned(),
                    arguments: Some(impl_args),
                }),
                data: None,
            });
        }
    }

    Ok(lenses)
}

fn is_interface_decl(
    decl: &UnitDeclaration,
    typed: Option<&lang_frontend::type_checking::CompilationUnitTypes>,
    parsed_file: Option<&ParsedFile>,
) -> bool {
    if decl.kind() != FrontSymbolKind::Classifier {
        return false;
    }
    if let Some(nominal) = typed
        .and_then(|t| t.signatures().declaration(decl.id()))
        .and_then(|s| s.nominal())
    {
        return nominal.kind() == NominalKind::Interface;
    }
    if let Some(parsed) = parsed_file
        && let Ok(node) = parsed.ast().items().get(decl.root())
    {
        let payload = match node.payload() {
            Item::Modified { declaration, .. } => parsed
                .ast()
                .items()
                .get(*declaration)
                .ok()
                .map(|n| n.payload()),
            other => Some(other),
        };
        if let Some(Item::Classifier(classifier)) = payload {
            return matches!(classifier.kind, ClassifierKind::Interface { .. });
        }
    }
    false
}
