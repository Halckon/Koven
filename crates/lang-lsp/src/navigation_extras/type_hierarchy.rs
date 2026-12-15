//! `textDocument/prepareTypeHierarchy`、`typeHierarchy/supertypes` 与 `typeHierarchy/subtypes` 实现（SPEC-0392 §845）。

use std::collections::{BTreeSet, HashMap};

use lang_frontend::{
    name_resolution::{DeclarationId, Namespace, SourceUnitId, UnitDeclaration},
    parser::{ClassifierKind, Item, NameMarker, ParsedFile, TypeRef},
    source::{SourceMap, Span},
    type_checking::{NominalKind, UnitTypeKind},
};
use lsp_types::{SymbolKind, TypeHierarchyItem, Uri};

use crate::{
    position_adapter::{PositionMappingError, span_range},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

#[derive(Clone, Debug)]
struct ClassifierRecord {
    decl_id: DeclarationId,
    source_unit: SourceUnitId,
    name: String,
    name_span: Span,
    outer_span: Span,
    kind: SymbolKind,
    detail: Option<String>,
    direct_supers: Vec<DeclarationId>,
}

fn collect_classifiers(snapshot: &UnitAnalysisSnapshot) -> Vec<ClassifierRecord> {
    let names = snapshot.name_snapshot().names();
    let typed = snapshot.typed();
    let parsed_files = snapshot.name_snapshot().parsed_files();

    // Map `(source_unit_idx, name_span_start, name_span_end) -> DeclarationId` for fast lookup.
    let mut decl_by_span: HashMap<(usize, usize, usize), DeclarationId> = HashMap::new();
    for decl in names.index().declarations() {
        if decl.namespace() == Namespace::Type {
            decl_by_span.insert(
                (
                    decl.source_unit().index(),
                    decl.name_span().start(),
                    decl.name_span().end(),
                ),
                decl.id(),
            );
        }
    }

    let mut out = Vec::new();
    for decl in names.index().declarations() {
        if decl.namespace() != Namespace::Type {
            continue;
        }
        let parsed = parsed_files
            .iter()
            .find(|p| p.source_id() == decl.name_span().source_id());
        let Some((outer_span, ast_kind, ast_supers)) =
            find_classifier_ast_info(parsed, decl, snapshot, &decl_by_span)
        else {
            continue;
        };

        let kind = typed
            .and_then(|t| t.signatures().declaration(decl.id()))
            .and_then(|s| s.nominal())
            .map(|n| match n.kind() {
                NominalKind::Interface => SymbolKind::INTERFACE,
                NominalKind::EnumClass => SymbolKind::ENUM,
                NominalKind::Object => SymbolKind::OBJECT,
                NominalKind::Class | NominalKind::ValueClass => SymbolKind::CLASS,
            })
            .unwrap_or(ast_kind);

        let direct_supers = if !ast_supers.is_empty() {
            ast_supers
        } else if let Some(typed) = typed
            && let Some(nominal) = typed
                .signatures()
                .declaration(decl.id())
                .and_then(|s| s.nominal())
        {
            // Fallback: compute direct supertypes via transitive reduction of `nominal.interfaces()`.
            let all_ifaces: Vec<DeclarationId> = nominal
                .interfaces()
                .iter()
                .filter_map(|&ty| match typed.types().get(ty) {
                    Some(UnitTypeKind::Nominal { declaration, .. }) => Some(*declaration),
                    _ => None,
                })
                .collect();
            let mut transitive_ancestors: BTreeSet<DeclarationId> = BTreeSet::new();
            for &iface_id in &all_ifaces {
                if let Some(iface_nom) = typed
                    .signatures()
                    .declaration(iface_id)
                    .and_then(|s| s.nominal())
                {
                    for &anc_ty in iface_nom.interfaces() {
                        if let Some(UnitTypeKind::Nominal { declaration, .. }) =
                            typed.types().get(anc_ty)
                            && *declaration != iface_id
                        {
                            transitive_ancestors.insert(*declaration);
                        }
                    }
                }
            }
            all_ifaces
                .into_iter()
                .filter(|id| !transitive_ancestors.contains(id))
                .collect()
        } else {
            Vec::new()
        };

        let detail = names
            .index()
            .packages()
            .get(decl.package().index())
            .and_then(|p| p.name())
            .filter(|n| !n.is_default())
            .map(|n| n.segments().join("."));

        out.push(ClassifierRecord {
            decl_id: decl.id(),
            source_unit: decl.source_unit(),
            name: decl.name().to_owned(),
            name_span: decl.name_span(),
            outer_span,
            kind,
            detail,
            direct_supers,
        });
    }
    out
}

fn find_classifier_ast_info(
    parsed: Option<&ParsedFile>,
    decl: &UnitDeclaration,
    snapshot: &UnitAnalysisSnapshot,
    decl_by_span: &HashMap<(usize, usize, usize), DeclarationId>,
) -> Option<(Span, SymbolKind, Vec<DeclarationId>)> {
    let parsed = parsed?;
    let modified_spans: HashMap<usize, Span> = parsed
        .ast()
        .items()
        .iter()
        .filter_map(|(_, node)| match node.payload() {
            Item::Modified { declaration, .. } => Some((declaration.index(), node.span())),
            _ => None,
        })
        .collect();

    for (item_id, node) in parsed.ast().items().iter() {
        let Item::Classifier(classifier) = node.payload() else {
            continue;
        };
        if classifier.name != NameMarker::Present(decl.name_span()) {
            continue;
        }
        let outer_span = modified_spans
            .get(&item_id.index())
            .copied()
            .unwrap_or_else(|| node.span());
        let kind = match classifier.kind {
            ClassifierKind::Interface { .. } => SymbolKind::INTERFACE,
            ClassifierKind::EnumClass { .. } => SymbolKind::ENUM,
            ClassifierKind::Object { .. } => SymbolKind::OBJECT,
            ClassifierKind::Class { .. } | ClassifierKind::ValueClass { .. } => SymbolKind::CLASS,
        };
        let mut direct_supers = Vec::new();
        for entry in &classifier.supertypes {
            let Ok(type_node) = parsed.ast().type_refs().get(entry.type_ref) else {
                continue;
            };
            let TypeRef::Qualified { segments, .. } = type_node.payload() else {
                continue;
            };
            let Some(last) = segments.last() else {
                continue;
            };
            for target in snapshot
                .definitions()
                .targets_at(decl.source_unit(), last.name_span.start())
            {
                let key = (
                    target.source_unit.index(),
                    target.span.start(),
                    target.span.end(),
                );
                if let Some(&super_id) = decl_by_span.get(&key)
                    && super_id != decl.id()
                    && !direct_supers.contains(&super_id)
                {
                    direct_supers.push(super_id);
                }
            }
        }
        return Some((outer_span, kind, direct_supers));
    }
    None
}

fn to_hierarchy_item<F>(
    rec: &ClassifierRecord,
    sources: &SourceMap,
    uri_for_unit: &F,
) -> Result<Option<TypeHierarchyItem>, PositionMappingError>
where
    F: Fn(SourceUnitId) -> Option<Uri>,
{
    let Some(uri) = uri_for_unit(rec.source_unit) else {
        return Ok(None);
    };
    let range = span_range(sources, rec.outer_span)?;
    let selection_range = span_range(sources, rec.name_span)?;
    let data = serde_json::json!({
        "sourceUnit": rec.source_unit.index(),
        "nameStart": rec.name_span.start(),
        "nameEnd": rec.name_span.end(),
    });
    Ok(Some(TypeHierarchyItem {
        name: rec.name.clone(),
        kind: rec.kind,
        tags: None,
        detail: rec.detail.clone(),
        uri,
        range,
        selection_range,
        data: Some(data),
    }))
}

fn parse_item_key(item: &TypeHierarchyItem) -> Option<(usize, usize, usize)> {
    let data = item.data.as_ref()?;
    let su = data.get("sourceUnit")?.as_u64()? as usize;
    let start = data.get("nameStart")?.as_u64()? as usize;
    let end = data.get("nameEnd")?.as_u64()? as usize;
    Some((su, start, end))
}

fn record_span_key(rec: &ClassifierRecord) -> (usize, usize, usize) {
    (
        rec.source_unit.index(),
        rec.name_span.start(),
        rec.name_span.end(),
    )
}

pub(crate) fn prepare_type_hierarchy<F>(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    offset: usize,
    uri_for_unit: F,
) -> Result<Option<Vec<TypeHierarchyItem>>, PositionMappingError>
where
    F: Fn(SourceUnitId) -> Option<Uri>,
{
    let sources = snapshot.name_snapshot().sources();
    let records = collect_classifiers(snapshot);
    let by_span: HashMap<(usize, usize, usize), &ClassifierRecord> = records
        .iter()
        .map(|rec| (record_span_key(rec), rec))
        .collect();

    let mut matched: Vec<(usize, usize, usize)> = Vec::new();
    // 1. Direct classifier declaration name under cursor.
    for rec in &records {
        if rec.source_unit == source_unit
            && rec.name_span.start() <= offset
            && offset <= rec.name_span.end()
        {
            let key = record_span_key(rec);
            if !matched.contains(&key) {
                matched.push(key);
            }
        }
    }
    // 2. Type reference / constructor reference targeting a classifier declaration.
    if matched.is_empty() {
        for target in snapshot.definitions().targets_at(source_unit, offset) {
            let key = (
                target.source_unit.index(),
                target.span.start(),
                target.span.end(),
            );
            if by_span.contains_key(&key) && !matched.contains(&key) {
                matched.push(key);
            }
        }
    }

    if matched.is_empty() {
        return Ok(None);
    }
    let mut items = Vec::with_capacity(matched.len());
    for key in matched {
        if let Some(rec) = by_span.get(&key)
            && let Some(item) = to_hierarchy_item(rec, sources, &uri_for_unit)?
        {
            items.push(item);
        }
    }
    Ok((!items.is_empty()).then_some(items))
}

pub(crate) fn supertypes<F>(
    snapshot: &UnitAnalysisSnapshot,
    item: &TypeHierarchyItem,
    uri_for_unit: F,
) -> Result<Vec<TypeHierarchyItem>, PositionMappingError>
where
    F: Fn(SourceUnitId) -> Option<Uri>,
{
    let Some(target_key) = parse_item_key(item) else {
        return Ok(Vec::new());
    };
    let sources = snapshot.name_snapshot().sources();
    let records = collect_classifiers(snapshot);
    let by_id: HashMap<DeclarationId, &ClassifierRecord> =
        records.iter().map(|rec| (rec.decl_id, rec)).collect();
    let Some(current) = records
        .iter()
        .find(|rec| record_span_key(rec) == target_key)
    else {
        return Ok(Vec::new());
    };

    let mut out = Vec::new();
    for &super_id in &current.direct_supers {
        if let Some(super_rec) = by_id.get(&super_id)
            && let Some(hi) = to_hierarchy_item(super_rec, sources, &uri_for_unit)?
        {
            out.push(hi);
        }
    }
    out.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then_with(|| a.uri.as_str().cmp(b.uri.as_str()))
    });
    Ok(out)
}

pub(crate) fn subtypes<F>(
    snapshot: &UnitAnalysisSnapshot,
    item: &TypeHierarchyItem,
    uri_for_unit: F,
) -> Result<Vec<TypeHierarchyItem>, PositionMappingError>
where
    F: Fn(SourceUnitId) -> Option<Uri>,
{
    let Some(target_key) = parse_item_key(item) else {
        return Ok(Vec::new());
    };
    let sources = snapshot.name_snapshot().sources();
    let records = collect_classifiers(snapshot);
    let Some(current) = records
        .iter()
        .find(|rec| record_span_key(rec) == target_key)
    else {
        return Ok(Vec::new());
    };
    let target_id = current.decl_id;

    let mut out = Vec::new();
    for rec in &records {
        if rec.direct_supers.contains(&target_id)
            && let Some(hi) = to_hierarchy_item(rec, sources, &uri_for_unit)?
        {
            out.push(hi);
        }
    }
    out.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then_with(|| a.uri.as_str().cmp(b.uri.as_str()))
    });
    Ok(out)
}
