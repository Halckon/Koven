//! `textDocument/codeAction` 实现：未解析名称自动导入（QuickFix）与显式类型标注（Refactor）。

mod binary_refactor;
mod body_refactor;
mod call_and_member_quickfixes;
mod diagnostic_quickfixes;
mod if_refactor;
mod interface_stubs;
mod organize_imports;
mod syntax_quickfixes;
mod unused_imports;
mod when_else_quickfixes;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use lang_frontend::{
    lexer::{LexemeKind, Symbol, TokenKind},
    name_resolution::{
        CompilationUnitNames, DeclarationId, DeclarationVisibility, Namespace, SourceUnitId,
        UnitReferenceTarget, UnitSymbolId,
    },
    parser::{ClassifierKind, Item, NameMarker, ParsedFile},
    source::SourceId,
    type_checking::{BuiltinType, CompilationUnitTypes, ParameterMode, UnitTypeId, UnitTypeKind},
};
use lsp_types::{
    CodeAction, CodeActionKind, CodeActionOrCommand, DocumentChangeOperation, DocumentChanges,
    OneOf, OptionalVersionedTextDocumentIdentifier, Position, Range, TextDocumentEdit, TextEdit,
    Uri, WorkspaceEdit,
};

use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    rename::is_valid_rename_identifier,
    scope_query::{non_trivia_tokens_through, visible_declarations},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

const UNRESOLVED_NAME_CODE: &str = "L0080";
const MISSING_INTERFACE_MEMBER_CODE: &str = "L0101";
const CONFLICTING_INTERFACE_DEFAULT_CODE: &str = "L0102";

