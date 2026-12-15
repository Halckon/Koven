//! 编译器诊断 QuickFix：`L0111` 补全 `when`、`L0114` 根枚举类型、`L0100` `override`、`L0122`/`L0134` `inout`、`L0146` `package` 与 `L0167` `const val`。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    diagnostic::DiagnosticDetail,
    name_resolution::{CompilationUnitNames, DeclarationId, Namespace, SourceUnitId},
    parser::{
        Expression, Item, NameMarker, ParameterModeMarker, ParsedFile, StringPart, VariableKind,
        VisibilityModifier,
    },
    source::{SourceId, SourceMap, Span},
    type_checking::{CompilationUnitTypes, NominalKind},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{build_single_file_edit, ranges_overlap, resolve_nominal_type_spelling};
use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

const INVALID_OVERRIDE_CODE: &str = "L0100";
const NON_EXHAUSTIVE_WHEN_CODE: &str = "L0111";
const ENUM_CASE_TYPE_POSITION_CODE: &str = "L0114";
const CALL_ARGUMENT_MODE_CODE: &str = "L0122";
const IMMUTABLE_INOUT_PLACE_CODE: &str = "L0134";
const UNSUPPORTED_TOP_LEVEL_RUNTIME_VALUE_CODE: &str = "L0167";

