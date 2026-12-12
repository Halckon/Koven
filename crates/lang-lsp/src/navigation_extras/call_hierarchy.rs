//! `textDocument/prepareCallHierarchy`、`callHierarchy/incomingCalls` 与 `callHierarchy/outgoingCalls` 实现（SPEC-0392 §844）。

use std::collections::{BTreeMap, HashMap};

use lang_frontend::{
    name_resolution::SourceUnitId,
    parser::{Item, NameMarker, ParsedFile},
    source::{SourceId, SourceMap, Span},
};
use lsp_types::{
    CallHierarchyIncomingCall, CallHierarchyItem, CallHierarchyOutgoingCall, Range, SymbolKind, Uri,
};

use crate::{
    position_adapter::{PositionMappingError, span_range},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

#[derive(Clone, Debug)]
struct CallableRecord {
    source_unit: SourceUnitId,
    name_span: Span,
    outer_span: Span,
    name: String,
    kind: SymbolKind,
    detail: Option<String>,
}

type CallableKey = (usize, usize, usize);

fn callable_key(source_unit: SourceUnitId, name_span: Span) -> CallableKey {
    (source_unit.index(), name_span.start(), name_span.end())
}

fn collect_callables(snapshot: &UnitAnalysisSnapshot) -> Vec<CallableRecord> {
    let sources = snapshot.name_snapshot().sources();
    let names = snapshot.name_snapshot().names();
    let parsed_files = snapshot.name_snapshot().parsed_files();
    let mut out = Vec::new();

    for su in names.index().source_units() {
        let Some(parsed) = parsed_files
            .iter()
            .find(|p| p.source_id() == su.source_id())
        else {
            continue;
        };
        let pkg_detail = names
            .index()
            .packages()
            .get(su.package().index())
            .and_then(|p| p.name())
            .filter(|n| !n.is_default())
            .map(|n| n.segments().join("."));
        collect_file_callables(
            su.id(),
            su.source_id(),
            parsed,
            sources,
            pkg_detail.as_deref(),
            &mut out,
        );
    }
    out
}

fn collect_file_callables(
    source_unit: SourceUnitId,
    source_id: SourceId,
    parsed: &ParsedFile,
    sources: &SourceMap,
    pkg_detail: Option<&str>,
    out: &mut Vec<CallableRecord>,
) {
    let modified_spans: HashMap<usize, Span> = parsed
        .ast()
        .items()
        .iter()
        .filter_map(|(_, node)| match node.payload() {
            Item::Modified { declaration, .. } => Some((declaration.index(), node.span())),
            _ => None,
        })
        .collect();

    // Map member item indices to their owner classifier name for `SymbolKind::METHOD` and `detail`.
    let mut member_owner: HashMap<usize, String> = HashMap::new();
    for (_, node) in parsed.ast().items().iter() {
        if let Item::Classifier(c) = node.payload() {
            let owner_name = match c.name {
                NameMarker::Present(s) => sources.slice(s).unwrap_or("").to_owned(),
                _ => String::new(),
            };
            if let Some(body) = &c.body {
                for &m_id in &body.members {
                    register_member_owner(parsed, m_id, &owner_name, &mut member_owner);
                }
            }
        }
    }

    for (item_id, node) in parsed.ast().items().iter() {
        let Item::Function {
            name: NameMarker::Present(name_span),
            ..
        } = node.payload()
        else {
            continue;
        };
        if name_span.source_id() != source_id {
            continue;
        }
        let Ok(name) = sources.slice(*name_span) else {
            continue;
        };
        let outer_span = modified_spans
            .get(&item_id.index())
            .copied()
            .unwrap_or_else(|| node.span());
        let (kind, detail) = if let Some(owner) = member_owner.get(&item_id.index()) {
            (
                SymbolKind::METHOD,
                (!owner.is_empty()).then(|| owner.clone()),
            )
        } else {
            (SymbolKind::FUNCTION, pkg_detail.map(str::to_owned))
        };
        out.push(CallableRecord {
            source_unit,
            name_span: *name_span,
            outer_span,
            name: name.to_owned(),
            kind,
            detail,
        });
    }
}

fn register_member_owner(
    parsed: &ParsedFile,
    item_id: lang_frontend::ast::ItemId,
    owner_name: &str,
    member_owner: &mut HashMap<usize, String>,
) {
    let Ok(node) = parsed.ast().items().get(item_id) else {
        return;
    };
    match node.payload() {
        Item::Modified { declaration, .. } => {
            register_member_owner(parsed, *declaration, owner_name, member_owner);
        }
        Item::Companion(comp) => {
            for &m_id in &comp.body.members {
                register_member_owner(parsed, m_id, owner_name, member_owner);
            }
        }
        Item::Function { .. } => {
            member_owner.insert(item_id.index(), owner_name.to_owned());
        }
        _ => {}
    }
}

fn to_hierarchy_item<F>(
    rec: &CallableRecord,
    sources: &SourceMap,
    uri_for_unit: &F,
) -> Result<Option<CallHierarchyItem>, PositionMappingError>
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
    Ok(Some(CallHierarchyItem {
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

fn parse_item_key(item: &CallHierarchyItem) -> Option<CallableKey> {
    let data = item.data.as_ref()?;
    let su = data.get("sourceUnit")?.as_u64()? as usize;
    let start = data.get("nameStart")?.as_u64()? as usize;
    let end = data.get("nameEnd")?.as_u64()? as usize;
    Some((su, start, end))
}

pub(crate) fn prepare_call_hierarchy<F>(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    offset: usize,
    uri_for_unit: F,
) -> Result<Option<Vec<CallHierarchyItem>>, PositionMappingError>
where
    F: Fn(SourceUnitId) -> Option<Uri>,
{
    let sources = snapshot.name_snapshot().sources();
    let callables = collect_callables(snapshot);
    let by_key: HashMap<CallableKey, &CallableRecord> = callables
        .iter()
        .map(|rec| (callable_key(rec.source_unit, rec.name_span), rec))
        .collect();

    let mut matched_keys: Vec<CallableKey> = Vec::new();
    // 1. Direct declaration name under cursor.
    for rec in &callables {
        if rec.source_unit == source_unit
            && rec.name_span.start() <= offset
            && offset <= rec.name_span.end()
        {
            let key = callable_key(rec.source_unit, rec.name_span);
            if !matched_keys.contains(&key) {
                matched_keys.push(key);
            }
        }
    }
    // 2. Resolved call site / reference targeting a callable declaration.
    if matched_keys.is_empty() {
        for target in snapshot.definitions().targets_at(source_unit, offset) {
            let key = callable_key(target.source_unit, target.span);
            if by_key.contains_key(&key) && !matched_keys.contains(&key) {
                matched_keys.push(key);
            }
        }
    }

    if matched_keys.is_empty() {
        return Ok(None);
    }
    let mut items = Vec::with_capacity(matched_keys.len());
    for key in matched_keys {
        if let Some(rec) = by_key.get(&key)
            && let Some(item) = to_hierarchy_item(rec, sources, &uri_for_unit)?
        {
            items.push(item);
        }
    }
    Ok((!items.is_empty()).then_some(items))
}

pub(crate) fn incoming_calls<F>(
    snapshot: &UnitAnalysisSnapshot,
    item: &CallHierarchyItem,
    uri_for_unit: F,
) -> Result<Vec<CallHierarchyIncomingCall>, PositionMappingError>
where
    F: Fn(SourceUnitId) -> Option<Uri>,
{
    let Some(target_key) = parse_item_key(item) else {
        return Ok(Vec::new());
    };
    let sources = snapshot.name_snapshot().sources();
    let names = snapshot.name_snapshot().names();
    let callables = collect_callables(snapshot);
    let by_key: HashMap<CallableKey, &CallableRecord> = callables
        .iter()
        .map(|rec| (callable_key(rec.source_unit, rec.name_span), rec))
        .collect();

    // Group call-site ranges by enclosing caller callable key.
    let mut callers: BTreeMap<CallableKey, Vec<Range>> = BTreeMap::new();
    for su in names.index().source_units() {
        let su_id = su.id();
        let unit_callables: Vec<&CallableRecord> = callables
            .iter()
            .filter(|c| c.source_unit == su_id)
            .collect();
        if unit_callables.is_empty() {
            continue;
        }
        for (ref_span, targets) in snapshot.definitions().entries_in_unit(su_id) {
            if callable_key(su_id, ref_span) == target_key {
                continue;
            }
            if !targets
                .iter()
                .any(|t| callable_key(t.source_unit, t.span) == target_key)
            {
                continue;
            }
            // Find the innermost enclosing callable containing `ref_span` (excluding its own name).
            let Some(caller) = unit_callables
                .iter()
                .copied()
                .filter(|c| {
                    c.outer_span.start() <= ref_span.start()
                        && ref_span.end() <= c.outer_span.end()
                        && ref_span != c.name_span
                })
                .min_by_key(|c| c.outer_span.end() - c.outer_span.start())
            else {
                continue;
            };
            let ref_range = span_range(sources, ref_span)?;
            callers
                .entry(callable_key(caller.source_unit, caller.name_span))
                .or_default()
                .push(ref_range);
        }
    }

    let mut out = Vec::with_capacity(callers.len());
    for (caller_key, mut from_ranges) in callers {
        let Some(caller_rec) = by_key.get(&caller_key) else {
            continue;
        };
        let Some(from) = to_hierarchy_item(caller_rec, sources, &uri_for_unit)? else {
            continue;
        };
        from_ranges.sort_by_key(|r| (r.start.line, r.start.character, r.end.line, r.end.character));
        from_ranges.dedup();
        out.push(CallHierarchyIncomingCall { from, from_ranges });
    }
    Ok(out)
}

pub(crate) fn outgoing_calls<F>(
    snapshot: &UnitAnalysisSnapshot,
    item: &CallHierarchyItem,
    uri_for_unit: F,
) -> Result<Vec<CallHierarchyOutgoingCall>, PositionMappingError>
where
    F: Fn(SourceUnitId) -> Option<Uri>,
{
    let Some(caller_key) = parse_item_key(item) else {
        return Ok(Vec::new());
    };
    let sources = snapshot.name_snapshot().sources();
    let callables = collect_callables(snapshot);
    let by_key: HashMap<CallableKey, &CallableRecord> = callables
        .iter()
        .map(|rec| (callable_key(rec.source_unit, rec.name_span), rec))
        .collect();
    let Some(caller_rec) = by_key.get(&caller_key) else {
        return Ok(Vec::new());
    };

    let mut callees: BTreeMap<CallableKey, Vec<Range>> = BTreeMap::new();
    for (ref_span, targets) in snapshot
        .definitions()
        .entries_in_unit(caller_rec.source_unit)
    {
        if ref_span.start() < caller_rec.outer_span.start()
            || ref_span.end() > caller_rec.outer_span.end()
            || ref_span == caller_rec.name_span
        {
            continue;
        }
        let ref_range = span_range(sources, ref_span)?;
        for target in targets {
            let tkey = callable_key(target.source_unit, target.span);
            if by_key.contains_key(&tkey) {
                callees.entry(tkey).or_default().push(ref_range);
            }
        }
    }

    let mut out = Vec::with_capacity(callees.len());
    for (callee_key, mut from_ranges) in callees {
        let Some(callee_rec) = by_key.get(&callee_key) else {
            continue;
        };
        let Some(to) = to_hierarchy_item(callee_rec, sources, &uri_for_unit)? else {
            continue;
        };
        from_ranges.sort_by_key(|r| (r.start.line, r.start.character, r.end.line, r.end.character));
        from_ranges.dedup();
        out.push(CallHierarchyOutgoingCall { to, from_ranges });
    }
    Ok(out)
}
