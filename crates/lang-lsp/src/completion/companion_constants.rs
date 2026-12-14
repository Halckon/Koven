//! 伴生常量补全逻辑（独立拆分以保持 `completion.rs` 精简）。

use std::collections::BTreeMap;

use lang_frontend::{
    name_resolution::{
        CompilationUnitNames, DeclarationVisibility, SourceUnitId, UnitDeclaration, UnitSymbolId,
    },
    parser::{ClassifierKind, Item, NameMarker, ParsedFile, VisibilityModifier},
    type_checking::CompilationUnitTypes,
};
use lsp_types::{CompletionItem, CompletionItemKind};

use super::{insert_item, matches_prefix};
use crate::ide_features::format_unit_type;

#[allow(clippy::too_many_arguments)]
pub(super) fn add_companion_constant_completions(
    decl: &UnitDeclaration,
    parsed_files: &[ParsedFile],
    names: &CompilationUnitNames,
    typed: &CompilationUnitTypes,
    caller: SourceUnitId,
    inside_decl: bool,
    prefix_lower: &str,
    items: &mut BTreeMap<String, CompletionItem>,
) {
    let Some(parsed) = parsed_files
        .iter()
        .find(|p| p.source_id() == decl.name_span().source_id())
    else {
        return;
    };
    let Ok(root_node) = parsed.ast().items().get(decl.root()) else {
        return;
    };
    let classifier_item = match root_node.payload() {
        Item::Modified { declaration, .. } => parsed
            .ast()
            .items()
            .get(*declaration)
            .ok()
            .map(|n| n.payload()),
        other => Some(other),
    };
    let Some(Item::Classifier(classifier)) = classifier_item else {
        return;
    };
    let Some(body) = &classifier.body else {
        return;
    };
    let is_object = matches!(classifier.kind, ClassifierKind::Object { .. });
    let resolution = names
        .source_units()
        .iter()
        .find(|u| u.source_unit() == decl.source_unit())
        .map(|u| u.resolution());

    for &member_id in &body.members {
        let Ok(member_node) = parsed.ast().items().get(member_id) else {
            continue;
        };
        if is_object {
            push_constant_item(
                parsed,
                member_node.payload(),
                decl,
                resolution,
                names,
                typed,
                caller,
                inside_decl,
                prefix_lower,
                items,
            );
        }
        let member_payload = match member_node.payload() {
            Item::Modified { declaration, .. } => parsed
                .ast()
                .items()
                .get(*declaration)
                .ok()
                .map(|n| n.payload()),
            other => Some(other),
        };
        let Some(Item::Companion(comp)) = member_payload else {
            continue;
        };
        for &comp_item_id in &comp.body.members {
            let Ok(comp_node) = parsed.ast().items().get(comp_item_id) else {
                continue;
            };
            push_constant_item(
                parsed,
                comp_node.payload(),
                decl,
                resolution,
                names,
                typed,
                caller,
                inside_decl,
                prefix_lower,
                items,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn push_constant_item(
    parsed: &ParsedFile,
    payload: &Item,
    decl: &UnitDeclaration,
    resolution: Option<&lang_frontend::name_resolution::NameResolution>,
    names: &CompilationUnitNames,
    typed: &CompilationUnitTypes,
    caller: SourceUnitId,
    inside_decl: bool,
    prefix_lower: &str,
    items: &mut BTreeMap<String, CompletionItem>,
) {
    let (visibility, inner_payload) = match payload {
        Item::Modified {
            modifiers,
            declaration,
        } => (
            match modifiers.visibility {
                Some(VisibilityModifier::Private(_)) => DeclarationVisibility::Private,
                Some(VisibilityModifier::Internal(_)) => DeclarationVisibility::Internal,
                _ => DeclarationVisibility::Public,
            },
            parsed
                .ast()
                .items()
                .get(*declaration)
                .ok()
                .map(|n| n.payload()),
        ),
        other => (DeclarationVisibility::Public, Some(other)),
    };
    if !crate::scope_query::member_accessible(names, caller, decl, visibility, inside_decl) {
        return;
    }
    if let Some(Item::Constant {
        name: NameMarker::Present(name_span),
        ..
    }) = inner_payload
        && let Some(sym) =
            resolution.and_then(|r| r.symbols().iter().find(|s| s.span() == *name_span))
        && matches_prefix(sym.name(), prefix_lower)
    {
        let detail = typed
            .symbol_type(UnitSymbolId::new(decl.source_unit(), sym.id()))
            .and_then(|ty| format_unit_type(ty, typed, names));
        insert_item(items, sym.name(), CompletionItemKind::CONSTANT, detail, "0");
    }
}