#[allow(clippy::too_many_arguments)]
pub(super) fn add_diagnostic_quickfixes(
    snapshot: &UnitAnalysisSnapshot,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    parsed_files: &[ParsedFile],
    sources: &SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    visible_types: &[(String, DeclarationId)],
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut handled_when: BTreeSet<usize> = BTreeSet::new();
    let mut handled_enum_case_type: BTreeSet<usize> = BTreeSet::new();
    let mut handled_override: BTreeSet<usize> = BTreeSet::new();
    let mut handled_arg_mode: BTreeSet<usize> = BTreeSet::new();
    let mut handled_immutable: BTreeSet<usize> = BTreeSet::new();
    let mut handled_top_const: BTreeSet<usize> = BTreeSet::new();

    for diag in snapshot.diagnostics() {
        if diag.primary_span().source_id() != source_id {
            continue;
        }
        let diag_range = span_range(sources, diag.primary_span())?;
        if !ranges_overlap(diag_range, requested_range) {
            continue;
        }
        match diag.code().to_string().as_str() {
            NON_EXHAUSTIVE_WHEN_CODE if handled_when.insert(diag.primary_span().start()) => {
                add_non_exhaustive_when_fix(
                    diag,
                    typed,
                    names,
                    parsed,
                    sources,
                    source_unit,
                    source_id,
                    text,
                    nl,
                    uri,
                    doc_version,
                    visible_types,
                    supports_document_changes,
                    actions,
                )?;
            }
            ENUM_CASE_TYPE_POSITION_CODE
                if handled_enum_case_type.insert(diag.primary_span().start()) =>
            {
                add_enum_case_type_position_fix(
                    diag,
                    names,
                    sources,
                    source_unit,
                    text,
                    uri,
                    doc_version,
                    visible_types,
                    supports_document_changes,
                    actions,
                )?;
            }
            INVALID_OVERRIDE_CODE if handled_override.insert(diag.primary_span().start()) => {
                add_invalid_override_fix(
                    diag,
                    parsed,
                    sources,
                    source_id,
                    text,
                    uri,
                    doc_version,
                    supports_document_changes,
                    actions,
                )?;
            }
            CALL_ARGUMENT_MODE_CODE if handled_arg_mode.insert(diag.primary_span().start()) => {
                add_call_argument_mode_fix(
                    snapshot,
                    diag,
                    parsed,
                    parsed_files,
                    sources,
                    source_unit,
                    source_id,
                    text,
                    uri,
                    doc_version,
                    supports_document_changes,
                    actions,
                )?;
            }
            IMMUTABLE_INOUT_PLACE_CODE if handled_immutable.insert(diag.primary_span().start()) => {
                add_immutable_place_val_to_var_fix(
                    snapshot,
                    diag,
                    parsed,
                    sources,
                    source_unit,
                    source_id,
                    text,
                    uri,
                    doc_version,
                    supports_document_changes,
                    actions,
                )?;
            }
            UNSUPPORTED_TOP_LEVEL_RUNTIME_VALUE_CODE
                if handled_top_const.insert(diag.primary_span().start()) =>
            {
                add_top_level_const_val_fix(
                    diag,
                    parsed,
                    sources,
                    text,
                    uri,
                    doc_version,
                    supports_document_changes,
                    actions,
                )?;
            }
            _ => {}
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn add_non_exhaustive_when_fix(
    diag: &lang_frontend::diagnostic::Diagnostic,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    nl: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    visible_types: &[(String, DeclarationId)],
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let when_span = diag.primary_span();
    let Some((expr_span, entries)) =
        parsed
            .ast()
            .expressions()
            .iter()
            .find_map(|(_, node)| match node.payload() {
                Expression::When {
                    keyword_span,
                    entries,
                    ..
                } if *keyword_span == when_span => Some((node.span(), entries.as_slice())),
                _ => None,
            })
    else {
        return Ok(());
    };
    if expr_span.end() == 0 || expr_span.end() > text.len() {
        return Ok(());
    }
    let rbrace_byte = expr_span.end() - 1;
    if text.as_bytes()[rbrace_byte] != b'}' {
        return Ok(());
    }

    let mut branches = Vec::new();
    for detail in diag.details() {
        match detail {
            DiagnosticDetail::Label(label) if label.message() == "missing enum case" => {
                if let Some((owner_decl, case)) =
                    find_enum_case_by_name_span(typed, names, label.span())
                {
                    let owner_spelling = resolve_nominal_type_spelling(
                        owner_decl.id(),
                        names,
                        source_unit,
                        visible_types,
                    )
                    .unwrap_or_else(|| owner_decl.name().to_owned());
                    let pattern = if case.payloads().is_empty() {
                        format!("{owner_spelling}.{}", case.name())
                    } else {
                        format!("is {owner_spelling}.{}", case.name())
                    };
                    branches.push(format!("{pattern} -> error(\"TODO\")"));
                }
            }
            DiagnosticDetail::Note(note) => {
                if let Some(rest) = note.as_str().strip_prefix("missing values: ") {
                    for literal in rest.split(", ").map(str::trim).filter(|s| !s.is_empty()) {
                        branches.push(format!("{literal} -> error(\"TODO\")"));
                    }
                }
            }
            _ => {}
        }
    }

    let title = if branches.is_empty() {
        branches.push("else -> error(\"TODO\")".to_owned());
        "Add 'else' branch"
    } else {
        "Add missing 'when' branches"
    };

    let when_line_indent = line_leading_whitespace(text, when_span.start());
    let entry_indent = entries
        .last()
        .map(|entry| line_leading_whitespace(text, entry.span.start()).to_owned())
        .filter(|indent| !indent.is_empty() || !when_line_indent.is_empty())
        .unwrap_or_else(|| format!("{when_line_indent}    "));

    let rbrace_line_start = text[..rbrace_byte].rfind('\n').map_or(0, |i| i + 1);
    let formatted_lines: Vec<String> = branches
        .into_iter()
        .map(|b| format!("{entry_indent}{b}"))
        .collect();
    let (insert_byte, new_text) = if text[rbrace_line_start..rbrace_byte].trim().is_empty() {
        (
            rbrace_line_start,
            format!("{}{nl}", formatted_lines.join(nl)),
        )
    } else {
        (
            rbrace_byte,
            format!("{nl}{}{nl}{when_line_indent}", formatted_lines.join(nl)),
        )
    };
    let pos = utf16_position(sources, source_id, insert_byte)?;
    let edit = build_single_file_edit(
        uri,
        doc_version,
        TextEdit::new(Range::new(pos, pos), new_text),
        supports_document_changes,
    );
    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
        title: title.to_owned(),
        kind: Some(CodeActionKind::QUICKFIX),
        is_preferred: Some(true),
        edit: Some(edit),
        ..CodeAction::default()
    }));
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn add_invalid_override_fix(
    diag: &lang_frontend::diagnostic::Diagnostic,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let primary = diag.primary_span();
    let items = parsed.ast().items();

    for (_, node) in items.iter() {
        let Item::Classifier(classifier) = node.payload() else {
            continue;
        };
        let Some(body) = &classifier.body else {
            continue;
        };
        let owner_name_span = match classifier.name {
            NameMarker::Present(span) => Some(span),
            _ => None,
        };
        for &member_id in &body.members {
            let Ok(member_node) = items.get(member_id) else {
                continue;
            };
            let (modifiers, func_node) = match member_node.payload() {
                Item::Modified {
                    modifiers,
                    declaration,
                } => {
                    let Ok(inner) = items.get(*declaration) else {
                        continue;
                    };
                    (*modifiers, inner)
                }
                Item::Function { .. } => (Default::default(), member_node),
                _ => continue,
            };
            let Item::Function {
                name: NameMarker::Present(name_span),
                ..
            } = func_node.payload()
            else {
                continue;
            };

            // Case 1: Missing `override` modifier (`primary` is member name).
            if modifiers.override_span.is_none() && *name_span == primary {
                let non_public = matches!(
                    modifiers.visibility,
                    Some(VisibilityModifier::Private(_) | VisibilityModifier::Internal(_))
                );
                if non_public {
                    return Ok(());
                }
                let insert_byte = modifiers
                    .receiver_mode
                    .map_or(func_node.span().start(), |m| mode_marker_span(m).start());
                let pos = utf16_position(sources, source_id, insert_byte)?;
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(Range::new(pos, pos), "override ".to_owned()),
                    supports_document_changes,
                );
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: "Add 'override' modifier".to_owned(),
                    kind: Some(CodeActionKind::QUICKFIX),
                    is_preferred: Some(true),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
                return Ok(());
            }

            // Case 2: Redundant `override` modifier (`primary` is `override_span` and label points to owner).
            if modifiers.override_span == Some(primary) {
                let has_no_target = owner_name_span.is_some_and(|owner_span| {
                    diag.details().iter().any(
                        |d| matches!(d, DiagnosticDetail::Label(lbl) if lbl.span() == owner_span),
                    )
                });
                if !has_no_target {
                    return Ok(());
                }
                let del_end = if text.as_bytes().get(primary.end()) == Some(&b' ') {
                    primary.end() + 1
                } else {
                    primary.end()
                };
                let start_pos = utf16_position(sources, source_id, primary.start())?;
                let end_pos = utf16_position(sources, source_id, del_end)?;
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(Range::new(start_pos, end_pos), String::new()),
                    supports_document_changes,
                );
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: "Remove 'override' modifier".to_owned(),
                    kind: Some(CodeActionKind::QUICKFIX),
                    is_preferred: Some(true),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
                return Ok(());
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn add_call_argument_mode_fix(
    snapshot: &UnitAnalysisSnapshot,
    diag: &lang_frontend::diagnostic::Diagnostic,
    parsed: &ParsedFile,
    parsed_files: &[ParsedFile],
    sources: &SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let primary = diag.primary_span();
    let exprs = parsed.ast().expressions();

    let found_arg = exprs.iter().find_map(|(_, node)| {
        let Expression::Call { arguments, .. } = node.payload() else {
            return None;
        };
        arguments.iter().copied().find(|arg| {
            arg.span == primary
                || arg
                    .mode_marker
                    .is_some_and(|m| mode_marker_span(m) == primary)
                || exprs
                    .get(arg.value)
                    .ok()
                    .is_some_and(|val_node| val_node.span() == primary)
        })
    });
    let Some(arg) = found_arg else {
        return Ok(());
    };
    let Ok(value_node) = exprs.get(arg.value) else {
        return Ok(());
    };

    // Case A: Missing `&` for an `inout` parameter.
    if arg.mode_marker.is_none() {
        let pos = utf16_position(sources, source_id, value_node.span().start())?;
        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(Range::new(pos, pos), "&".to_owned()),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: "Add '&' for 'inout' argument".to_owned(),
            kind: Some(CodeActionKind::QUICKFIX),
            is_preferred: Some(true),
            edit: Some(edit),
            ..CodeAction::default()
        }));
        return Ok(());
    }

    // Case B: Call argument has `&`. Distinguish unexpected `&` vs immutable `val` passed to `inout`.
    let Some(ParameterModeMarker::Inout(amp_span)) = arg.mode_marker else {
        return Ok(());
    };
    let param_label_span = diag.details().iter().find_map(|d| match d {
        DiagnosticDetail::Label(lbl) => Some(lbl.span()),
        _ => None,
    });
    let Some(param_is_inout) =
        param_label_span.and_then(|span| parameter_is_inout_in_ast(parsed_files, span))
    else {
        return Ok(());
    };

    if !param_is_inout {
        let start_pos = utf16_position(sources, source_id, amp_span.start())?;
        let end_pos = utf16_position(sources, source_id, amp_span.end())?;
        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(Range::new(start_pos, end_pos), String::new()),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: "Remove unexpected '&'".to_owned(),
            kind: Some(CodeActionKind::QUICKFIX),
            is_preferred: Some(true),
            edit: Some(edit),
            ..CodeAction::default()
        }));
        return Ok(());
    }

    // Parameter expects `inout`, so `&expr` failed because `expr` is immutable.
    // Offer `Change 'val' to 'var'` if `expr` refers to a local `val` variable in this file.
    if matches!(value_node.payload(), Expression::Name) {
        offer_val_to_var_fix(
            snapshot,
            parsed,
            sources,
            source_unit,
            source_id,
            text,
            uri,
            doc_version,
            value_node.span(),
            supports_document_changes,
            actions,
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn add_immutable_place_val_to_var_fix(
    snapshot: &UnitAnalysisSnapshot,
    diag: &lang_frontend::diagnostic::Diagnostic,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let primary = diag.primary_span();
    let exprs = parsed.ast().expressions();

    // Locate the root `Expression::Name` span for `&name`, `name = ...`, or bare `name`.
    let name_span = exprs.iter().find_map(|(_, node)| match node.payload() {
        Expression::Call { arguments, .. } => arguments.iter().find_map(|arg| {
            let matches = arg.span == primary
                || arg
                    .mode_marker
                    .is_some_and(|m| mode_marker_span(m) == primary)
                || exprs
                    .get(arg.value)
                    .ok()
                    .is_some_and(|v| v.span() == primary);
            matches.then(|| root_name_span(parsed, arg.value)).flatten()
        }),
        Expression::Assignment { target, .. }
            if node.span() == primary
                || exprs.get(*target).ok().is_some_and(|t| t.span() == primary) =>
        {
            root_name_span(parsed, *target)
        }
        Expression::Name if node.span() == primary => Some(node.span()),
        _ => None,
    });
    if let Some(span) = name_span {
        offer_val_to_var_fix(
            snapshot,
            parsed,
            sources,
            source_unit,
            source_id,
            text,
            uri,
            doc_version,
            span,
            supports_document_changes,
            actions,
        )?;
    }
    Ok(())
}

fn root_name_span(parsed: &ParsedFile, mut id: lang_frontend::ast::ExpressionId) -> Option<Span> {
    let exprs = parsed.ast().expressions();
    for _ in 0..8 {
        let node = exprs.get(id).ok()?;
        match node.payload() {
            Expression::Name => return Some(node.span()),
            Expression::Group { expression } => id = *expression,
            _ => return None,
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn offer_val_to_var_fix(
    snapshot: &UnitAnalysisSnapshot,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    name_span: Span,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    if let Some((_, targets)) = snapshot
        .definitions()
        .entry_at(source_unit, name_span.start())
        && let [target] = targets
        && target.source_unit == source_unit
        && target.span.source_id() == source_id
    {
        for (_, item_node) in parsed.ast().items().iter() {
            if let Item::Variable {
                kind: VariableKind::Val,
                name: NameMarker::Present(var_name),
                ..
            } = item_node.payload()
                && *var_name == target.span
            {
                let kw_start = item_node.span().start();
                if text.get(kw_start..kw_start + 3) == Some("val") {
                    let start_pos = utf16_position(sources, source_id, kw_start)?;
                    let end_pos = utf16_position(sources, source_id, kw_start + 3)?;
                    let edit = build_single_file_edit(
                        uri,
                        doc_version,
                        TextEdit::new(Range::new(start_pos, end_pos), "var".to_owned()),
                        supports_document_changes,
                    );
                    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                        title: "Change 'val' to 'var'".to_owned(),
                        kind: Some(CodeActionKind::QUICKFIX),
                        is_preferred: Some(true),
                        edit: Some(edit),
                        ..CodeAction::default()
                    }));
                    return Ok(());
                }
            }
        }
    }
    Ok(())
}

fn find_enum_case_by_name_span<'a>(
    typed: &'a CompilationUnitTypes,
    names: &'a CompilationUnitNames,
    case_name_span: Span,
) -> Option<(
    &'a lang_frontend::name_resolution::UnitDeclaration,
    &'a lang_frontend::type_checking::UnitEnumCaseSignature,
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
        if nominal.kind() != NominalKind::EnumClass {
            continue;
        }
        if let Some(case) = nominal
            .enum_cases()
            .iter()
            .find(|c| c.name_span() == case_name_span)
        {
            return Some((decl, case));
        }
    }
    None
}

