//! `textDocument/codeAction` 实现：未解析名称自动导入（QuickFix）与显式类型标注（Refactor）。

mod batch_827_quickfixes;
mod batch_922_refactors;
mod batch_928_when_branches;
mod batch_930_inline_local;
mod batch_931_redundant_else;
mod batch_932_extract_local;
mod binary_refactor;
mod body_and_nonnull_refactors;
mod call_and_member_quickfixes;
mod call_mode_actions;
mod concrete_member_body_actions;
mod destructuring_actions;
mod diagnostic_quickfixes;
mod if_refactor;
mod immutable_place_actions;
mod inline_variable_refactor;
mod interface_stubs;
mod mutability_refactor;
mod named_args_refactor;
mod named_argument_actions;
mod null_safety_refactors;
mod organize_imports;
mod override_actions;
mod refactor_actions;
mod return_shape_actions;
mod safe_member_actions;
mod syntax_quickfixes;
mod top_level_const_actions;
mod type_annotation_refactor;
mod type_spelling;
mod unused_imports;
mod when_else_quickfixes;
mod when_exhaustive_actions;
mod when_structural_actions;

use std::collections::{BTreeSet, HashMap};

use lang_frontend::{
    lexer::{LexemeKind, Symbol, TokenKind},
    name_resolution::{DeclarationId, Namespace, SourceUnitId, UnitReferenceTarget},
    parser::{ClassifierKind, Item, ParsedFile},
    source::SourceId,
    type_checking::{CompilationUnitTypes, UnitTypeId},
};
use lsp_types::{
    CodeAction, CodeActionKind, CodeActionOrCommand, DocumentChangeOperation, DocumentChanges,
    OneOf, OptionalVersionedTextDocumentIdentifier, Position, Range, TextDocumentEdit, TextEdit,
    Uri, WorkspaceEdit,
};
pub(crate) use type_spelling::{
    format_type_in_scope, resolve_nominal_type_spelling, symbol_name_in_unit,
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
    let allow_extract = kind_allowed(only, &CodeActionKind::REFACTOR_EXTRACT);
    let allow_inline = kind_allowed(only, &CodeActionKind::REFACTOR_INLINE);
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
                if !crate::scope_query::declaration_accessible(names, source_unit, decl) {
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
            batch_928_when_branches::add_missing_when_branch_actions(
                typed,
                names,
                parsed,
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
            batch_827_quickfixes::add_diagnostic_quickfixes(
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

        // 1b2. QuickFix: Diagnostic-driven quickfixes (Stage-1/syntax + typed/ownership).
        if let Some(parsed) = parsed_file {
            diagnostic_quickfixes::add_diagnostic_quickfixes(
                snapshot,
                snapshot.typed(),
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

    // 2. Refactor: Unified REFACTOR_REWRITE dispatcher (PR #837) + PR #880 refactors.
    if allow_refactor
        && let Some(typed) = snapshot.typed()
        && let Some(parsed) = parsed_file
    {
        let visible_types: Vec<(String, DeclarationId)> =
            visible_declarations(names, Some(parsed), sources, source_unit)
                .into_iter()
                .filter(|(_, d)| d.namespace() == Namespace::Type)
                .map(|(n, d)| (n, d.id()))
                .collect();
        batch_922_refactors::add_batch_922_refactors(
            typed,
            parsed,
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
        batch_931_redundant_else::add_remove_redundant_else_actions(
            typed,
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
        refactor_actions::add_refactor_actions(
            snapshot,
            typed,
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

    // 2a. Refactor: Invert 'if', replace 'if'/'when', merge nested 'if', De Morgan, string interpolation, named args (SPEC-0392 §840-§871).
    if allow_refactor && let Some(parsed) = parsed_file {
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
        if_refactor::add_replace_when_with_if_actions(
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
        if_refactor::add_merge_nested_if_actions(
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
        binary_refactor::add_de_morgan_refactor_actions(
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
        binary_refactor::add_string_concat_to_interpolation_actions(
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
        named_args_refactor::add_named_arguments_refactor_actions(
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

    // 2b. Refactor: Add or safely remove explicit type annotations `: T` (SPEC-0392 §852).
    if allow_refactor && let Some(parsed) = parsed_file {
        type_annotation_refactor::add_type_annotation_refactor_actions(
            snapshot,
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
    }

    // 2c. Refactor (inline): Inline local `val` variable (SPEC-0392 §861 & §930).
    if allow_inline && let Some(parsed) = parsed_file {
        if let Some(typed) = snapshot.typed() {
            batch_930_inline_local::add_inline_local_actions(
                typed,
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
        }
        inline_variable_refactor::add_inline_variable_refactor_actions(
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
    }

    // 2d. Refactor (extract): Soundness-hardened extract local `val` variable (SPEC-0392 §932).
    if allow_extract
        && let Some(typed) = snapshot.typed()
        && let Some(parsed) = parsed_file
    {
        batch_932_extract_local::add_extract_local_actions(
            typed,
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

/// §930–932 共用析构守卫：仅当能静态证明类型不持有（也不传递持有）用户 `deinit` 或编译器资源时
/// 返回 `false`；对于持有 `deinit`、资源句柄或无法证明的类型（`None`）统一保守返回 `true`。
pub(super) fn type_may_have_deinit(typed: &CompilationUnitTypes, ty_id: UnitTypeId) -> bool {
    typed.is_resource_type(ty_id) != Some(false)
}
