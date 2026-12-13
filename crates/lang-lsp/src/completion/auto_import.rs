//! Cross-package unimported accessible declaration completions with `additionalTextEdits` auto-import.

use std::collections::BTreeMap;

use lang_frontend::{
    name_resolution::{DeclarationVisibility, PackageId},
    parser::ParsedFile,
    source::SourceId,
};
use lsp_types::{CompletionItem, Range, TextEdit};

use super::{decl_completion_kind, decl_detail, matches_prefix, resolve, snippet_context};
use crate::{
    code_actions::import_insertion_point,
    ide_features::doc_comments::{doc_for_declaration, markdown_documentation},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn collect_auto_import_completions(
    snapshot: &UnitAnalysisSnapshot,
    source_id: SourceId,
    parsed_file: Option<&ParsedFile>,
    current_pkg: Option<PackageId>,
    doc_uri: Option<&lsp_types::Uri>,
    offset: usize,
    prefix_lower: &str,
    existing_items: &BTreeMap<String, CompletionItem>,
) -> BTreeMap<String, CompletionItem> {
    let mut auto_imports: BTreeMap<String, CompletionItem> = BTreeMap::new();
    let names = snapshot.name_snapshot().names();
    let typed = snapshot.typed();
    let sources = snapshot.name_snapshot().sources();
    let parsed_files = snapshot.name_snapshot().parsed_files();

    if prefix_lower.is_empty()
        || snippet_context::is_inside_package_or_import_header(snapshot, source_id, offset)
        || snippet_context::is_declaration_name_position(snapshot, source_id, offset)
    {
        return auto_imports;
    }

    let Ok(text) = sources.source_text(source_id) else {
        return auto_imports;
    };
    let Ok((insert_pos, insert_prefix, insert_suffix)) =
        import_insertion_point(sources, source_id, parsed_file, text)
    else {
        return auto_imports;
    };

    let embedded = names.builtin_display_source();
    for decl in names.index().declarations() {
        if Some(decl.name_span().source_id()) == embedded
            || Some(decl.package()) == current_pkg
            || !matches!(
                decl.visibility(),
                DeclarationVisibility::Public | DeclarationVisibility::Internal
            )
            || !matches_prefix(decl.name(), prefix_lower)
            || existing_items.contains_key(decl.name())
        {
            continue;
        }
        let Some(pkg_name) = names
            .index()
            .packages()
            .get(decl.package().index())
            .and_then(|p| p.name())
        else {
            continue;
        };
        let fqn = if pkg_name.is_default() {
            decl.name().to_owned()
        } else {
            format!("{}.{}", pkg_name.segments().join("."), decl.name())
        };
        if auto_imports.contains_key(&fqn) {
            continue;
        }
        let base_detail = typed.and_then(|t| decl_detail(decl.id(), t, names));
        let detail = match base_detail {
            Some(d) => Some(format!("{d} (import {fqn})")),
            None => Some(format!("import {fqn}")),
        };
        let edit = TextEdit::new(
            Range::new(insert_pos, insert_pos),
            format!("{insert_prefix}import {fqn}{insert_suffix}"),
        );
        let documentation =
            doc_for_declaration(sources, parsed_files, decl).map(markdown_documentation);
        auto_imports.insert(
            fqn.clone(),
            CompletionItem {
                label: decl.name().to_owned(),
                kind: Some(decl_completion_kind(decl, typed)),
                detail,
                documentation,
                sort_text: Some(format!("2z_{}_{fqn}", decl.name())),
                additional_text_edits: Some(vec![edit]),
                data: doc_uri.map(|uri| {
                    resolve::completion_item_data(uri, decl.source_unit(), decl.name_span().start())
                }),
                ..CompletionItem::default()
            },
        );
    }

    auto_imports
}