fn parameter_is_inout_in_ast(parsed_files: &[ParsedFile], param_span: Span) -> Option<bool> {
    let parsed = parsed_files
        .iter()
        .find(|p| p.source_id() == param_span.source_id())?;
    for (_, node) in parsed.ast().items().iter() {
        if let Item::Function { parameters, .. } = node.payload() {
            for param in parameters {
                let matches_span = param.span == param_span
                    || matches!(param.name, NameMarker::Present(s) if s == param_span);
                if matches_span {
                    return Some(matches!(
                        param.mode_marker,
                        Some(ParameterModeMarker::Inout(_))
                    ));
                }
            }
        }
    }
    None
}

const fn mode_marker_span(marker: ParameterModeMarker) -> Span {
    match marker {
        ParameterModeMarker::Own(span)
        | ParameterModeMarker::Borrow(span)
        | ParameterModeMarker::Inout(span) => span,
    }
}

#[allow(clippy::too_many_arguments)]
fn add_top_level_const_val_fix(
    diag: &lang_frontend::diagnostic::Diagnostic,
    parsed: &ParsedFile,
    sources: &SourceMap,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let primary = diag.primary_span();
    if !matches!(
        text.get(primary.start()..primary.end()),
        Some("val" | "var")
    ) {
        return Ok(());
    }
    let items = parsed.ast().items();
    for &root_id in parsed.roots() {
        let Ok(root_node) = items.get(root_id) else {
            continue;
        };
        let var_node = match root_node.payload() {
            Item::Modified { declaration, .. } => match items.get(*declaration) {
                Ok(inner) => inner,
                Err(_) => continue,
            },
            _ => root_node,
        };
        let Item::Variable { initializer, .. } = *var_node.payload() else {
            continue;
        };
        if !(var_node.span().start() <= primary.start() && primary.end() <= var_node.span().end()) {
            continue;
        }
        if !is_const_eligible_expr(parsed, text, initializer) {
            return Ok(());
        }
        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(span_range(sources, primary)?, "const val".to_owned()),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: "Change to 'const val'".to_owned(),
            kind: Some(CodeActionKind::QUICKFIX),
            is_preferred: Some(true),
            edit: Some(edit),
            ..CodeAction::default()
        }));
        return Ok(());
    }
    Ok(())
}