/// 为当前文档的选定范围生成快速修复与重构 CodeAction（自动导入、添加显式类型标注）。
#[allow(clippy::too_many_arguments)]
pub(crate) fn code_actions(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    source_id: SourceId,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    only: Option<&[CodeActionKind]>,
    supports_document_changes: bool,
) -> Result<Vec<CodeActionOrCommand>, PositionMappingError> {
    let sources = snapshot.name_snapshot().sources();
    let names = snapshot.name_snapshot().names();
    let Ok(text) = sources.source_text(source_id) else {
        return Ok(Vec::new());
    };
    let parsed_files = snapshot.name_snapshot().parsed_files();
    let parsed_file = parsed_files.iter().find(|p| p.source_id() == source_id);
    let mut actions = Vec::new();

    let allow_quickfix = kind_allowed(only, &CodeActionKind::QUICKFIX);
    let allow_refactor = kind_allowed(only, &CodeActionKind::REFACTOR_REWRITE);
    let allow_organize = kind_allowed(only, &CodeActionKind::SOURCE_ORGANIZE_IMPORTS);

    // 1. QuickFix: Auto-import for L0080 unresolved names overlapping `requested_range`.
    if allow_quickfix {
        let current_pkg = names
            .index()
            .source_units()
            .iter()
            .find(|u| u.id() == source_unit)
            .map(|u| u.package());
        let existing_imports = collect_existing_import_bindings(parsed_file, text);
        let (insert_pos, insert_prefix, insert_suffix) =
            import_insertion_point(sources, source_id, parsed_file, text)?;

        let mut seen_fqns: BTreeSet<String> = BTreeSet::new();
        for diag in snapshot.diagnostics() {
            if diag.code().to_string() != UNRESOLVED_NAME_CODE
                || diag.primary_span().source_id() != source_id
            {
                continue;
            }
            let diag_range = span_range(sources, diag.primary_span())?;
            if !ranges_overlap(diag_range, requested_range) {
                continue;
            }
            let Ok(ident) = sources.slice(diag.primary_span()) else {
                continue;
            };
            if !is_valid_rename_identifier(ident) {
                continue;
            }

            // Only offer auto-import for genuine bare unresolved name/type references (never for
            // missing/inaccessible members like `x.foo()`, qualified paths `a.foo`, or `import` paths).
            let span = diag.primary_span();
            let inside_import = parsed_file.is_some_and(|p| {
                p.imports()
                    .iter()
                    .any(|imp| imp.span.start() <= span.start() && span.end() <= imp.span.end())
            });
            if inside_import {
                continue;
            }
            let preceded_by_dot = non_trivia_tokens_through(sources, source_id, span.start())
                .last()
                .is_some_and(|tok| {
                    matches!(
                        tok.kind(),
                        LexemeKind::Token(TokenKind::Symbol(Symbol::Dot | Symbol::QuestionDot))
                    )
                });
            if preceded_by_dot {
                continue;
            }
            let Some(unresolved_ref) = names.references().iter().find(|r| {
                r.source_unit() == source_unit
                    && r.span() == span
                    && matches!(r.target(), UnitReferenceTarget::Unresolved)
            }) else {
                continue;
            };
            let expected_ns = unresolved_ref.namespace().or_else(|| {
                parsed_file.and_then(|p| {
                    let in_type = p.ast().type_refs().iter().any(|(_, n)| {
                        n.span().start() <= span.start() && span.end() <= n.span().end()
                    });
                    in_type.then_some(Namespace::Type)
                })
            });
            let lexemes = lang_frontend::lexer::lex(sources, source_id)
                .map(|lexed| lexed.lexemes().to_vec())
                .unwrap_or_default();
            let next_tok_idx = lexemes.iter().position(|tok| {
                !matches!(tok.kind(), LexemeKind::Trivia(_) | LexemeKind::Eof)
                    && tok.span().start() >= span.end()
            });
            let next_tok_kind = next_tok_idx.map(|i| lexemes[i].kind());
            let followed_by_dot = matches!(
                next_tok_kind,
                Some(LexemeKind::Token(TokenKind::Symbol(Symbol::Dot)))
            );
            let followed_by_callable_ref = matches!(
                next_tok_kind,
                Some(LexemeKind::Token(TokenKind::Symbol(Symbol::ColonColon)))
            );
            let followed_by_call =
                is_call_callee_position(parsed_file, &lexemes, next_tok_idx, span);

            // Collect all unique importable FQNs matching `ident` and namespace in other packages.
            let mut candidates: BTreeSet<String> = BTreeSet::new();
            for decl in names.index().declarations() {
                if decl.name() != ident || Some(decl.package()) == current_pkg {
                    continue;
                }
                if !matches!(
                    decl.visibility(),
                    DeclarationVisibility::Public | DeclarationVisibility::Internal
                ) {
                    continue;
                }
                let ns_ok = match expected_ns {
                    Some(Namespace::Type) => decl.namespace() == Namespace::Type,
                    Some(Namespace::Value) => {
                        decl.namespace() == Namespace::Value
                            || is_constructible_classifier(
                                decl,
                                parsed_files,
                                followed_by_call,
                                followed_by_dot,
                                followed_by_callable_ref,
                            )
                    }
                    None => true,
                };
                if !ns_ok {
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
                // Only skip if this exact `(fqn, local_name)` binding already exists.
                if !existing_imports.contains(&(fqn.clone(), ident.to_owned())) {
                    candidates.insert(fqn);
                }
            }

            let is_preferred = candidates.len() == 1;
            for fqn in candidates {
                if !seen_fqns.insert(fqn.clone()) {
                    continue;
                }
                let new_text = format!("{insert_prefix}import {fqn}{insert_suffix}");
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(Range::new(insert_pos, insert_pos), new_text),
                    supports_document_changes,
                );
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: format!("Import {fqn}"),
                    kind: Some(CodeActionKind::QUICKFIX),
                    is_preferred: is_preferred.then_some(true),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
            }
        }
        // 1b. QuickFix: Implement missing abstract interface members for L0101.
        if let Some(typed) = snapshot.typed()
            && let Some(parsed) = parsed_file
        {
            let visible_types: Vec<(String, DeclarationId)> =
                visible_declarations(names, Some(parsed), sources, source_unit)
                    .into_iter()
                    .filter(|(_, d)| d.namespace() == Namespace::Type)
                    .map(|(n, d)| (n, d.id()))
                    .collect();
            interface_stubs::add_missing_interface_member_actions(
                snapshot,
                typed,
                names,
                parsed,
                parsed_files,
                sources,
                source_unit,
                source_id,
                text,
                uri,
                doc_version,
                requested_range,
                &visible_types,
                supports_document_changes,
                &mut actions,
            )?;
            diagnostic_quickfixes::add_diagnostic_quickfixes(
                snapshot,
                typed,
                names,
                parsed,
                parsed_files,
                sources,
                source_unit,
                source_id,
                text,
                uri,
                doc_version,
                requested_range,
                &visible_types,
                supports_document_changes,
                &mut actions,
            )?;
        }

        // 1c. QuickFix: Remove unused / unresolved imports & fix `when` `else` branches.
        if let Some(parsed) = parsed_file {
            unused_imports::add_unused_import_actions(
                names,
                parsed,
                sources,
                source_unit,
                source_id,
                text,
                uri,
                doc_version,
                requested_range,
                supports_document_changes,
                &mut actions,
            )?;
            unused_imports::add_unresolved_import_actions(
                snapshot,
                parsed,
                sources,
                source_id,
                text,
                uri,
                doc_version,
                requested_range,
                supports_document_changes,
                &mut actions,
            )?;
            when_else_quickfixes::add_when_else_quickfixes(
                snapshot,
                parsed,
                sources,
                source_id,
                text,
                uri,
                doc_version,
                requested_range,
                supports_document_changes,
                &mut actions,
            )?;
            call_and_member_quickfixes::add_call_and_member_quickfixes(
                snapshot,
                parsed,
                sources,
                source_unit,
                source_id,
                text,
                uri,
                doc_version,
                requested_range,
                supports_document_changes,
                &mut actions,
            )?;
        }
        // 1d. Syntax-level QuickFixes (work even when type checking is skipped after parse recovery).
        syntax_quickfixes::add_syntax_quickfixes(
            snapshot,
            parsed_file,
            sources,
            source_id,
            text,
            uri,
            doc_version,
            requested_range,
            supports_document_changes,
            &mut actions,
        )?;
    }

    // 1e. Source action: Organize imports (`source.organizeImports`).
    if allow_organize && let Some(parsed) = parsed_file {
        organize_imports::add_organize_imports_action(
            names,
            parsed,
            sources,
            source_unit,
            source_id,
            text,
            uri,
            doc_version,
            supports_document_changes,
            &mut actions,
        )?;
    }

    // 2a. Refactor: Convert function between expression body and block body (SPEC-0392 §839)
    //     & Invert 'if' condition (SPEC-0392 §846).
    if allow_refactor && let Some(parsed) = parsed_file {
        body_refactor::add_function_body_refactor_actions(
            parsed,
            sources,
            source_id,
            text,
            uri,
            doc_version,
            requested_range,
            supports_document_changes,
            &mut actions,
        )?;
        if_refactor::add_invert_if_refactor_actions(
            parsed,
            sources,
            source_id,
            text,
            uri,
            doc_version,
            requested_range,
            supports_document_changes,
            &mut actions,
        )?;
        if_refactor::add_replace_if_with_when_actions(
            parsed,
            sources,
            source_id,
            text,
            uri,
            doc_version,
            requested_range,
            supports_document_changes,
            &mut actions,
        )?;
        binary_refactor::add_flip_binary_refactor_actions(
            snapshot,
            source_unit,
            parsed,
            sources,
            source_id,
            text,
            uri,
            doc_version,
            requested_range,
            supports_document_changes,
            &mut actions,
        )?;
    }

    // 2b. Refactor: Add explicit type annotation `: T` on unannotated `val`/`var` intersecting `requested_range`,
    //     preserving import aliases or using qualified names when the bare name does not resolve to the target type.
    if allow_refactor
        && let Some(typed) = snapshot.typed()
        && let Some(parsed) = parsed_file
        && let Some(unit_names) = names
            .source_units()
            .iter()
            .find(|u| u.source_unit() == source_unit)
    {
        let visible_types: Vec<(String, DeclarationId)> =
            visible_declarations(names, Some(parsed), sources, source_unit)
                .into_iter()
                .filter(|(_, d)| d.namespace() == Namespace::Type)
                .map(|(n, d)| (n, d.id()))
                .collect();
        let modified_spans: Vec<(lang_frontend::ast::ItemId, lang_frontend::source::Span)> = parsed
            .ast()
            .items()
            .iter()
            .filter_map(|(_, node)| match node.payload() {
                Item::Modified { declaration, .. } => Some((*declaration, node.span())),
                _ => None,
            })
            .collect();
        let mut seen_offsets: BTreeSet<usize> = BTreeSet::new();
        for (item_id, node) in parsed.ast().items().iter() {
            let (Item::Variable {
                name: NameMarker::Present(name_span),
                type_ref: None,
                ..
            }
            | Item::Constant {
                name: NameMarker::Present(name_span),
                type_ref: None,
                ..
            }) = node.payload()
            else {
                continue;
            };
            if name_span.source_id() != source_id || !seen_offsets.insert(name_span.start()) {
                continue;
            }
            let effective_span = modified_spans
                .iter()
                .find_map(|&(id, span)| (id == item_id).then_some(span))
                .unwrap_or_else(|| node.span());
            let item_range = span_range(sources, effective_span)?;
            if !ranges_overlap(item_range, requested_range) {
                continue;
            }
            let Some(sym) = unit_names
                .resolution()
                .symbols()
                .iter()
                .find(|s| s.span() == *name_span)
            else {
                continue;
            };
            let Some(ty_id) = typed.symbol_type(UnitSymbolId::new(source_unit, sym.id())) else {
                continue;
            };
            let Some(ty_text) =
                format_type_in_scope(ty_id, typed, names, &visible_types, None, None, false, 0)
            else {
                continue;
            };
            let name_end = span_range(sources, *name_span)?.end;
            let edit = build_single_file_edit(
                uri,
                doc_version,
                TextEdit::new(Range::new(name_end, name_end), format!(": {ty_text}")),
                supports_document_changes,
            );
            actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                title: format!("Add explicit type ': {ty_text}'"),
                kind: Some(CodeActionKind::REFACTOR_REWRITE),
                edit: Some(edit),
                ..CodeAction::default()
            }));
        }
    }

    Ok(actions)
}

