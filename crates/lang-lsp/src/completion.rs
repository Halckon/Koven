//! `textDocument/completion` 实现：支持真实输入 `.` 错误恢复、词法作用域与导入可见性。

mod companion_constants;
mod snippet_context;

use std::collections::BTreeMap;

use lang_frontend::{
    lexer::{Lexeme, LexemeKind, Symbol, TokenKind},
    name_resolution::{
        CompilationUnitNames, DeclarationVisibility, Namespace, SourceUnitId,
        SymbolKind as FrontSymbolKind, UnitDeclaration, UnitSymbolId,
    },
    parser::ParsedFile,
    source::SourceId,
    type_checking::{
        BuiltinType, CompilationUnitTypes, NominalKind, UnitTypeId, UnitTypeKind,
        UnitTypeParameterBound,
    },
};
use lsp_types::{CompletionItem, CompletionItemKind, InsertTextFormat, Range, TextEdit};

use crate::{
    code_actions::import_insertion_point,
    ide_features::{
        format_unit_type, format_unit_type_with_substitutions as format_subst_type,
        nominal_type_substitutions,
    },
    scope_query::{
        collect_qualifier_segments, enclosing_instance_nominal_decl, expression_type_ending_at,
        find_local_symbol_in_scope, find_receiver_expression_start, is_inside_nominal_decl,
        local_symbols_in_scope, non_trivia_tokens_through, recover_unit_snapshot,
        replace_span_with_spaces, replace_span_with_zero, resolve_super_interface,
        visible_declarations,
    },
    symbols::{
        format_callable_detail, format_callable_detail_with_substitutions as format_subst_callable,
    },
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

/// 计算给定位置的补全候选（支持 `.` / `?.` 成员与多段包补全、作用域/导入感知标识符补全与可选 Snippet）。
#[allow(dead_code)]
pub(crate) fn completions_at(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    source_id: SourceId,
    offset: usize,
) -> Vec<CompletionItem> {
    completions_at_with_options(snapshot, source_unit, source_id, offset, false)
}

/// 带客户端 `snippet_support` 选项计算补全候选。
pub(crate) fn completions_at_with_options(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    source_id: SourceId,
    offset: usize,
    snippet_support: bool,
) -> Vec<CompletionItem> {
    let mut items = compute_completions(snapshot, source_unit, source_id, offset);
    if snippet_support
        && !snippet_context::should_suppress_call_snippet(snapshot, source_id, offset)
    {
        for item in &mut items {
            let is_payload_enum_ctor = item.kind == Some(CompletionItemKind::ENUM_MEMBER)
                && item.detail.as_deref().is_some_and(|d| d.starts_with('('));
            let snippet_kind = if is_payload_enum_ctor {
                Some(CompletionItemKind::FUNCTION)
            } else {
                item.kind
            };
            let empty_params = item.detail.as_deref().is_some_and(|d| d.starts_with("()"));
            match crate::completion_kernel::classify_completion_snippet(
                snippet_kind,
                item.insert_text.is_some(),
                empty_params,
            ) {
                crate::completion_kernel::CompletionSnippetAction::EmptyParens => {
                    item.insert_text = Some(format!("{}()", item.label));
                    item.insert_text_format = Some(InsertTextFormat::SNIPPET);
                }
                crate::completion_kernel::CompletionSnippetAction::PlaceholderArg => {
                    item.insert_text = Some(format!("{}($1)", item.label));
                    item.insert_text_format = Some(InsertTextFormat::SNIPPET);
                }
                crate::completion_kernel::CompletionSnippetAction::KeepPlain => {}
            }
        }
    }
    items
}

fn compute_completions(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    source_id: SourceId,
    offset: usize,
) -> Vec<CompletionItem> {
    let sources = snapshot.name_snapshot().sources();
    let Ok(text) = sources.source_text(source_id) else {
        return Vec::new();
    };
    let clamped = offset.min(text.len());
    let tokens = non_trivia_tokens_through(sources, source_id, clamped);

    // Detect `prefix` even when cursor sits inside an existing identifier (e.g. `origin.no|rm()`).
    let (prefix, before_prefix, erase_end) = match tokens.last() {
        Some(last)
            if last.span().start() <= clamped
                && clamped <= last.span().end()
                && matches!(
                    last.kind(),
                    LexemeKind::Token(TokenKind::Identifier | TokenKind::Keyword(_))
                ) =>
        {
            (
                &text[last.span().start()..clamped],
                &tokens[..tokens.len() - 1],
                last.span().end(),
            )
        }
        _ => ("", tokens.as_slice(), clamped),
    };

    // Check if preceded by `.` or `?.` -> member / companion / enum / package completion.
    if let Some(dot) = before_prefix.last()
        && matches!(
            dot.kind(),
            LexemeKind::Token(TokenKind::Symbol(Symbol::Dot | Symbol::QuestionDot))
        )
    {
        let receiver_tokens = &before_prefix[..before_prefix.len() - 1];
        if snapshot.typed().is_some() {
            return dot_completions(
                snapshot,
                source_unit,
                source_id,
                text,
                receiver_tokens,
                clamped,
                prefix,
            );
        }
        // Pass 1: erase only `.<prefix>` so value receivers (`origin`, `obj.field`, `factory()`)
        // remain intact expressions and preserve their exact inferred `UnitTypeId`.
        if let Some(repaired_text) = replace_span_with_spaces(text, dot.span().start(), erase_end)
            && let Some((repaired, repaired_su, repaired_sid)) =
                recover_unit_snapshot(snapshot, source_unit, source_id, repaired_text)
        {
            return dot_completions(
                &repaired,
                repaired_su,
                repaired_sid,
                text,
                receiver_tokens,
                clamped,
                prefix,
            );
        }
        // Pass 2: fallback for type/package receivers (`Color.`, `MyGreeter.`, `a.b.MyGreeter.`)
        // by replacing the full receiver expression with a same-length `0   ` placeholder.
        let expr_start =
            find_receiver_expression_start(receiver_tokens).unwrap_or_else(|| dot.span().start());
        if let Some(repaired_text) = replace_span_with_zero(text, expr_start, erase_end)
            && let Some((repaired, repaired_su, repaired_sid)) =
                recover_unit_snapshot(snapshot, source_unit, source_id, repaired_text)
        {
            return dot_completions(
                &repaired,
                repaired_su,
                repaired_sid,
                text,
                receiver_tokens,
                clamped,
                prefix,
            );
        }
        return dot_completions(
            snapshot,
            source_unit,
            source_id,
            text,
            receiver_tokens,
            clamped,
            prefix,
        );
    }

    if snapshot.typed().is_none()
        && !prefix.is_empty()
        && let Some(last) = tokens.last()
        && let Some(repaired_text) = replace_span_with_zero(text, last.span().start(), erase_end)
        && let Some((repaired, repaired_su, repaired_sid)) =
            recover_unit_snapshot(snapshot, source_unit, source_id, repaired_text)
    {
        return scope_completions(&repaired, repaired_su, repaired_sid, clamped, prefix);
    }

    scope_completions(snapshot, source_unit, source_id, clamped, prefix)
}

#[allow(clippy::too_many_arguments)]
fn dot_completions(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    receiver_tokens: &[Lexeme],
    cursor_offset: usize,
    prefix: &str,
) -> Vec<CompletionItem> {
    let Some(recv_tok) = receiver_tokens.last() else {
        return Vec::new();
    };
    let names = snapshot.name_snapshot().names();
    let typed = snapshot.typed();
    let prefix_lower = prefix.to_ascii_lowercase();
    let mut items: BTreeMap<String, CompletionItem> = BTreeMap::new();

    // 1. Multi-segment package qualifier completion (e.g. `a.shared.`).
    let qualifier = collect_qualifier_segments(text, receiver_tokens);
    if !qualifier.is_empty() {
        for pkg in names.index().packages() {
            let Some(pkg_name) = pkg.name() else {
                continue;
            };
            let segs = pkg_name.segments();
            if segs.len() > qualifier.len()
                && segs
                    .iter()
                    .zip(qualifier.iter())
                    .all(|(a, b)| a.as_str() == *b)
            {
                let next_seg = &segs[qualifier.len()];
                if matches_prefix(next_seg, &prefix_lower) {
                    insert_item(
                        &mut items,
                        next_seg,
                        CompletionItemKind::MODULE,
                        Some("package".to_owned()),
                        "0",
                    );
                }
            }
        }
        for decl in names.index().declarations() {
            let matches_pkg = names
                .index()
                .packages()
                .get(decl.package().index())
                .and_then(|p| p.name())
                .is_some_and(|name| {
                    name.segments().len() == qualifier.len()
                        && name
                            .segments()
                            .iter()
                            .zip(qualifier.iter())
                            .all(|(a, b)| a.as_str() == *b)
                });
            let accessible = crate::completion_kernel::top_level_accessible(
                decl.source_unit() == source_unit,
                decl.visibility(),
            );
            if matches_pkg && accessible && matches_prefix(decl.name(), &prefix_lower) {
                let detail = typed.and_then(|t| decl_detail(decl.id(), t, names));
                insert_item(
                    &mut items,
                    decl.name(),
                    decl_completion_kind(decl, typed),
                    detail,
                    "1",
                );
            }
        }
    }

    let Some(typed) = typed else {
        return items.into_values().collect();
    };
    let parsed_files = snapshot.name_snapshot().parsed_files();
    let parsed_file = parsed_files.iter().find(|p| p.source_id() == source_id);

    // 1b. Qualified `super<Interface>.` completion -> default-implemented interface methods only.
    if let Some((iface_decl, iface_nominal, iface_args)) = resolve_super_interface(
        names,
        typed,
        parsed_files,
        parsed_file,
        snapshot.name_snapshot().sources(),
        source_unit,
        cursor_offset,
        text,
        receiver_tokens,
    ) {
        let inside_iface =
            is_inside_nominal_decl(parsed_files, iface_decl, source_unit, cursor_offset);
        let subst = [nominal_type_substitutions(iface_nominal, &iface_args)];
        for member in iface_nominal.members() {
            if crate::completion_kernel::member_accessible(inside_iface, member.visibility())
                && !crate::scope_query::is_abstract_interface_method(
                    parsed_files,
                    member.name_span(),
                )
                && matches_prefix(member.name(), &prefix_lower)
            {
                insert_item(
                    &mut items,
                    member.name(),
                    CompletionItemKind::METHOD,
                    Some(format_subst_callable(member, typed, names, &subst)),
                    "1",
                );
            }
        }
        return items.into_values().collect();
    }

    // 2. If `recv_tok` resolves via definition index to a nominal type, emit static/companion/enum/object members.
    if let Some((_, targets)) = snapshot
        .definitions()
        .entry_at(source_unit, recv_tok.span().start())
        && let Some(target) = targets.first().copied()
        && names.index().declarations().iter().any(|d| {
            d.source_unit() == target.source_unit
                && d.name_span() == target.span
                && d.namespace() == Namespace::Type
        })
    {
        add_target_dot_completions(
            names,
            typed,
            parsed_files,
            source_unit,
            cursor_offset,
            target.source_unit,
            target.span,
            &prefix_lower,
            &mut items,
        );
        return items.into_values().collect();
    }

    // 3. Expression-type lookup handles chained access (`obj.field.`), call results (`factory().`), and locals (`origin.`).
    let expr_start = find_receiver_expression_start(receiver_tokens);
    if let Some(ty_id) = expression_type_ending_at(
        typed,
        names,
        parsed_file,
        source_unit,
        expr_start,
        recv_tok.span().end(),
    ) {
        add_type_member_completions(
            ty_id,
            typed,
            names,
            parsed_files,
            source_unit,
            cursor_offset,
            &prefix_lower,
            &mut items,
        );
        return items.into_values().collect();
    }

    // 4. Definition-index lookup for value symbols when receiver AST was replaced or partial.
    if let Some((_, targets)) = snapshot
        .definitions()
        .entry_at(source_unit, recv_tok.span().start())
        && let Some(target) = targets.first().copied()
    {
        add_target_dot_completions(
            names,
            typed,
            parsed_files,
            source_unit,
            cursor_offset,
            target.source_unit,
            target.span,
            &prefix_lower,
            &mut items,
        );
        return items.into_values().collect();
    }

    // 5. Package-qualified nominal type receiver (e.g. `a.b.MyGreeter.` recovered via Pass 2).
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
                .is_some_and(|name| {
                    name.segments().len() == pkg_segs.len()
                        && name
                            .segments()
                            .iter()
                            .zip(pkg_segs.iter())
                            .all(|(a, b)| a.as_str() == *b)
                });
            let accessible = crate::completion_kernel::top_level_accessible(
                decl.source_unit() == source_unit,
                decl.visibility(),
            );
            if pkg_matches && accessible {
                add_target_dot_completions(
                    names,
                    typed,
                    parsed_files,
                    source_unit,
                    cursor_offset,
                    decl.source_unit(),
                    decl.name_span(),
                    &prefix_lower,
                    &mut items,
                );
            }
        }
        if !items.is_empty() {
            return items.into_values().collect();
        }
    }

    // 6. Lexical scope or visible declaration fallback (e.g. `Color.` or `MyGreeter.` recovered via Pass 2).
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
        add_type_member_completions(
            ty_id,
            typed,
            names,
            parsed_files,
            source_unit,
            cursor_offset,
            &prefix_lower,
            &mut items,
        );
        return items.into_values().collect();
    }

    for (visible_name, decl) in visible_declarations(
        names,
        parsed_file,
        snapshot.name_snapshot().sources(),
        source_unit,
    ) {
        if visible_name == recv_name {
            add_target_dot_completions(
                names,
                typed,
                parsed_files,
                source_unit,
                cursor_offset,
                decl.source_unit(),
                decl.name_span(),
                &prefix_lower,
                &mut items,
            );
        }
    }

    items.into_values().collect()
}