fn is_const_eligible_expr(parsed: &ParsedFile, text: &str, expr_id: ExpressionId) -> bool {
    let Ok(node) = parsed.ast().expressions().get(expr_id) else {
        return false;
    };
    match node.payload() {
        Expression::Literal(_) => text.get(node.span().start()..node.span().end()) != Some("null"),
        Expression::String { parts } => !parts
            .iter()
            .any(|p| matches!(p, StringPart::Interpolation { .. } | StringPart::Error(_))),
        Expression::Group { expression } => is_const_eligible_expr(parsed, text, *expression),
        Expression::Prefix { operand, .. } => is_const_eligible_expr(parsed, text, *operand),
        Expression::Binary { left, right, .. } => {
            is_const_eligible_expr(parsed, text, *left)
                && is_const_eligible_expr(parsed, text, *right)
        }
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn add_enum_case_type_position_fix(
    diag: &lang_frontend::diagnostic::Diagnostic,
    names: &CompilationUnitNames,
    sources: &SourceMap,
    source_unit: SourceUnitId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    visible_types: &[(String, DeclarationId)],
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let primary = diag.primary_span();
    let Some(raw) = text.get(primary.start()..primary.end()) else {
        return Ok(());
    };
    let Some(root_span) = diag.details().iter().find_map(|detail| match detail {
        DiagnosticDetail::Label(label) if label.message() == "root enum declared here" => {
            Some(label.span())
        }
        _ => None,
    }) else {
        return Ok(());
    };
    let Some(root_decl) = names
        .index()
        .declarations()
        .iter()
        .find(|decl| decl.namespace() == Namespace::Type && decl.name_span() == root_span)
    else {
        return Ok(());
    };
    let root_name =
        resolve_nominal_type_spelling(root_decl.id(), names, source_unit, visible_types)
            .unwrap_or_else(|| root_decl.name().to_owned());
    let suffix = if let Some(lt_idx) = raw.find('<') {
        &raw[lt_idx..]
    } else if raw.ends_with('?') {
        "?"
    } else {
        ""
    };
    let replacement = format!("{root_name}{suffix}");
    if replacement == raw {
        return Ok(());
    }
    let edit = build_single_file_edit(
        uri,
        doc_version,
        TextEdit::new(span_range(sources, primary)?, replacement.clone()),
        supports_document_changes,
    );
    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
        title: format!("Replace with root enum type '{replacement}'"),
        kind: Some(CodeActionKind::QUICKFIX),
        is_preferred: Some(true),
        edit: Some(edit),
        ..CodeAction::default()
    }));
    Ok(())
}

fn line_leading_whitespace(text: &str, byte_offset: usize) -> &str {
    let clamped = byte_offset.min(text.len());
    let line_start = text[..clamped].rfind('\n').map_or(0, |i| i + 1);
    let line = &text[line_start..];
    let ws_len = line
        .bytes()
        .take_while(|b| matches!(b, b' ' | b'\t'))
        .count();
    &line[..ws_len]
}