fn is_constructible_classifier(
    decl: &lang_frontend::name_resolution::UnitDeclaration,
    parsed_files: &[ParsedFile],
    followed_by_call: bool,
    followed_by_dot: bool,
    followed_by_callable_ref: bool,
) -> bool {
    if decl.namespace() != Namespace::Type {
        return false;
    }
    let Some(parsed) = parsed_files
        .iter()
        .find(|p| p.source_id() == decl.name_span().source_id())
    else {
        return false;
    };
    let Ok(node) = parsed.ast().items().get(decl.root()) else {
        return false;
    };
    let payload = match node.payload() {
        Item::Modified { declaration, .. } => parsed
            .ast()
            .items()
            .get(*declaration)
            .ok()
            .map(|n| n.payload()),
        other => Some(other),
    };
    let Some(Item::Classifier(c)) = payload else {
        return false;
    };
    let has_companion = || {
        c.body.as_ref().is_some_and(|body| {
            body.members.iter().any(|&member_id| {
                parsed
                    .ast()
                    .items()
                    .get(member_id)
                    .ok()
                    .is_some_and(|m| match m.payload() {
                        Item::Companion(_) => true,
                        Item::Modified { declaration, .. } => parsed
                            .ast()
                            .items()
                            .get(*declaration)
                            .ok()
                            .is_some_and(|inner| matches!(inner.payload(), Item::Companion(_))),
                        _ => false,
                    })
            })
        })
    };
    match c.kind {
        ClassifierKind::Object { .. } => true,
        ClassifierKind::Class { .. } | ClassifierKind::ValueClass { .. } => {
            followed_by_call || followed_by_callable_ref || (followed_by_dot && has_companion())
        }
        ClassifierKind::EnumClass { .. } => followed_by_dot || followed_by_callable_ref,
        ClassifierKind::Interface { .. } => {
            followed_by_callable_ref || (followed_by_dot && has_companion())
        }
    }
}

