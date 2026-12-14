//! 名义类型接收者与外层实例成员的方法/函数型字段签名收集（供 `textDocument/signatureHelp` 复用）。

use std::collections::BTreeMap;

use lang_frontend::{
    lexer::Lexeme,
    name_resolution::{CompilationUnitNames, DeclarationId, SourceUnitId, UnitSymbolId},
    parser::ParsedFile,
    source::SourceId,
    type_checking::{
        CompilationUnitTypes, UnitNominalSignature, UnitTypeId, UnitTypeKind,
        UnitTypeParameterBound,
    },
};

use super::{
    CallableSignatureKey, callable_signature_key,
    format::{
        SignatureEntry, callable_signature_entry, callable_signature_entry_with_substitutions,
        function_type_signature_entry, intrinsic_signature_entry,
    },
};
use crate::{
    ide_features::nominal_type_substitutions,
    scope_query::{
        enclosing_instance_nominal_decl, expression_type_ending_at, find_local_symbol_in_scope,
        find_receiver_expression_start, is_inside_nominal_decl,
    },
};

/// 收集外层实例名义类型中与 `callee_name` 同名的函数型字段、成员方法与继承接口方法签名（排除 `companion`）。
#[allow(clippy::too_many_arguments)]
pub(super) fn push_enclosing_instance_signatures(
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed_file: Option<&ParsedFile>,
    source_unit: SourceUnitId,
    cursor_offset: usize,
    callee_name: &str,
    entries: &mut Vec<SignatureEntry>,
) {
    let Some(parsed) = parsed_file else {
        return;
    };
    let Some(owner_decl) =
        enclosing_instance_nominal_decl(names, parsed, source_unit, cursor_offset)
    else {
        return;
    };
    let Some(nominal) = typed
        .signatures()
        .declaration(owner_decl.id())
        .and_then(|s| s.nominal())
    else {
        return;
    };
    for field in nominal.fields() {
        if field.name() == callee_name
            && let Some(entry) =
                function_type_signature_entry(field.name(), field.ty(), typed, names, &[])
        {
            entries.push(entry);
        }
    }
    let mut seen_sigs = Vec::new();
    for member in nominal.members() {
        if member.name() == callee_name {
            seen_sigs.push(callable_signature_key(member, typed, names, &[]));
            entries.push(callable_signature_entry(member, typed, names));
        }
    }
    for &iface_ty in nominal.interfaces() {
        if let Some(UnitTypeKind::Nominal {
            declaration: iface_decl_id,
            arguments: iface_args,
        }) = typed.types().get(iface_ty)
            && let Some(iface_nominal) = typed
                .signatures()
                .declaration(*iface_decl_id)
                .and_then(|s| s.nominal())
        {
            let iface_subst = [nominal_type_substitutions(iface_nominal, iface_args)];
            for member in iface_nominal.members() {
                if member.name() == callee_name
                    && crate::scope_query::member_accessible(
                        names,
                        source_unit,
                        &names.index().declarations()[iface_decl_id.index()],
                        member.visibility(),
                        false,
                    )
                {
                    let key = callable_signature_key(member, typed, names, &iface_subst);
                    if !seen_sigs.contains(&key) {
                        seen_sigs.push(key);
                        entries.push(callable_signature_entry_with_substitutions(
                            member,
                            typed,
                            names,
                            &iface_subst,
                        ));
                    }
                }
            }
        }
    }
}

