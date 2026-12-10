//! `textDocument/signatureHelp` 实现：支持未闭合调用恢复、显式泛型调用、零字段构造器、可见性约束与具名实参高亮。

mod format;

use std::collections::BTreeMap;

use lang_frontend::{
    lexer::{Lexeme, LexemeKind, Symbol, TokenKind},
    name_resolution::{
        CompilationUnitNames, DeclarationId, DeclarationVisibility, Namespace, SourceUnitId,
        UnitSymbolId,
    },
    source::SourceId,
    type_checking::{
        CompilationUnitTypes, NominalKind, ParameterMode, UnitCallableSignature,
        UnitDeclarationSignature, UnitTypeId, UnitTypeKind, UnitTypeParameterBound,
    },
};
use lsp_types::SignatureHelp;

use self::format::{
    SignatureEntry, callable_signature_entry, callable_signature_entry_with_substitutions,
    collect_call_named_arguments, fields_constructor_signature_entry,
    function_type_signature_entry, select_active_signature_and_parameter,
};
use crate::{
    ide_features::{format_unit_type_for_signature_key, nominal_type_substitutions},
    scope_query::{
        collect_qualifier_segments, expression_type_ending_at, find_local_symbol_in_scope,
        find_receiver_expression_start, is_inside_nominal_decl, non_trivia_tokens_through,
        recover_unit_snapshot, replace_span_with_spaces, replace_span_with_zero,
        resolve_super_interface, skip_angle_brackets_backwards, visible_declarations,
    },
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

/// 在给定位置计算 `textDocument/signatureHelp`。
pub(crate) fn signature_help_at(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    source_id: SourceId,
    offset: usize,
) -> Option<SignatureHelp> {
    let sources = snapshot.name_snapshot().sources();
    let text = sources.source_text(source_id).ok()?;
    let clamped = offset.min(text.len());
    let tokens = non_trivia_tokens_through(sources, source_id, clamped);

    // Walk backwards to locate the innermost unclosed `(`, count top-level commas (ignoring
    // nested `(...)`, `[...]`, `{...}`, and generic `<...>`), and find where the active arg begins.
    let mut scan_state = crate::signature_help_kernel::SignatureScanState::default();
    let mut open_paren_idx = None;
    let mut last_top_comma_idx = None;
    let mut idx = tokens.len();
    while idx > 0 {
        idx -= 1;
        let kind = tokens[idx].kind();
        if matches!(kind, LexemeKind::Token(TokenKind::Symbol(Symbol::Greater)))
            && scan_state.is_top_level()
            && matches!(
                tokens.get(idx + 1).map(|t| t.kind()),
                Some(LexemeKind::Token(TokenKind::Symbol(Symbol::LeftParen)))
            )
        {
            if let Some(lt_idx) = skip_angle_brackets_backwards(&tokens, idx) {
                idx = lt_idx;
            }
            continue;
        }
        let scan_tok = crate::signature_help_kernel::classify_signature_scan_token(kind);
        match crate::signature_help_kernel::step_signature_scan(&mut scan_state, scan_tok) {
            crate::signature_help_kernel::SignatureScanOutcome::FoundOpenParen => {
                open_paren_idx = Some(idx);
                break;
            }
            crate::signature_help_kernel::SignatureScanOutcome::TopLevelComma => {
                if last_top_comma_idx.is_none() {
                    last_top_comma_idx = Some(idx);
                }
            }
            crate::signature_help_kernel::SignatureScanOutcome::Continue => {}
        }
    }
    let comma_count = scan_state.comma_count;
    let open_idx = open_paren_idx?;
    let callee_idx = find_callee_token_before_paren(&tokens, open_idx)?;
    let callee_tok = tokens[callee_idx];
    let callee_name = &text[callee_tok.span().start()..callee_tok.span().end()];

    // Check if the active argument has a named argument prefix (`name = ...`), inspecting the
    // full token stream from the argument start so both `|left = 1` and `left = |1` highlight `left`.
    let arg_start_byte =
        last_top_comma_idx.map_or(tokens[open_idx].span().end(), |i| tokens[i].span().end());
    let all_tokens = non_trivia_tokens_through(sources, source_id, text.len());
    let full_arg_start = all_tokens.partition_point(|t| t.span().start() < arg_start_byte);
    let active_named_arg = active_named_argument(&all_tokens[full_arg_start..], text);

    // P1: When typing `combine(` or `combine(1,` causes a parse error so `snapshot.typed()` is
    // `None`, recover a typed snapshot in memory so signatures remain available during live edits.
    let recovered_holder;
    let (active_snap, active_su, active_sid) = if snapshot.typed().is_some() {
        (snapshot, source_unit, source_id)
    } else {
        recovered_holder = recover_for_signature_help(
            snapshot,
            source_unit,
            source_id,
            text,
            &tokens,
            callee_idx,
            clamped,
        )?;
        (&recovered_holder.0, recovered_holder.1, recovered_holder.2)
    };

    let typed = active_snap.typed()?;
    let names = active_snap.name_snapshot().names();
    let active_sources = active_snap.name_snapshot().sources();
    let parsed_files = active_snap.name_snapshot().parsed_files();
    let parsed_file = parsed_files.iter().find(|p| p.source_id() == active_sid);

    let is_dot_call = callee_idx >= 2
        && crate::signature_help_kernel::is_dot_call_separator(tokens[callee_idx - 1].kind());

    let mut entries: Vec<SignatureEntry> = Vec::new();
    let mut seen_decl_ids = Vec::new();
    let mut seen_member_spans = Vec::new();
    // 1. Resolve via definition index at callee token (functions, overloads, methods, constructors).
    if let Some((_, targets)) = active_snap
        .definitions()
        .entry_at(active_su, callee_tok.span().start())
    {
        for target in targets {
            if let Some(decl) = names
                .index()
                .declarations()
                .iter()
                .find(|d| d.source_unit() == target.source_unit && d.name_span() == target.span)
                && let Some(sig) = typed.signatures().declaration(decl.id())
            {
                if !seen_decl_ids.contains(&decl.id()) {
                    seen_decl_ids.push(decl.id());
                    push_decl_signature(decl.name(), sig, typed, names, &mut entries);
                }
                // Include sibling overloads in the same binding (same package & name, accessible).
                if sig.callable().is_some() {
                    for sibling in names.index().declarations() {
                        if sibling.id() == decl.id()
                            || seen_decl_ids.contains(&sibling.id())
                            || sibling.package() != decl.package()
                            || sibling.name() != decl.name()
                            || sibling.namespace() != Namespace::Value
                        {
                            continue;
                        }
                        let accessible = sibling.source_unit() == active_su
                            || matches!(
                                sibling.visibility(),
                                DeclarationVisibility::Public | DeclarationVisibility::Internal
                            );
                        if accessible
                            && let Some(sib_sig) = typed.signatures().declaration(sibling.id())
                            && sib_sig.callable().is_some()
                        {
                            seen_decl_ids.push(sibling.id());
                            push_decl_signature(
                                sibling.name(),
                                sib_sig,
                                typed,
                                names,
                                &mut entries,
                            );
                        }
                    }
                }
            } else {
                for decl in names.index().declarations() {
                    if let Some(nominal) = typed
                        .signatures()
                        .declaration(decl.id())
                        .and_then(|s| s.nominal())
                    {
                        let inside_decl =
                            is_inside_nominal_decl(parsed_files, decl, active_su, clamped);
                        let matched_instance = nominal
                            .members()
                            .iter()
                            .find(|m| m.name_span() == target.span);
                        let matched_companion = nominal
                            .companion_members()
                            .iter()
                            .find(|m| m.name_span() == target.span);
                        if let Some(member) = matched_instance {
                            let subst = is_dot_call
                                .then(|| {
                                    receiver_substitutions_for_owner(
                                        typed,
                                        names,
                                        parsed_file,
                                        active_su,
                                        active_sid,
                                        text,
                                        &tokens[..callee_idx - 1],
                                        decl.id(),
                                        nominal,
                                    )
                                })
                                .flatten()
                                .unwrap_or_default();
                            let mut seen_sigs = Vec::new();
                            if !seen_member_spans.contains(&member.name_span()) {
                                seen_member_spans.push(member.name_span());
                                seen_sigs
                                    .push(callable_signature_key(member, typed, names, &subst));
                                entries.push(callable_signature_entry_with_substitutions(
                                    member, typed, names, &subst,
                                ));
                            }
                            for sibling in nominal.members() {
                                if sibling.name() == member.name()
                                    && !seen_member_spans.contains(&sibling.name_span())
                                    && (inside_decl
                                        || sibling.visibility() != DeclarationVisibility::Private)
                                {
                                    seen_member_spans.push(sibling.name_span());
                                    seen_sigs.push(callable_signature_key(
                                        sibling, typed, names, &subst,
                                    ));
                                    entries.push(callable_signature_entry_with_substitutions(
                                        sibling, typed, names, &subst,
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
                                    let mut iface_subst =
                                        vec![nominal_type_substitutions(iface_nominal, iface_args)];
                                    iface_subst.extend(subst.iter().cloned());
                                    let inside_iface = is_inside_nominal_decl(
                                        parsed_files,
                                        iface_decl,
                                        active_su,
                                        clamped,
                                    );
                                    for iface_member in iface_nominal.members() {
                                        if iface_member.name() == member.name()
                                            && !seen_member_spans
                                                .contains(&iface_member.name_span())
                                            && (inside_iface
                                                || iface_member.visibility()
                                                    != DeclarationVisibility::Private)
                                        {
                                            let key = callable_signature_key(
                                                iface_member,
                                                typed,
                                                names,
                                                &iface_subst,
                                            );
                                            if !seen_sigs.contains(&key) {
                                                seen_member_spans.push(iface_member.name_span());
                                                seen_sigs.push(key);
                                                entries.push(
                                                    callable_signature_entry_with_substitutions(
                                                        iface_member,
                                                        typed,
                                                        names,
                                                        &iface_subst,
                                                    ),
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                        } else if let Some(member) = matched_companion {
                            if !seen_member_spans.contains(&member.name_span()) {
                                seen_member_spans.push(member.name_span());
                                entries.push(callable_signature_entry(member, typed, names));
                            }
                            for sibling in nominal.companion_members() {
                                if sibling.name() == member.name()
                                    && !seen_member_spans.contains(&sibling.name_span())
                                    && (inside_decl
                                        || sibling.visibility() != DeclarationVisibility::Private)
                                {
                                    seen_member_spans.push(sibling.name_span());
                                    entries.push(callable_signature_entry(sibling, typed, names));
                                }
                            }
                        } else if let Some(field) =
                            nominal.fields().iter().find(|f| f.span() == target.span)
                            && !seen_member_spans.contains(&field.span())
                        {
                            let subst = is_dot_call
                                .then(|| {
                                    receiver_substitutions_for_owner(
                                        typed,
                                        names,
                                        parsed_file,
                                        active_su,
                                        active_sid,
                                        text,
                                        &tokens[..callee_idx - 1],
                                        decl.id(),
                                        nominal,
                                    )
                                })
                                .flatten()
                                .unwrap_or_default();
                            if let Some(entry) = function_type_signature_entry(
                                field.name(),
                                field.ty(),
                                typed,
                                names,
                                &subst,
                            ) {
                                seen_member_spans.push(field.span());
                                entries.push(entry);
                            }
                        } else if let Some(case) = nominal
                            .enum_cases()
                            .iter()
                            .find(|c| c.name_span() == target.span && !c.payloads().is_empty())
                            && !seen_member_spans.contains(&case.name_span())
                        {
                            seen_member_spans.push(case.name_span());
                            entries.push(fields_constructor_signature_entry(
                                case.name(),
                                case.payloads(),
                                typed,
                                names,
                            ));
                        }
                    }
                }
                if entries.is_empty()
                    && let Some(unit_names) = names
                        .source_units()
                        .iter()
                        .find(|u| u.source_unit() == target.source_unit)
                    && let Some(sym) = unit_names
                        .resolution()
                        .symbols()
                        .iter()
                        .find(|s| s.span() == target.span)
                    && let Some(ty_id) =
                        typed.symbol_type(UnitSymbolId::new(target.source_unit, sym.id()))
                    && let Some(entry) =
                        function_type_signature_entry(sym.name(), ty_id, typed, names, &[])
                {
                    entries.push(entry);
                }
            }
        }
    }

    // 2. Receiver-aware fallback when call was recovered in memory (e.g. `obj.method(`, `lib.combine(`, `MyGreeter.create(`).
    if entries.is_empty() && is_dot_call {
        let receiver_tokens = &tokens[..callee_idx - 1];
        resolve_dot_callee_signatures(
            typed,
            names,
            parsed_files,
            parsed_file,
            active_sources,
            active_su,
            active_sid,
            clamped,
            text,
            receiver_tokens,
            callee_name,
            &mut entries,
        );
    }

    // 3. Bare-call fallback: local function-typed symbols first, then visible top-level declarations.
    if entries.is_empty()
        && !is_dot_call
        && let Some((sym_id, sym)) = find_local_symbol_in_scope(
            names,
            parsed_file,
            active_su,
            active_sid,
            callee_tok.span().start(),
            callee_name,
        )
        && let Some(ty_id) = typed.symbol_type(UnitSymbolId::new(active_su, sym_id))
        && let Some(entry) = function_type_signature_entry(sym.name(), ty_id, typed, names, &[])
    {
        entries.push(entry);
    }
    if entries.is_empty() && !is_dot_call {
        for (visible_name, decl) in
            visible_declarations(names, parsed_file, active_sources, active_su)
        {
            if visible_name == callee_name
                && !seen_decl_ids.contains(&decl.id())
                && let Some(sig) = typed.signatures().declaration(decl.id())
            {
                seen_decl_ids.push(decl.id());
                push_decl_signature(&visible_name, sig, typed, names, &mut entries);
            }
        }
    }

    if entries.is_empty() {
        return None;
    }

    let has_arg_tokens = open_idx + 1 < tokens.len();
    let call_named_args = collect_call_named_arguments(&tokens[open_idx + 1..], text);
    let (active_signature, active_parameter) = select_active_signature_and_parameter(
        &entries,
        comma_count,
        has_arg_tokens,
        active_named_arg,
        &call_named_args,
    );

    Some(SignatureHelp {
        signatures: entries.into_iter().map(|e| e.info).collect(),
        active_signature: Some(active_signature),
        active_parameter: Some(active_parameter),
    })
}

fn recover_for_signature_help(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    tokens: &[Lexeme],
    callee_idx: usize,
    clamped: usize,
) -> Option<(UnitAnalysisSnapshot, SourceUnitId, SourceId)> {
    // Pass 1: for method calls (`obj.method(`, `factory().method(`), erase `.method(...` with
    // spaces so the receiver expression keeps its exact inferred type.
    if callee_idx >= 2
        && crate::signature_help_kernel::is_dot_call_separator(tokens[callee_idx - 1].kind())
        && let Some(repaired_text) =
            replace_span_with_spaces(text, tokens[callee_idx - 1].span().start(), clamped)
        && let Some(recovered) =
            recover_unit_snapshot(snapshot, source_unit, source_id, repaired_text)
    {
        return Some(recovered);
    }

    // Pass 2: replace the incomplete call expression `[call_start..clamped]` with `0   `.
    let call_start = find_receiver_expression_start(&tokens[..=callee_idx])
        .unwrap_or_else(|| tokens[callee_idx].span().start());
    if let Some(repaired_text) = replace_span_with_zero(text, call_start, clamped)
        && let Some(recovered) =
            recover_unit_snapshot(snapshot, source_unit, source_id, repaired_text)
    {
        return Some(recovered);
    }

    // Pass 3: if nested inside another unclosed `(`, close all remaining unclosed parens at `clamped`.
    let mut unclosed = 0usize;
    for tok in tokens {
        let step = crate::signature_help_kernel::classify_paren_step(tok.kind());
        unclosed = crate::signature_help_kernel::unclosed_paren_step(unclosed, step);
    }
    if unclosed > 0 {
        let mut repaired = String::with_capacity(text.len() + unclosed + 2);
        let trim_end = tokens
            .last()
            .filter(|t| {
                matches!(
                    t.kind(),
                    LexemeKind::Token(TokenKind::Symbol(Symbol::Comma))
                )
            })
            .map_or(clamped, |t| t.span().start());
        repaired.push_str(&text[..trim_end]);
        for _ in 0..unclosed {
            repaired.push(')');
        }
        repaired.push_str(&text[clamped..]);
        if let Some(recovered) = recover_unit_snapshot(snapshot, source_unit, source_id, repaired) {
            return Some(recovered);
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn resolve_dot_callee_signatures(
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed_files: &[lang_frontend::parser::ParsedFile],
    parsed_file: Option<&lang_frontend::parser::ParsedFile>,
    sources: &lang_frontend::source::SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    cursor_offset: usize,
    text: &str,
    receiver_tokens: &[Lexeme],
    callee_name: &str,
    entries: &mut Vec<SignatureEntry>,
) {
    let Some(recv_tok) = receiver_tokens.last() else {
        return;
    };
    if let Some((iface_decl, iface_nominal, iface_args)) = resolve_super_interface(
        names,
        typed,
        parsed_files,
        parsed_file,
        sources,
        source_unit,
        cursor_offset,
        text,
        receiver_tokens,
    ) {
        let subst = [nominal_type_substitutions(iface_nominal, &iface_args)];
        let inside = is_inside_nominal_decl(parsed_files, iface_decl, source_unit, cursor_offset);
        for m in iface_nominal.members() {
            if m.name() == callee_name
                && (inside || m.visibility() != DeclarationVisibility::Private)
                && !crate::scope_query::is_abstract_interface_method(parsed_files, m.name_span())
            {
                entries.push(callable_signature_entry_with_substitutions(
                    m, typed, names, &subst,
                ));
            }
        }
        return;
    }
    let qualifier = collect_qualifier_segments(text, receiver_tokens);
    // A. Package-qualified call (`lib.combine(`).
    if !qualifier.is_empty() {
        for decl in names.index().declarations() {
            if decl.name() != callee_name {
                continue;
            }
            let pkg_matches = names
                .index()
                .packages()
                .get(decl.package().index())
                .and_then(|p| p.name())
                .is_some_and(|p| {
                    p.segments().len() == qualifier.len()
                        && p.segments()
                            .iter()
                            .zip(qualifier.iter())
                            .all(|(a, b)| a.as_str() == *b)
                });
            let accessible = decl.source_unit() == source_unit
                || matches!(
                    decl.visibility(),
                    DeclarationVisibility::Public | DeclarationVisibility::Internal
                );
            if pkg_matches
                && accessible
                && let Some(sig) = typed.signatures().declaration(decl.id())
            {
                push_decl_signature(decl.name(), sig, typed, names, entries);
            }
        }
        if !entries.is_empty() {
            return;
        }
    }

    // B. Receiver expression type (from Pass 1) or local symbol type -> accessible instance methods.
    let expr_start = find_receiver_expression_start(receiver_tokens);
    if let Some(ty_id) = expression_type_ending_at(
        typed,
        names,
        parsed_file,
        source_unit,
        expr_start,
        recv_tok.span().end(),
    ) {
        push_type_method_signatures(
            ty_id,
            callee_name,
            typed,
            names,
            parsed_files,
            source_unit,
            cursor_offset,
            entries,
        );
        if !entries.is_empty() {
            return;
        }
    }
    let recv_name = &text[recv_tok.span().start()..recv_tok.span().end()];
    if let Some((sym_id, _)) = find_local_symbol_in_scope(
        names,
        parsed_file,
        source_unit,
        source_id,
        recv_tok.span().start(),
        recv_name,
    ) && let Some(ty_id) = typed.symbol_type(UnitSymbolId::new(source_unit, sym_id))
    {
        push_type_method_signatures(
            ty_id,
            callee_name,
            typed,
            names,
            parsed_files,
            source_unit,
            cursor_offset,
            entries,
        );
        if !entries.is_empty() {
            return;
        }
    }

    // C0. Package-qualified nominal type receiver (`lib.Greeter.create(`, `lib.Palette.Pair(`).
    if qualifier.len() >= 2 {
        let (pkg_segs, type_name) = (
            &qualifier[..qualifier.len() - 1],
            qualifier[qualifier.len() - 1],
        );
        for decl in names.index().declarations() {
            if decl.namespace() != Namespace::Type || decl.name() != type_name {
                continue;
            }
            let pkg_matches = names
                .index()
                .packages()
                .get(decl.package().index())
                .and_then(|p| p.name())
                .is_some_and(|p| {
                    p.segments().len() == pkg_segs.len()
                        && p.segments()
                            .iter()
                            .zip(pkg_segs.iter())
                            .all(|(a, b)| a.as_str() == *b)
                });
            let accessible = decl.source_unit() == source_unit
                || matches!(
                    decl.visibility(),
                    DeclarationVisibility::Public | DeclarationVisibility::Internal
                );
            if pkg_matches
                && accessible
                && let Some(nominal) = typed
                    .signatures()
                    .declaration(decl.id())
                    .and_then(|s| s.nominal())
            {
                push_nominal_static_signatures(
                    decl,
                    nominal,
                    callee_name,
                    typed,
                    names,
                    parsed_files,
                    source_unit,
                    cursor_offset,
                    entries,
                );
            }
        }
        if !entries.is_empty() {
            return;
        }
    }

    // C. Companion methods on a visible nominal type (`MyGreeter.create(`); instance methods ONLY for `object`.
    for (visible_name, decl) in visible_declarations(names, parsed_file, sources, source_unit) {
        if visible_name == recv_name
            && decl.namespace() == Namespace::Type
            && let Some(nominal) = typed
                .signatures()
                .declaration(decl.id())
                .and_then(|s| s.nominal())
        {
            push_nominal_static_signatures(
                decl,
                nominal,
                callee_name,
                typed,
                names,
                parsed_files,
                source_unit,
                cursor_offset,
                entries,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn push_nominal_static_signatures(
    decl: &lang_frontend::name_resolution::UnitDeclaration,
    nominal: &lang_frontend::type_checking::UnitNominalSignature,
    callee_name: &str,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed_files: &[lang_frontend::parser::ParsedFile],
    source_unit: SourceUnitId,
    cursor_offset: usize,
    entries: &mut Vec<SignatureEntry>,
) {
    let inside_decl = is_inside_nominal_decl(parsed_files, decl, source_unit, cursor_offset);
    for member in nominal.companion_members() {
        if member.name() == callee_name
            && (inside_decl || member.visibility() != DeclarationVisibility::Private)
        {
            entries.push(callable_signature_entry(member, typed, names));
        }
    }
    if nominal.kind() == NominalKind::Object {
        for member in nominal.members() {
            if member.name() == callee_name
                && (inside_decl || member.visibility() != DeclarationVisibility::Private)
            {
                entries.push(callable_signature_entry(member, typed, names));
            }
        }
    }
    for case in nominal.enum_cases() {
        if case.name() == callee_name && !case.payloads().is_empty() {
            entries.push(fields_constructor_signature_entry(
                case.name(),
                case.payloads(),
                typed,
                names,
            ));
        }
    }
}

fn unwrap_to_nominal_type(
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
fn receiver_substitutions_for_owner(
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed_file: Option<&lang_frontend::parser::ParsedFile>,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    receiver_tokens: &[Lexeme],
    owner_decl_id: DeclarationId,
    owner_nominal: &lang_frontend::type_checking::UnitNominalSignature,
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

pub(crate) type CallableSignatureKey = (
    Option<ParameterMode>,
    usize,
    Vec<(ParameterMode, Option<String>)>,
);

pub(crate) fn callable_signature_key(
    callable: &UnitCallableSignature,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    substitutions: &[BTreeMap<UnitSymbolId, UnitTypeId>],
) -> CallableSignatureKey {
    let recv = callable.receiver().map(|r| r.mode());
    let method_tps = callable.type_parameters();
    let params = callable
        .parameters()
        .iter()
        .map(|p| {
            (
                p.mode(),
                format_unit_type_for_signature_key(p.ty(), typed, names, substitutions, method_tps),
            )
        })
        .collect();
    (recv, method_tps.len(), params)
}

#[allow(clippy::too_many_arguments)]
fn push_type_method_signatures(
    ty_id: UnitTypeId,
    callee_name: &str,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed_files: &[lang_frontend::parser::ParsedFile],
    caller_unit: SourceUnitId,
    cursor_offset: usize,
    entries: &mut Vec<SignatureEntry>,
) {
    let Some((declaration, arguments)) = unwrap_to_nominal_type(ty_id, typed) else {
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
            && (inside_owner || field.visibility() != DeclarationVisibility::Private)
            && let Some(entry) =
                function_type_signature_entry(field.name(), field.ty(), typed, names, &owner_subst)
        {
            entries.push(entry);
        }
    }
    for member in nominal.members() {
        if member.name() == callee_name
            && (inside_owner || member.visibility() != DeclarationVisibility::Private)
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
                    && (inside_iface || member.visibility() != DeclarationVisibility::Private)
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

/// 跳过显式泛型实参 `<...>` 找到真正的被调用者 token（如 `identity<Int>(` -> `identity`）。
fn find_callee_token_before_paren(tokens: &[Lexeme], open_paren_idx: usize) -> Option<usize> {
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

fn active_named_argument<'a>(arg_tokens: &[Lexeme], text: &'a str) -> Option<&'a str> {
    let [first, second, ..] = arg_tokens else {
        return None;
    };
    if crate::signature_help_kernel::is_named_argument_prefix(first.kind(), second.kind()) {
        Some(&text[first.span().start()..first.span().end()])
    } else {
        None
    }
}

fn push_decl_signature(
    name: &str,
    sig: &UnitDeclarationSignature,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    out: &mut Vec<SignatureEntry>,
) {
    if let Some(callable) = sig.callable() {
        out.push(callable_signature_entry(callable, typed, names));
    } else if let Some(nominal) = sig.nominal()
        && matches!(nominal.kind(), NominalKind::Class | NominalKind::ValueClass)
    {
        out.push(fields_constructor_signature_entry(
            name,
            nominal.fields(),
            typed,
            names,
        ));
    } else if let Some(ty_id) = typed.symbol_type(sig.symbol()).or(Some(sig.ty()))
        && let Some(entry) = function_type_signature_entry(name, ty_id, typed, names, &[])
    {
        out.push(entry);
    }
}
