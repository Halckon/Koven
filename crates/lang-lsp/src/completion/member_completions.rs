//! 名义类型与内建/内置类型的实例成员与继承接口成员点补全。

use std::collections::BTreeMap;

use lang_frontend::{
    name_resolution::{
        CompilationUnitNames, Namespace, SourceUnitId, UnitDeclaration, UnitSymbolId,
    },
    parser::ParsedFile,
    source::SourceMap,
    type_checking::{
        BuiltinType, CompilationUnitTypes, UnitTypeId, UnitTypeKind, UnitTypeParameterBound,
    },
};
use lsp_types::{CompletionItem, CompletionItemKind};

use super::{
    companion_constants, insert_item, insert_item_with_doc, intrinsic_members, matches_prefix,
};
use crate::{
    ide_features::{
        doc_comments::{doc_for_name_span, markdown_documentation},
        format_unit_type_with_substitutions as format_subst_type, nominal_type_substitutions,
    },
    scope_query::{is_inside_nominal_decl, member_accessible},
    symbols::{
        format_callable_detail, format_callable_detail_with_substitutions as format_subst_callable,
    },
};

#[allow(clippy::too_many_arguments)]
pub(super) fn add_target_dot_completions(
    names: &CompilationUnitNames,
    typed: &CompilationUnitTypes,
    sources: &SourceMap,
    parsed_files: &[ParsedFile],
    caller_unit: SourceUnitId,
    cursor_offset: usize,
    target_unit: SourceUnitId,
    target_span: lang_frontend::source::Span,
    prefix_lower: &str,
    is_safe_call: bool,
    items: &mut BTreeMap<String, CompletionItem>,
) {
    // Case A: target is a nominal type declaration (static companion / constants / enum cases).
    if !is_safe_call
        && let Some(decl) = names.index().declarations().iter().find(|d| {
            d.source_unit() == target_unit
                && d.name_span() == target_span
                && d.namespace() == Namespace::Type
        })
        && let Some(sig) = typed.signatures().declaration(decl.id())
        && let Some(nominal) = sig.nominal()
    {
        let inside_decl = is_inside_nominal_decl(parsed_files, decl, caller_unit, cursor_offset);
        for member in nominal.companion_members() {
            if member_accessible(names, caller_unit, decl, member.visibility(), inside_decl)
                && matches_prefix(member.name(), prefix_lower)
            {
                let doc = doc_for_name_span(sources, parsed_files, member.name_span())
                    .map(markdown_documentation);
                insert_item_with_doc(
                    items,
                    member.name(),
                    CompletionItemKind::METHOD,
                    Some(format_callable_detail(member, typed, names)),
                    doc,
                    "0",
                );
            }
        }
        // Companion constants with AST visibility check.
        companion_constants::add_companion_constant_completions(
            decl,
            parsed_files,
            names,
            typed,
            caller_unit,
            inside_decl,
            prefix_lower,
            items,
        );
        for case in nominal.enum_cases() {
            if matches_prefix(case.name(), prefix_lower) {
                let detail = crate::symbols::format_enum_case_detail(
                    case,
                    sig.ty(),
                    decl.name(),
                    typed,
                    names,
                );
                let doc = doc_for_name_span(sources, parsed_files, case.name_span())
                    .map(markdown_documentation);
                insert_item_with_doc(
                    items,
                    case.name(),
                    CompletionItemKind::ENUM_MEMBER,
                    Some(detail),
                    doc,
                    "0",
                );
            }
        }
        // If this is a singleton `object`, also expose its instance members directly.
        if nominal.kind() == lang_frontend::type_checking::NominalKind::Object {
            add_nominal_instance_members(
                decl,
                nominal,
                &[],
                typed,
                names,
                sources,
                parsed_files,
                caller_unit,
                cursor_offset,
                prefix_lower,
                false,
                items,
            );
        }
    }

    // Case B: target is a value symbol (local/param/const/field) whose type is a Nominal type.
    if let Some(unit_names) = names
        .source_units()
        .iter()
        .find(|u| u.source_unit() == target_unit)
        && let Some(sym) = unit_names
            .resolution()
            .symbols()
            .iter()
            .find(|s| s.span() == target_span)
        && let Some(ty_id) = typed.symbol_type(UnitSymbolId::new(target_unit, sym.id()))
    {
        add_type_member_completions(
            ty_id,
            typed,
            names,
            sources,
            parsed_files,
            caller_unit,
            cursor_offset,
            prefix_lower,
            is_safe_call,
            items,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn add_type_member_completions(
    mut ty_id: UnitTypeId,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    sources: &SourceMap,
    parsed_files: &[ParsedFile],
    caller_unit: SourceUnitId,
    cursor_offset: usize,
    prefix_lower: &str,
    is_safe_call: bool,
    items: &mut BTreeMap<String, CompletionItem>,
) {
    let mut resolved = None;
    for _ in 0..8 {
        match typed.types().get(ty_id) {
            Some(
                UnitTypeKind::Nullable(inner)
                | UnitTypeKind::EnumCase { root: inner, .. }
                | UnitTypeKind::StaticSelf(inner),
            ) => ty_id = *inner,
            Some(UnitTypeKind::TypeParameter(sym)) => {
                if let Some(desc) = typed.signatures().type_parameter(*sym)
                    && let UnitTypeParameterBound::Interface(iface_ty) = desc.bound()
                {
                    ty_id = iface_ty;
                } else {
                    return;
                }
            }
            Some(UnitTypeKind::Nominal {
                declaration,
                arguments,
            }) => {
                resolved = Some((*declaration, arguments.as_slice()));
                break;
            }
            Some(UnitTypeKind::Builtin(BuiltinType::String) | UnitTypeKind::Intrinsic { .. }) => {
                if !is_safe_call {
                    intrinsic_members::add_intrinsic_member_completions(
                        ty_id,
                        typed,
                        names,
                        prefix_lower,
                        items,
                    );
                }
                return;
            }
            _ => return,
        }
    }
    let Some((declaration, arguments)) = resolved else {
        return;
    };
    let declaration = &declaration;
    let Some(decl) = names
        .index()
        .declarations()
        .iter()
        .find(|d| d.id() == *declaration)
    else {
        return;
    };
    let Some(nominal) = typed
        .signatures()
        .declaration(*declaration)
        .and_then(|s| s.nominal())
    else {
        return;
    };
    add_nominal_instance_members(
        decl,
        nominal,
        arguments,
        typed,
        names,
        sources,
        parsed_files,
        caller_unit,
        cursor_offset,
        prefix_lower,
        is_safe_call,
        items,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn add_nominal_instance_members(
    owner_decl: &UnitDeclaration,
    nominal: &lang_frontend::type_checking::UnitNominalSignature,
    type_args: &[UnitTypeId],
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    sources: &SourceMap,
    parsed_files: &[ParsedFile],
    caller_unit: SourceUnitId,
    cursor_offset: usize,
    prefix_lower: &str,
    is_safe_call: bool,
    items: &mut BTreeMap<String, CompletionItem>,
) {
    let inside_owner = is_inside_nominal_decl(parsed_files, owner_decl, caller_unit, cursor_offset);
    let owner_subst = [nominal_type_substitutions(nominal, type_args)];
    for field in nominal.fields() {
        if crate::scope_query::member_accessible(
            names,
            caller_unit,
            owner_decl,
            field.visibility(),
            inside_owner,
        ) && matches_prefix(field.name(), prefix_lower)
            && (!is_safe_call
                || intrinsic_members::is_copyable_type_with_subst(
                    field.ty(),
                    typed,
                    &owner_subst[0],
                ))
        {
            let detail = format_subst_type(field.ty(), typed, names, &owner_subst).map(|ty| {
                if is_safe_call && !ty.ends_with('?') {
                    format!("{ty}?")
                } else {
                    ty
                }
            });
            insert_item(items, field.name(), CompletionItemKind::FIELD, detail, "0");
        }
    }
    if is_safe_call {
        return;
    }
    for member in nominal.members() {
        if crate::scope_query::member_accessible(
            names,
            caller_unit,
            owner_decl,
            member.visibility(),
            inside_owner,
        ) && matches_prefix(member.name(), prefix_lower)
        {
            let doc = doc_for_name_span(sources, parsed_files, member.name_span())
                .map(markdown_documentation);
            insert_item_with_doc(
                items,
                member.name(),
                CompletionItemKind::METHOD,
                Some(format_subst_callable(member, typed, names, &owner_subst)),
                doc,
                "1",
            );
        }
    }
    // Inherited interface methods.
    for &iface_ty in nominal.interfaces() {
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments: iface_args,
        }) = typed.types().get(iface_ty)
        else {
            continue;
        };
        let Some(iface_decl) = names
            .index()
            .declarations()
            .iter()
            .find(|d| d.id() == *declaration)
        else {
            continue;
        };
        let Some(iface_nominal) = typed
            .signatures()
            .declaration(*declaration)
            .and_then(|s| s.nominal())
        else {
            continue;
        };
        let iface_subst = [
            nominal_type_substitutions(iface_nominal, iface_args),
            owner_subst[0].clone(),
        ];
        let inside_iface =
            is_inside_nominal_decl(parsed_files, iface_decl, caller_unit, cursor_offset);
        for member in iface_nominal.members() {
            if crate::scope_query::member_accessible(
                names,
                caller_unit,
                iface_decl,
                member.visibility(),
                inside_iface,
            ) && matches_prefix(member.name(), prefix_lower)
            {
                let doc = doc_for_name_span(sources, parsed_files, member.name_span())
                    .map(markdown_documentation);
                insert_item_with_doc(
                    items,
                    member.name(),
                    CompletionItemKind::METHOD,
                    Some(format_subst_callable(member, typed, names, &iface_subst)),
                    doc,
                    "2",
                );
            }
        }
    }
}