fn symbol_name_in_unit(names: &CompilationUnitNames, sym: UnitSymbolId) -> Option<String> {
    names
        .source_units()
        .iter()
        .find(|u| u.source_unit() == sym.source_unit())
        .and_then(|u| {
            u.resolution()
                .symbols()
                .iter()
                .find(|s| s.id() == sym.symbol())
        })
        .map(|s| s.name().to_owned())
}

/// 按当前文件的作用域/导入别名格式化类型文本，确保插入后可准确解析回原声明。
#[allow(clippy::too_many_arguments)]
fn format_type_in_scope(
    ty: UnitTypeId,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    visible_types: &[(String, DeclarationId)],
    substitutions: Option<&BTreeMap<UnitSymbolId, UnitTypeId>>,
    renamed_type_params: Option<&BTreeMap<UnitSymbolId, String>>,
    allow_nothing: bool,
    depth: usize,
) -> Option<String> {
    if depth > 16 {
        return None;
    }
    match typed.types().get(ty)? {
        UnitTypeKind::Builtin(BuiltinType::Nothing) if !allow_nothing => None,
        UnitTypeKind::Builtin(b) => Some(b.name().to_owned()),
        UnitTypeKind::Nullable(inner) => {
            if matches!(
                typed.types().get(*inner),
                Some(UnitTypeKind::Function { .. })
            ) {
                return None;
            }
            Some(format!(
                "{}?",
                format_type_in_scope(
                    *inner,
                    typed,
                    names,
                    visible_types,
                    substitutions,
                    renamed_type_params,
                    allow_nothing,
                    depth + 1
                )?
            ))
        }
        UnitTypeKind::Function {
            move_only,
            parameters,
            return_type,
        } => {
            let mut params = Vec::with_capacity(parameters.len());
            for p in parameters {
                let pt = format_type_in_scope(
                    p.ty(),
                    typed,
                    names,
                    visible_types,
                    substitutions,
                    renamed_type_params,
                    allow_nothing,
                    depth + 1,
                )?;
                let mode = match p.mode() {
                    ParameterMode::Value => "own ",
                    ParameterMode::Borrow => "",
                    ParameterMode::Inout => "inout ",
                };
                params.push(format!("{mode}{pt}"));
            }
            let ret = format_type_in_scope(
                *return_type,
                typed,
                names,
                visible_types,
                substitutions,
                renamed_type_params,
                allow_nothing,
                depth + 1,
            )?;
            let prefix = if *move_only { "move " } else { "" };
            Some(format!("{prefix}({}) -> {ret}", params.join(", ")))
        }
        UnitTypeKind::Nominal {
            declaration,
            arguments,
        } => {
            let base = resolve_nominal_type_spelling(*declaration, names, visible_types)?;
            if arguments.is_empty() {
                Some(base)
            } else {
                let mut args = Vec::with_capacity(arguments.len());
                for arg in arguments {
                    args.push(format_type_in_scope(
                        *arg,
                        typed,
                        names,
                        visible_types,
                        substitutions,
                        renamed_type_params,
                        allow_nothing,
                        depth + 1,
                    )?);
                }
                Some(format!("{base}<{}>", args.join(", ")))
            }
        }
        UnitTypeKind::Intrinsic {
            constructor,
            arguments,
        } => {
            let base = format!("{constructor:?}");
            if arguments.is_empty() {
                Some(base)
            } else {
                let mut args = Vec::with_capacity(arguments.len());
                for arg in arguments {
                    args.push(format_type_in_scope(
                        *arg,
                        typed,
                        names,
                        visible_types,
                        substitutions,
                        renamed_type_params,
                        allow_nothing,
                        depth + 1,
                    )?);
                }
                Some(format!("{base}<{}>", args.join(", ")))
            }
        }
        UnitTypeKind::TypeParameter(sym) => {
            if let Some(target) = substitutions.and_then(|map| map.get(sym).copied()) {
                return format_type_in_scope(
                    target,
                    typed,
                    names,
                    visible_types,
                    None,
                    renamed_type_params,
                    allow_nothing,
                    depth + 1,
                );
            }
            if let Some(renamed) = renamed_type_params.and_then(|map| map.get(sym)) {
                return Some(renamed.clone());
            }
            symbol_name_in_unit(names, *sym)
        }
        UnitTypeKind::StaticSelf(_) => Some("Self".to_owned()),
        UnitTypeKind::Capability(cap) => Some(format!("{cap:?}")),
        UnitTypeKind::EnumCase { root, .. } => format_type_in_scope(
            *root,
            typed,
            names,
            visible_types,
            substitutions,
            renamed_type_params,
            allow_nothing,
            depth + 1,
        ),
        UnitTypeKind::IntegerLiteral(_) | UnitTypeKind::Deferred(_) | UnitTypeKind::Error => None,
    }
}