#[allow(clippy::too_many_arguments)]
fn add_target_dot_completions(
    names: &CompilationUnitNames,
    typed: &CompilationUnitTypes,
    parsed_files: &[ParsedFile],
    caller_unit: SourceUnitId,
    cursor_offset: usize,
    target_unit: SourceUnitId,
    target_span: lang_frontend::source::Span,
    prefix_lower: &str,
    items: &mut BTreeMap<String, CompletionItem>,
) {
    // Case A: target is a nominal type declaration (static companion / constants / enum cases).
    if let Some(decl) = names.index().declarations().iter().find(|d| {
        d.source_unit() == target_unit
            && d.name_span() == target_span
            && d.namespace() == Namespace::Type
    }) && let Some(sig) = typed.signatures().declaration(decl.id())
        && let Some(nominal) = sig.nominal()
    {
        let inside_decl = is_inside_nominal_decl(parsed_files, decl, caller_unit, cursor_offset);
        for member in nominal.companion_members() {
            if crate::completion_kernel::member_accessible(inside_decl, member.visibility())
                && matches_prefix(member.name(), prefix_lower)
            {
                insert_item(
                    items,
                    member.name(),
                    CompletionItemKind::METHOD,
                    Some(format_callable_detail(member, typed, names)),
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
            inside_decl,
            prefix_lower,
            items,
        );
        for case in nominal.enum_cases() {
            if matches_prefix(case.name(), prefix_lower) {
                let detail =
                    crate::symbols::format_enum_case_detail(case, decl.name(), typed, names);
                insert_item(
                    items,
                    case.name(),
                    CompletionItemKind::ENUM_MEMBER,
                    Some(detail),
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
                parsed_files,
                caller_unit,
                cursor_offset,
                prefix_lower,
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
            parsed_files,
            caller_unit,
            cursor_offset,
            prefix_lower,
            items,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn add_type_member_completions(
    mut ty_id: UnitTypeId,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed_files: &[ParsedFile],
    caller_unit: SourceUnitId,
    cursor_offset: usize,
    prefix_lower: &str,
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
        parsed_files,
        caller_unit,
        cursor_offset,
        prefix_lower,
        items,
    );
}

#[allow(clippy::too_many_arguments)]
fn add_nominal_instance_members(
    owner_decl: &UnitDeclaration,
    nominal: &lang_frontend::type_checking::UnitNominalSignature,
    type_args: &[UnitTypeId],
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed_files: &[ParsedFile],
    caller_unit: SourceUnitId,
    cursor_offset: usize,
    prefix_lower: &str,
    items: &mut BTreeMap<String, CompletionItem>,
) {
    let inside_owner = is_inside_nominal_decl(parsed_files, owner_decl, caller_unit, cursor_offset);
    let owner_subst = [nominal_type_substitutions(nominal, type_args)];
    for field in nominal.fields() {
        if crate::completion_kernel::member_accessible(inside_owner, field.visibility())
            && matches_prefix(field.name(), prefix_lower)
        {
            insert_item(
                items,
                field.name(),
                CompletionItemKind::FIELD,
                format_subst_type(field.ty(), typed, names, &owner_subst),
                "0",
            );
        }
    }
    for member in nominal.members() {
        if crate::completion_kernel::member_accessible(inside_owner, member.visibility())
            && matches_prefix(member.name(), prefix_lower)
        {
            insert_item(
                items,
                member.name(),
                CompletionItemKind::METHOD,
                Some(format_subst_callable(member, typed, names, &owner_subst)),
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
            if crate::completion_kernel::member_accessible(inside_iface, member.visibility())
                && matches_prefix(member.name(), prefix_lower)
            {
                insert_item(
                    items,
                    member.name(),
                    CompletionItemKind::METHOD,
                    Some(format_subst_callable(member, typed, names, &iface_subst)),
                    "2",
                );
            }
        }
    }
}

fn scope_completions(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    source_id: SourceId,
    offset: usize,
    prefix: &str,
) -> Vec<CompletionItem> {
    let names = snapshot.name_snapshot().names();
    let typed = snapshot.typed();
    let sources = snapshot.name_snapshot().sources();
    let parsed_file = snapshot
        .name_snapshot()
        .parsed_files()
        .iter()
        .find(|p| p.source_id() == source_id);
    let prefix_lower = prefix.to_ascii_lowercase();
    let mut items: BTreeMap<String, CompletionItem> = BTreeMap::new();

    // 1. Lexically enclosing local scopes (innermost -> outermost; excludes self-initializer).
    for (sym_id, sym) in local_symbols_in_scope(names, parsed_file, source_unit, source_id, offset)
    {
        if !matches_prefix(sym.name(), &prefix_lower) {
            continue;
        }
        let detail = typed.and_then(|t| {
            t.symbol_type(UnitSymbolId::new(source_unit, sym_id))
                .and_then(|ty| format_unit_type(ty, t, names))
        });
        insert_item(
            &mut items,
            sym.name(),
            map_completion_kind(sym.kind()),
            detail,
            "0",
        );
    }

    // 1b. Enclosing instance nominal type's own fields and member methods (excludes `companion`).
    if let (Some(typed), Some(parsed)) = (typed, parsed_file)
        && let Some(owner_decl) =
            enclosing_instance_nominal_decl(names, parsed, source_unit, offset)
        && let Some(nominal) = typed
            .signatures()
            .declaration(owner_decl.id())
            .and_then(|s| s.nominal())
    {
        for field in nominal.fields() {
            if matches_prefix(field.name(), &prefix_lower) {
                insert_item(
                    &mut items,
                    field.name(),
                    CompletionItemKind::FIELD,
                    format_unit_type(field.ty(), typed, names),
                    "0b",
                );
            }
        }
        for member in nominal.members() {
            if matches_prefix(member.name(), &prefix_lower) {
                insert_item(
                    &mut items,
                    member.name(),
                    CompletionItemKind::METHOD,
                    Some(format_callable_detail(member, typed, names)),
                    "0c",
                );
            }
        }
    }

    // 2. Visible top-level declarations (same file, same package non-private, and imports/aliases).
    let current_pkg = names
        .index()
        .source_units()
        .iter()
        .find(|u| u.id() == source_unit)
        .map(|u| u.package());
    for (visible_name, decl) in visible_declarations(names, parsed_file, sources, source_unit) {
        if !matches_prefix(&visible_name, &prefix_lower) {
            continue;
        }
        let detail = typed.and_then(|t| decl_detail(decl.id(), t, names));
        let rank =
            crate::completion_kernel::declaration_rank_tag(Some(decl.package()) == current_pkg);
        insert_item(
            &mut items,
            &visible_name,
            decl_completion_kind(decl, typed),
            detail,
            rank,
        );
    }

    // 2a. Prelude builtins (`Display`, builtin functions, scalar types, capabilities, and intrinsics):
    //     in-scope declarations from step 2 still take precedence, while unimported cross-package
    //     declarations in step 2b must not shadow prelude builtins.
    if names.builtin_display_source().is_some() && matches_prefix("Display", &prefix_lower) {
        insert_item(
            &mut items,
            "Display",
            CompletionItemKind::INTERFACE,
            Some("builtin interface".to_owned()),
            "3",
        );
    }
    for &(name, sig) in crate::completion_kernel::BUILTIN_FUNCTIONS {
        if matches_prefix(name, &prefix_lower) {
            insert_item(
                &mut items,
                name,
                CompletionItemKind::FUNCTION,
                Some(sig.to_owned()),
                "3",
            );
        }
    }
    for ty in BuiltinType::ALL.iter().map(|b| b.name()).chain(
        crate::completion_kernel::BUILTIN_CAPABILITIES_AND_INTRINSICS
            .iter()
            .copied(),
    ) {
        if matches_prefix(ty, &prefix_lower) {
            insert_item(
                &mut items,
                ty,
                CompletionItemKind::STRUCT,
                Some("builtin type".to_owned()),
                "4",
            );
        }
    }

    // 2b. Cross-package unimported accessible declarations with `additionalTextEdits` auto-import.
    // Keyed by FQN so distinct packages exporting the same short name are all offered while
    // same-FQN overloads are deduplicated and already-in-scope names remain shadowed.
    let mut auto_imports: BTreeMap<String, CompletionItem> = BTreeMap::new();
    if !prefix_lower.is_empty()
        && !snippet_context::is_inside_import_statement(snapshot, source_id, offset)
        && let Ok(text) = sources.source_text(source_id)
        && let Ok((insert_pos, insert_prefix, insert_suffix)) =
            import_insertion_point(sources, source_id, parsed_file, text)
    {
        let embedded = names.builtin_display_source();
        for decl in names.index().declarations() {
            if Some(decl.name_span().source_id()) == embedded
                || Some(decl.package()) == current_pkg
                || !matches!(
                    decl.visibility(),
                    DeclarationVisibility::Public | DeclarationVisibility::Internal
                )
                || !matches_prefix(decl.name(), &prefix_lower)
                || items.contains_key(decl.name())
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
            auto_imports.insert(
                fqn.clone(),
                CompletionItem {
                    label: decl.name().to_owned(),
                    kind: Some(decl_completion_kind(decl, typed)),
                    detail,
                    sort_text: Some(format!("2z_{}_{fqn}", decl.name())),
                    additional_text_edits: Some(vec![edit]),
                    ..CompletionItem::default()
                },
            );
        }
    }

    items
        .into_values()
        .chain(auto_imports.into_values())
        .collect()
}

fn decl_detail(
    decl_id: lang_frontend::name_resolution::DeclarationId,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
) -> Option<String> {
    let sig = typed.signatures().declaration(decl_id)?;
    if let Some(callable) = sig.callable() {
        Some(format_callable_detail(callable, typed, names))
    } else {
        typed
            .symbol_type(sig.symbol())
            .and_then(|ty| format_unit_type(ty, typed, names))
            .or_else(|| format_unit_type(sig.ty(), typed, names))
    }
}

fn matches_prefix(name: &str, prefix_lower: &str) -> bool {
    prefix_lower.is_empty() || name.to_ascii_lowercase().starts_with(prefix_lower)
}

fn insert_item(
    items: &mut BTreeMap<String, CompletionItem>,
    name: &str,
    kind: CompletionItemKind,
    detail: Option<String>,
    rank: &str,
) {
    items
        .entry(name.to_owned())
        .or_insert_with(|| CompletionItem {
            label: name.to_owned(),
            kind: Some(kind),
            detail,
            sort_text: Some(format!("{rank}_{name}")),
            ..CompletionItem::default()
        });
}

fn decl_completion_kind(
    decl: &UnitDeclaration,
    typed: Option<&CompilationUnitTypes>,
) -> CompletionItemKind {
    if decl.kind() == FrontSymbolKind::Classifier
        && let Some(nominal) = typed
            .and_then(|t| t.signatures().declaration(decl.id()))
            .and_then(|s| s.nominal())
    {
        return match nominal.kind() {
            NominalKind::Interface => CompletionItemKind::INTERFACE,
            NominalKind::EnumClass => CompletionItemKind::ENUM,
            NominalKind::Class | NominalKind::ValueClass | NominalKind::Object => {
                CompletionItemKind::CLASS
            }
        };
    }
    map_completion_kind(decl.kind())
}

fn map_completion_kind(kind: FrontSymbolKind) -> CompletionItemKind {
    crate::completion_kernel::map_completion_kind(kind)
}
