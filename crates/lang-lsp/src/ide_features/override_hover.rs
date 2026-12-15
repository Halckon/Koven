//! SPEC-0392 §924: `override` 方法悬停与补全解析的父接口来源标注及 KDoc 文档继承。

use std::collections::{BTreeMap, BTreeSet};

use lang_frontend::{
    name_resolution::{
        CompilationUnitNames, DeclarationId, Namespace, UnitDeclaration, UnitSymbolId,
    },
    parser::ParsedFile,
    source::{SourceMap, Span},
    type_checking::{
        CompilationUnitTypes, NominalKind, UnitCallableSignature, UnitNominalSignature, UnitTypeId,
        UnitTypeKind,
    },
};

use super::{doc_comments, nominal_type_substitutions};

/// 为 `override` 成员方法补充父接口来源说明（`Overrides \`Interface.method\``），
/// 并在重写方法无自身文档注释时继承父接口对应方法的 KDoc 文档。
pub(super) fn enrich_override_method_docs(
    sources: &SourceMap,
    names: &CompilationUnitNames,
    typed: Option<&CompilationUnitTypes>,
    parsed_files: &[ParsedFile],
    target_span: Span,
    own_docs: Option<String>,
) -> Option<String> {
    let typed = typed?;
    let (owner_decl, owner_nominal, override_member) =
        find_owner_member(names, typed, target_span)?;
    if owner_nominal.interfaces().is_empty() {
        return own_docs;
    }

    let member_key =
        crate::signature_help::callable_signature_key(override_member, typed, names, &[]);
    let (iface_name, iface_member) = find_overridden_interface_method(
        names,
        typed,
        owner_decl.id(),
        owner_nominal,
        override_member.name(),
        &member_key,
    )?;

    let origin = format!("Overrides `{iface_name}.{}`", iface_member.name());
    if let Some(own) = own_docs {
        return Some(format!("{own}\n\n{origin}"));
    }

    if let Some(inherited) =
        doc_comments::doc_for_name_span(sources, parsed_files, iface_member.name_span())
    {
        return Some(format!("{origin}\n\n{inherited}"));
    }

    Some(origin)
}

fn find_owner_member<'a>(
    names: &'a CompilationUnitNames,
    typed: &'a CompilationUnitTypes,
    target_span: Span,
) -> Option<(
    &'a UnitDeclaration,
    &'a UnitNominalSignature,
    &'a UnitCallableSignature,
)> {
    for decl in names.index().declarations() {
        if decl.namespace() != Namespace::Type {
            continue;
        }
        let Some(nominal) = typed
            .signatures()
            .declaration(decl.id())
            .and_then(|s| s.nominal())
        else {
            continue;
        };
        if let Some(member) = nominal
            .members()
            .iter()
            .find(|m| m.name_span() == target_span)
        {
            return Some((decl, nominal, member));
        }
    }
    None
}

fn find_overridden_interface_method<'a>(
    names: &'a CompilationUnitNames,
    typed: &'a CompilationUnitTypes,
    owner_id: DeclarationId,
    owner_nominal: &'a UnitNominalSignature,
    method_name: &str,
    member_key: &crate::signature_help::CallableSignatureKey,
) -> Option<(&'a str, &'a UnitCallableSignature)> {
    let mut visited = BTreeSet::new();
    visited.insert(owner_id);
    let mut queue: Vec<(UnitTypeId, Vec<BTreeMap<UnitSymbolId, UnitTypeId>>)> = owner_nominal
        .interfaces()
        .iter()
        .copied()
        .map(|ty| (ty, Vec::new()))
        .collect();

    let mut steps = 0_usize;
    while let Some((iface_ty, outer_subst)) = queue.first().cloned() {
        queue.remove(0);
        steps += 1;
        if steps > 32 {
            break;
        }
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = typed.types().get(iface_ty)
        else {
            continue;
        };
        if !visited.insert(*declaration) {
            continue;
        }
        let Some(iface_decl) = names
            .index()
            .declarations()
            .iter()
            .find(|d| d.id() == *declaration && d.namespace() == Namespace::Type)
        else {
            continue;
        };
        let Some(iface_nominal) = typed
            .signatures()
            .declaration(iface_decl.id())
            .and_then(|s| s.nominal())
        else {
            continue;
        };
        if iface_nominal.kind() != NominalKind::Interface {
            continue;
        }

        let mut subst_chain = Vec::with_capacity(outer_subst.len() + 1);
        subst_chain.push(nominal_type_substitutions(iface_nominal, arguments));
        subst_chain.extend(outer_subst);

        for iface_member in iface_nominal.members() {
            if iface_member.name() == method_name
                && crate::signature_help::callable_signature_key(
                    iface_member,
                    typed,
                    names,
                    &subst_chain,
                ) == *member_key
            {
                return Some((iface_decl.name(), iface_member));
            }
        }

        for &parent_iface in iface_nominal.interfaces() {
            queue.push((parent_iface, subst_chain.clone()));
        }
    }

    None
}