fn resolve_nominal_type_spelling(
    target_id: DeclarationId,
    names: &CompilationUnitNames,
    visible_types: &[(String, DeclarationId)],
) -> Option<String> {
    // Prefer an unambiguous visible name (including explicit alias like `import model.Point as P`).
    for (visible_name, id) in visible_types {
        if *id == target_id {
            let unique = visible_types
                .iter()
                .filter(|(n, _)| n == visible_name)
                .all(|(_, other)| *other == target_id);
            if unique {
                return Some(visible_name.clone());
            }
        }
    }
    // Otherwise fall back to fully qualified `pkg.Name` when non-default package.
    let decl = names
        .index()
        .declarations()
        .iter()
        .find(|d| d.id() == target_id)?;
    if Some(decl.name_span().source_id()) == names.builtin_display_source()
        && !visible_types
            .iter()
            .any(|(n, id)| n == decl.name() && *id != target_id)
    {
        return Some(decl.name().to_owned());
    }
    let pkg = names
        .index()
        .packages()
        .get(decl.package().index())
        .and_then(|p| p.name())?;
    if pkg.is_default() {
        None
    } else {
        Some(format!("{}.{}", pkg.segments().join("."), decl.name()))
    }
}

fn kind_allowed(only: Option<&[CodeActionKind]>, candidate: &CodeActionKind) -> bool {
    let Some(only) = only else {
        return true;
    };
    let cand_str = candidate.as_str();
    only.iter().any(|allowed| {
        let a = allowed.as_str();
        cand_str == a || cand_str.starts_with(&format!("{a}."))
    })
}

