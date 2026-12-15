//! 类/接口/对象内部的隐式无限定成员与伴生调用签名解析辅助（SPEC-0392 §847）。

use lang_frontend::{
    lexer::{Lexeme, LexemeKind, Symbol, TokenKind},
    name_resolution::{CompilationUnitNames, Namespace, SourceUnitId},
    parser::{Item, ParsedFile},
    type_checking::{CompilationUnitTypes, UnitTypeKind},
};

use super::{
    CallableSignatureKey, callable_signature_key,
    format::{
        SignatureEntry, callable_signature_entry, callable_signature_entry_with_substitutions,
        function_type_signature_entry,
    },
};
use crate::{
    ide_features::nominal_type_substitutions,
    scope_query::{is_inside_nominal_decl, skip_angle_brackets_backwards},
};

#[allow(clippy::too_many_arguments)]
pub(super) fn push_enclosing_nominal_bare_signatures(
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed_files: &[ParsedFile],
    parsed_file: Option<&ParsedFile>,
    source_unit: SourceUnitId,
    cursor_offset: usize,
    callee_name: &str,
    entries: &mut Vec<SignatureEntry>,
) {
    let in_companion = parsed_file.is_some_and(|parsed| {
        parsed.ast().items().iter().any(|(_, node)| {
            matches!(node.payload(), Item::Companion(_))
                && node.span().start() <= cursor_offset
                && cursor_offset <= node.span().end()
        })
    });
    for decl in names.index().declarations() {
        if decl.namespace() != Namespace::Type
            || !is_inside_nominal_decl(parsed_files, decl, source_unit, cursor_offset)
        {
            continue;
        }
        let Some(nominal) = typed
            .signatures()
            .declaration(decl.id())
            .and_then(|s| s.nominal())
        else {
            continue;
        };
        let mut seen_sigs: Vec<CallableSignatureKey> = Vec::new();
        if !in_companion {
            for field in nominal.fields() {
                if field.name() == callee_name
                    && let Some(entry) =
                        function_type_signature_entry(field.name(), field.ty(), typed, names, &[])
                {
                    entries.push(entry);
                }
            }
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
                            && names
                                .index()
                                .declarations()
                                .get(iface_decl_id.index())
                                .is_some_and(|iface_decl| {
                                    crate::scope_query::member_accessible(
                                        names,
                                        source_unit,
                                        iface_decl,
                                        member.visibility(),
                                        false,
                                    )
                                })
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
        for member in nominal.companion_members() {
            if member.name() == callee_name {
                let key = callable_signature_key(member, typed, names, &[]);
                if !seen_sigs.contains(&key) {
                    seen_sigs.push(key);
                    entries.push(callable_signature_entry(member, typed, names));
                }
            }
        }
        break;
    }
}

/// 跳过显式泛型实参 `<...>` 找到真正的被调用者 token（如 `identity<Int>(` -> `identity`）。
pub(super) fn find_callee_token_before_paren(
    tokens: &[Lexeme],
    open_paren_idx: usize,
) -> Option<usize> {
    let mut idx = open_paren_idx.checked_sub(1)?;
    if matches!(
        tokens[idx].kind(),
        LexemeKind::Token(TokenKind::Symbol(Symbol::Greater))
    ) {
        let lt_idx = skip_angle_brackets_backwards(tokens, idx)?;
        idx = lt_idx.checked_sub(1)?;
    }
    matches!(tokens[idx].kind(), LexemeKind::Token(TokenKind::Identifier)).then_some(idx)
}
