//! 伴生常量补全逻辑（独立拆分以保持 `completion.rs` 精简）。

use std::collections::BTreeMap;

use lang_frontend::{
    name_resolution::{CompilationUnitNames, UnitDeclaration, UnitSymbolId},
    parser::{Item, NameMarker, ParsedFile, VisibilityModifier},
    type_checking::CompilationUnitTypes,
};
use lsp_types::{CompletionItem, CompletionItemKind};

use super::{insert_item, matches_prefix};
use crate::ide_features::format_unit_type;

pub(super) fn add_companion_constant_completions(
    decl: &UnitDeclaration,
    parsed_files: &[ParsedFile],
    names: &CompilationUnitNames,
    typed: &CompilationUnitTypes,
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
    let unit_names = names
        .source_units()
        .iter()
        .find(|u| u.source_unit() == decl.source_unit());

    for &member_id in &body.members {
        let Ok(member_node) = parsed.ast().items().get(member_id) else {
            continue;
        };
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
            let (is_private, inner_payload) = match comp_node.payload() {
                Item::Modified {
                    modifiers,
                    declaration,
                } => (
                    matches!(modifiers.visibility, Some(VisibilityModifier::Private(_))),
                    parsed
                        .ast()
                        .items()
                        .get(*declaration)
                        .ok()
                        .map(|n| n.payload()),
                ),
                other => (false, Some(other)),
            };
            if is_private && !inside_decl {
                continue;
            }
            if let Some(Item::Constant {
                name: NameMarker::Present(name_span),
                ..
            }) = inner_payload
                && let Some(sym) = unit_names.and_then(|u| {
                    u.resolution()
                        .symbols()
                        .iter()
                        .find(|s| s.span() == *name_span)
                })
                && matches_prefix(sym.name(), prefix_lower)
            {
                let detail = typed
                    .symbol_type(UnitSymbolId::new(decl.source_unit(), sym.id()))
                    .and_then(|ty| format_unit_type(ty, typed, names));
                insert_item(items, sym.name(), CompletionItemKind::CONSTANT, detail, "0");
            }
        }
    }
}