fn ranges_overlap(a: Range, b: Range) -> bool {
    crate::code_actions_kernel::ranges_overlap_coords(
        (a.start.line, a.start.character),
        (a.end.line, a.end.character),
        (b.start.line, b.start.character),
        (b.end.line, b.end.character),
    )
}

/// 返回已存在的 `(fqn, bound_local_name)` 精确导入集合，避免别名导入屏蔽原名自动导入。
fn collect_existing_import_bindings(
    parsed_file: Option<&ParsedFile>,
    text: &str,
) -> BTreeSet<(String, String)> {
    let mut out = BTreeSet::new();
    let Some(parsed) = parsed_file else {
        return out;
    };
    for import in parsed.imports() {
        if import.wildcard_span.is_some() {
            continue;
        }
        let segs: Vec<&str> = import
            .segments
            .iter()
            .filter_map(|s| {
                (s.span.start() <= s.span.end() && s.span.end() <= text.len())
                    .then_some(&text[s.span.start()..s.span.end()])
            })
            .collect();
        if let Some(&last) = segs.last() {
            let alias = import.alias.and_then(|a| {
                (!a.name_span.is_empty() && a.name_span.end() <= text.len())
                    .then_some(&text[a.name_span.start()..a.name_span.end()])
            });
            out.insert((segs.join("."), alias.unwrap_or(last).to_owned()));
        }
    }
    out
}

/// 按语法边界定位导入插入点（兼容同行 `package app; fun main()` 与紧跟多行块注释）。
pub(crate) fn import_insertion_point(
    sources: &lang_frontend::source::SourceMap,
    source_id: SourceId,
    parsed_file: Option<&ParsedFile>,
    text: &str,
) -> Result<(Position, &'static str, &'static str), PositionMappingError> {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    if let Some(parsed) = parsed_file {
        if let Some(last_import) = parsed.imports().last() {
            return insertion_after_header_span(
                sources,
                source_id,
                text,
                last_import.span.end(),
                nl,
                false,
            );
        }
        if let Some(pkg) = parsed.package() {
            return insertion_after_header_span(sources, source_id, text, pkg.span.end(), nl, true);
        }
    }
    Ok((Position::new(0, 0), "", nl))
}

fn insertion_after_header_span(
    sources: &lang_frontend::source::SourceMap,
    source_id: SourceId,
    text: &str,
    header_end: usize,
    nl: &'static str,
    blank_line_before: bool,
) -> Result<(Position, &'static str, &'static str), PositionMappingError> {
    let (offset, mode) =
        crate::code_actions_kernel::header_insertion_offset(text.as_bytes(), header_end);
    let pos = utf16_position(sources, source_id, offset)?;
    match mode {
        crate::code_actions_kernel::HeaderInsertMode::AfterLineBreak => {
            let prefix = if blank_line_before { nl } else { "" };
            Ok((pos, prefix, nl))
        }
        crate::code_actions_kernel::HeaderInsertMode::AtEof
        | crate::code_actions_kernel::HeaderInsertMode::SameLineTrailing => Ok((pos, nl, nl)),
    }
}

