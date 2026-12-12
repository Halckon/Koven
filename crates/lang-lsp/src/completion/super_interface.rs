//! `super<Interface>.` 默认方法补全逻辑（独立拆分以保持 `completion.rs` 精简）。

use std::collections::BTreeMap;

use lang_frontend::{
    name_resolution::{CompilationUnitNames, DeclarationId, SourceUnitId, UnitDeclaration},
    parser::ParsedFile,
    type_checking::{CompilationUnitTypes, UnitNominalSignature, UnitTypeId, UnitTypeKind},
};
use lsp_types::{CompletionItem, CompletionItemKind};

use super::{insert_item, matches_prefix};
use crate::{
    ide_features::nominal_type_substitutions, scope_query::is_inside_nominal_decl,
    symbols::format_callable_detail_with_substitutions as format_subst_callable,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn add_super_interface_completions(
    iface_decl: &UnitDeclaration,
    iface_nominal: &UnitNominalSignature,
    iface_args: &[UnitTypeId],
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed_files: &[ParsedFile],
    source_unit: SourceUnitId,
    cursor_offset: usize,
    prefix_lower: &str,
    items: &mut BTreeMap<String, CompletionItem>,
) {
    type SigKey = (String, crate::signature_help::CallableSignatureKey);
    let base_subst = nominal_type_substitutions(iface_nominal, iface_args);
    let mut declared_by: Vec<(SigKey, Vec<DeclarationId>)> = Vec::new();
    let mut record_decl = |sig_key: SigKey, owner_id: DeclarationId| {
        if let Some((_, owners)) = declared_by.iter_mut().find(|(k, _)| *k == sig_key) {
            if !owners.contains(&owner_id) {
                owners.push(owner_id);
            }
        } else {
            declared_by.push((sig_key, vec![owner_id]));
        }
    };

    let direct_subst = [base_subst.clone()];
    for member in iface_nominal.members() {
        if crate::scope_query::is_abstract_interface_method(parsed_files, member.name_span()) {
            continue;
        }
        let key = (
            member.name().to_owned(),
            crate::signature_help::callable_signature_key(member, typed, names, &direct_subst),
        );
        record_decl(key, iface_decl.id());
    }
    let mut super_ifaces = Vec::new();
    for &super_ty in iface_nominal.interfaces() {
        let Some(UnitTypeKind::Nominal {
            declaration: super_id,
            arguments: super_args,
        }) = typed.types().get(super_ty)
        else {
            continue;
        };
        let Some(super_decl) = names
            .index()
            .declarations()
            .iter()
            .find(|d| d.id() == *super_id)
        else {
            continue;
        };
        let Some(super_nominal) = typed
            .signatures()
            .declaration(*super_id)
            .and_then(|s| s.nominal())
        else {
            continue;
        };
        let subst = [
            nominal_type_substitutions(super_nominal, super_args),
            base_subst.clone(),
        ];
        for member in super_nominal.members() {
            if crate::scope_query::is_abstract_interface_method(parsed_files, member.name_span()) {
                continue;
            }
            let key = (
                member.name().to_owned(),
                crate::signature_help::callable_signature_key(member, typed, names, &subst),
            );
            record_decl(key, *super_id);
        }
        super_ifaces.push((super_decl, super_nominal, subst));
    }

    let is_shadowed = |owner_id: DeclarationId, key: &SigKey| {
        declared_by
            .iter()
            .find(|(k, _)| k == key)
            .is_some_and(|(_, owners)| {
                owners.iter().any(|&other| {
                    other != owner_id
                        && typed
                            .signatures()
                            .declaration(other)
                            .and_then(|s| s.nominal())
                            .is_some_and(|other_nom| {
                                other_nom.interfaces().iter().any(|&ty| {
                                    matches!(
                                        typed.types().get(ty),
                                        Some(UnitTypeKind::Nominal { declaration, .. })
                                            if *declaration == owner_id
                                    )
                                })
                            })
                })
            })
    };

    let inside_iface = is_inside_nominal_decl(parsed_files, iface_decl, source_unit, cursor_offset);
    for member in iface_nominal.members() {
        if crate::scope_query::member_accessible(
            names,
            source_unit,
            iface_decl,
            member.visibility(),
            inside_iface,
        ) && !crate::scope_query::is_abstract_interface_method(parsed_files, member.name_span())
            && matches_prefix(member.name(), prefix_lower)
        {
            insert_item(
                items,
                member.name(),
                CompletionItemKind::METHOD,
                Some(format_subst_callable(member, typed, names, &direct_subst)),
                "1",
            );
        }
    }
    for (super_decl, super_nominal, subst) in super_ifaces {
        let inside_super =
            is_inside_nominal_decl(parsed_files, super_decl, source_unit, cursor_offset);
        for member in super_nominal.members() {
            if !crate::scope_query::member_accessible(
                names,
                source_unit,
                super_decl,
                member.visibility(),
                inside_super,
            ) || crate::scope_query::is_abstract_interface_method(
                parsed_files,
                member.name_span(),
            ) || !matches_prefix(member.name(), prefix_lower)
            {
                continue;
            }
            let key = (
                member.name().to_owned(),
                crate::signature_help::callable_signature_key(member, typed, names, &subst),
            );
            if is_shadowed(super_decl.id(), &key) {
                continue;
            }
            insert_item(
                items,
                member.name(),
                CompletionItemKind::METHOD,
                Some(format_subst_callable(member, typed, names, &subst)),
                "2",
            );
        }
    }
}