pub(super) fn unwrap_to_nominal_type(
    mut ty_id: UnitTypeId,
    typed: &CompilationUnitTypes,
) -> Option<(DeclarationId, &[UnitTypeId])> {
    for _ in 0..8 {
        match typed.types().get(ty_id)? {
            UnitTypeKind::Nullable(inner)
            | UnitTypeKind::EnumCase { root: inner, .. }
            | UnitTypeKind::StaticSelf(inner) => ty_id = *inner,
            UnitTypeKind::TypeParameter(sym) => {
                let UnitTypeParameterBound::Interface(iface_ty) =
                    typed.signatures().type_parameter(*sym)?.bound()
                else {
                    return None;
                };
                ty_id = iface_ty;
            }
            UnitTypeKind::Nominal {
                declaration,
                arguments,
            } => return Some((*declaration, arguments.as_slice())),
            _ => return None,
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub(super) fn receiver_substitutions_for_owner(
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed_file: Option<&ParsedFile>,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    receiver_tokens: &[Lexeme],
    owner_decl_id: DeclarationId,
    owner_nominal: &UnitNominalSignature,
) -> Option<Vec<BTreeMap<UnitSymbolId, UnitTypeId>>> {
    let recv_tok = receiver_tokens.last()?;
    let expr_start = find_receiver_expression_start(receiver_tokens);
    let ty_id = expression_type_ending_at(
        typed,
        names,
        parsed_file,
        source_unit,
        expr_start,
        recv_tok.span().end(),
    )
    .or_else(|| {
        let recv_name = &text[recv_tok.span().start()..recv_tok.span().end()];
        let (sym_id, _) = find_local_symbol_in_scope(
            names,
            parsed_file,
            source_unit,
            source_id,
            recv_tok.span().start(),
            recv_name,
        )?;
        typed.symbol_type(UnitSymbolId::new(source_unit, sym_id))
    })?;
    let (recv_decl_id, recv_args) = unwrap_to_nominal_type(ty_id, typed)?;
    let recv_nominal = typed.signatures().declaration(recv_decl_id)?.nominal()?;
    let recv_subst = nominal_type_substitutions(recv_nominal, recv_args);
    if recv_decl_id == owner_decl_id {
        return Some(vec![recv_subst]);
    }
    for &iface_ty in recv_nominal.interfaces() {
        if let Some(UnitTypeKind::Nominal {
            declaration: iface_id,
            arguments: iface_args,
        }) = typed.types().get(iface_ty)
            && *iface_id == owner_decl_id
        {
            return Some(vec![
                nominal_type_substitutions(owner_nominal, iface_args),
                recv_subst,
            ]);
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub(super) fn push_type_method_signatures(
    ty_id: UnitTypeId,
    callee_name: &str,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed_files: &[ParsedFile],
    caller_unit: SourceUnitId,
    cursor_offset: usize,
    entries: &mut Vec<SignatureEntry>,
) {
    let Some((declaration, arguments)) = unwrap_to_nominal_type(ty_id, typed) else {
        for spec in
            crate::completion::intrinsic_members::intrinsic_members_for_type(ty_id, typed, names)
        {
            if spec.is_method && spec.name == callee_name {
                entries.push(intrinsic_signature_entry(&spec));
            }
        }
        return;
    };
    let declaration = &declaration;
    let Some(owner_decl) = names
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
    let inside_owner = is_inside_nominal_decl(parsed_files, owner_decl, caller_unit, cursor_offset);
    let owner_subst = [nominal_type_substitutions(nominal, arguments)];
    let mut seen_sigs: Vec<CallableSignatureKey> = Vec::new();
    for field in nominal.fields() {
        if field.name() == callee_name
            && crate::scope_query::member_accessible(
                names,
                caller_unit,
                owner_decl,
                field.visibility(),
                inside_owner,
            )
            && let Some(entry) =
                function_type_signature_entry(field.name(), field.ty(), typed, names, &owner_subst)
        {
            entries.push(entry);
        }
    }
    for member in nominal.members() {
        if member.name() == callee_name
            && crate::scope_query::member_accessible(
                names,
                caller_unit,
                owner_decl,
                member.visibility(),
                inside_owner,
            )
        {
            seen_sigs.push(callable_signature_key(member, typed, names, &owner_subst));
            entries.push(callable_signature_entry_with_substitutions(
                member,
                typed,
                names,
                &owner_subst,
            ));
        }
    }
    for &iface_ty in nominal.interfaces() {
        if let Some(UnitTypeKind::Nominal {
            declaration: iface_decl_id,
            arguments: iface_args,
        }) = typed.types().get(iface_ty)
            && let Some(iface_decl) = names
                .index()
                .declarations()
                .iter()
                .find(|d| d.id() == *iface_decl_id)
            && let Some(iface_nominal) = typed
                .signatures()
                .declaration(*iface_decl_id)
                .and_then(|s| s.nominal())
        {
            let iface_subst = [
                nominal_type_substitutions(iface_nominal, iface_args),
                owner_subst[0].clone(),
            ];
            let inside_iface =
                is_inside_nominal_decl(parsed_files, iface_decl, caller_unit, cursor_offset);
            for member in iface_nominal.members() {
                if member.name() == callee_name
                    && crate::scope_query::member_accessible(
                        names,
                        caller_unit,
                        iface_decl,
                        member.visibility(),
                        inside_iface,
                    )
                {
                    let key = callable_signature_key(member, typed, names, &iface_subst);
                    if !seen_sigs.contains(&key) {
                        seen_sigs.push(key);
                        entries.push(callable_signature_entry_with_substitutions(
                            member,
                            typed,
                            names,
                            &iface_subst,
                        ));
                    }
                }
            }
        }
    }
}