fn is_call_callee_position(
    parsed_file: Option<&ParsedFile>,
    lexemes: &[lang_frontend::lexer::Lexeme],
    next_tok_idx: Option<usize>,
    span: lang_frontend::source::Span,
) -> bool {
    if let Some(parsed) = parsed_file {
        let exprs = parsed.ast().expressions();
        let unwrap_group_span = |mut id: lang_frontend::ast::ExpressionId| loop {
            let Ok(node) = exprs.get(id) else {
                break None;
            };
            match node.payload() {
                lang_frontend::parser::Expression::Group { expression } => id = *expression,
                lang_frontend::parser::Expression::Name => break Some(node.span()),
                _ => break None,
            }
        };
        let is_ast_callee = exprs.iter().any(|(_, node)| {
            matches!(
                node.payload(),
                lang_frontend::parser::Expression::Call { callee, .. }
                    if unwrap_group_span(*callee) == Some(span)
            )
        });
        if is_ast_callee {
            return true;
        }
        let is_binary_operand = exprs.iter().any(|(_, node)| {
            matches!(
                node.payload(),
                lang_frontend::parser::Expression::Binary { left, right, .. }
                    if unwrap_group_span(*left) == Some(span)
                        || unwrap_group_span(*right) == Some(span)
            )
        });
        if is_binary_operand {
            return false;
        }
    }
    let Some(next_idx) = next_tok_idx else {
        return false;
    };
    match lexemes[next_idx].kind() {
        LexemeKind::Token(TokenKind::Symbol(Symbol::LeftParen | Symbol::LeftBrace)) => true,
        LexemeKind::Token(TokenKind::Symbol(Symbol::Less)) => {
            let mut depth = 0usize;
            for (idx, tok) in lexemes.iter().enumerate().skip(next_idx) {
                match tok.kind() {
                    LexemeKind::Trivia(_) => {}
                    LexemeKind::Eof => return false,
                    LexemeKind::Token(TokenKind::Symbol(Symbol::Less)) => depth += 1,
                    LexemeKind::Token(TokenKind::Symbol(Symbol::Greater)) => {
                        depth -= 1;
                        if depth == 0 {
                            return lexemes[idx + 1..]
                                .iter()
                                .find(|t| {
                                    !matches!(t.kind(), LexemeKind::Trivia(_) | LexemeKind::Eof)
                                })
                                .is_some_and(|t| {
                                    matches!(
                                        t.kind(),
                                        LexemeKind::Token(TokenKind::Symbol(
                                            Symbol::LeftParen | Symbol::LeftBrace
                                        ))
                                    )
                                });
                        }
                    }
                    LexemeKind::Token(TokenKind::Symbol(
                        Symbol::Semicolon | Symbol::LeftBrace | Symbol::RightBrace | Symbol::Equal,
                    )) => return false,
                    _ => {}
                }
            }
            false
        }
        _ => false,
    }
}

fn build_single_file_edit(
    uri: &Uri,
    doc_version: Option<i32>,
    edit: TextEdit,
    supports_document_changes: bool,
) -> WorkspaceEdit {
    build_single_file_edits(uri, doc_version, vec![edit], supports_document_changes)
}

pub(super) fn build_single_file_edits(
    uri: &Uri,
    doc_version: Option<i32>,
    edits: Vec<TextEdit>,
    supports_document_changes: bool,
) -> WorkspaceEdit {
    if supports_document_changes {
        WorkspaceEdit {
            document_changes: Some(DocumentChanges::Operations(vec![
                DocumentChangeOperation::Edit(TextDocumentEdit {
                    text_document: OptionalVersionedTextDocumentIdentifier {
                        uri: uri.clone(),
                        version: doc_version,
                    },
                    edits: edits.into_iter().map(OneOf::Left).collect(),
                }),
            ])),
            ..WorkspaceEdit::default()
        }
    } else {
        #[allow(clippy::mutable_key_type)]
        let changes = HashMap::from([(uri.clone(), edits)]);
        WorkspaceEdit {
            changes: Some(changes),
            ..WorkspaceEdit::default()
        }
    }
}
