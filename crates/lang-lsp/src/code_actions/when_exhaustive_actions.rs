//! SPEC-0392 §880 `L0111` 非穷尽 `when` 补全剩余分支 QuickFix（支持普通/带负载/可空枚举、`Boolean` 与 `else`）。

use std::collections::BTreeSet;

use lang_frontend::{
    name_resolution::{
        CompilationUnitNames, Namespace, SourceUnitId, UnitReferenceTarget, UnitSymbolId,
    },
    parser::{Expression, LiteralKind, ParsedFile, WhenCondition, WhenEntry},
    source::{SourceId, Span},
    type_checking::{
        BuiltinType, CompilationUnitTypes, NominalKind, UnitExpressionId, UnitTypeId, UnitTypeKind,
        UnitTypeRefId,
    },
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{build_single_file_edit, ranges_overlap, resolve_nominal_type_spelling};
use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    scope_query::visible_declarations,
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

const NON_EXHAUSTIVE_WHEN_CODE: &str = "L0111";

#[allow(clippy::too_many_arguments)]
pub(super) fn add_non_exhaustive_when_quickfixes(
    snapshot: &UnitAnalysisSnapshot,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    sources: &lang_frontend::source::SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut handled_whens: BTreeSet<(usize, usize)> = BTreeSet::new();

    for diag in snapshot.diagnostics() {
        if diag.code().to_string() != NON_EXHAUSTIVE_WHEN_CODE
            || diag.primary_span().source_id() != source_id
        {
            continue;
        }
        let diag_range = span_range(sources, diag.primary_span())?;
        if !ranges_overlap(diag_range, requested_range) {
            continue;
        }

        let Some((when_span, subject, entries)) =
            parsed
                .ast()
                .expressions()
                .iter()
                .find_map(|(_, node)| match node.payload() {
                    Expression::When {
                        keyword_span,
                        subject,
                        entries,
                    } if *keyword_span == diag.primary_span() => {
                        Some((node.span(), *subject, entries.as_slice()))
                    }
                    _ => None,
                })
        else {
            continue;
        };
        if !handled_whens.insert((when_span.start(), when_span.end())) {
            continue;
        }
        if entries.iter().any(|e| e.else_span.is_some()) {
            continue;
        }
        if super::batch_928_when_branches::is_error_shadowed_at(parsed, text, when_span) {
            continue;
        }
        let Some(rbrace_offset) = find_closing_brace(text, when_span) else {
            continue;
        };

        let subject_ty =
            subject.and_then(|s| typed.expression_type(UnitExpressionId::new(source_unit, s)));
        let (title, branches) = compute_missing_branches(
            typed,
            names,
            parsed,
            sources,
            source_unit,
            subject_ty,
            entries,
        );
        if branches.is_empty() {
            continue;
        }

        let base_indent = line_indent(text, when_span.start());
        let entry_indent = entries
            .last()
            .map(|e| line_indent(text, e.span.start()))
            .filter(|ind| !ind.is_empty())
            .unwrap_or_else(|| format!("{base_indent}    "));

        let rbrace_line_start = text[..rbrace_offset].rfind('\n').map_or(0, |i| i + 1);
        let (insert_pos, new_text) = if text[rbrace_line_start..rbrace_offset].trim().is_empty() {
            let pos = utf16_position(sources, source_id, rbrace_line_start)?;
            let body = branches
                .iter()
                .map(|b| format!("{entry_indent}{b}"))
                .collect::<Vec<_>>()
                .join(nl);
            (pos, format!("{body}{nl}"))
        } else {
            let pos = utf16_position(sources, source_id, rbrace_offset)?;
            let body = branches
                .iter()
                .map(|b| format!("{entry_indent}{b}"))
                .collect::<Vec<_>>()
                .join(nl);
            (pos, format!("{nl}{body}{nl}{base_indent}"))
        };

        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(Range::new(insert_pos, insert_pos), new_text),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: title.to_owned(),
            kind: Some(CodeActionKind::QUICKFIX),
            is_preferred: Some(true),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }

    Ok(())
}

fn compute_missing_branches(
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    sources: &lang_frontend::source::SourceMap,
    source_unit: SourceUnitId,
    subject_ty: Option<UnitTypeId>,
    entries: &[WhenEntry],
) -> (&'static str, Vec<String>) {
    let Some(subject_ty) = subject_ty else {
        return (
            "Add 'else' branch",
            vec!["else -> error(\"TODO\")".to_owned()],
        );
    };

    let (inner_ty, is_nullable) = match typed.types().get(subject_ty) {
        Some(UnitTypeKind::Nullable(inner)) => (*inner, true),
        _ => (subject_ty, false),
    };
    let root_ty = match typed.types().get(inner_ty) {
        Some(UnitTypeKind::EnumCase { root, .. }) => *root,
        _ => inner_ty,
    };

    let (covered_true, covered_false, covered_null, covered_cases) =
        collect_covered_atoms(typed, names, parsed, source_unit, entries);

    match typed.types().get(root_ty) {
        Some(UnitTypeKind::Builtin(BuiltinType::Boolean)) => {
            let mut branches = Vec::new();
            if !covered_true {
                branches.push("true -> error(\"TODO\")".to_owned());
            }
            if !covered_false {
                branches.push("false -> error(\"TODO\")".to_owned());
            }
            if is_nullable && !covered_null {
                branches.push("null -> error(\"TODO\")".to_owned());
            }
            ("Add remaining branches", branches)
        }
        Some(UnitTypeKind::Nominal { declaration, .. }) => {
            let Some(nominal) = typed
                .signatures()
                .declaration(*declaration)
                .and_then(|s| s.nominal())
                .filter(|n| n.kind() == NominalKind::EnumClass)
            else {
                return (
                    "Add 'else' branch",
                    vec!["else -> error(\"TODO\")".to_owned()],
                );
            };
            let visible_types = visible_declarations(names, Some(parsed), sources, source_unit)
                .into_iter()
                .filter(|(_, d)| d.namespace() == Namespace::Type)
                .map(|(name, d)| (name, d.id()))
                .collect::<Vec<_>>();
            // 枚举在当前文件不可见时写不出 case，只能给 `else`。
            let Some(enum_spelling) =
                resolve_nominal_type_spelling(*declaration, names, source_unit, &visible_types)
            else {
                return (
                    "Add 'else' branch",
                    vec!["else -> error(\"TODO\")".to_owned()],
                );
            };
            let mut branches = Vec::new();
            for case in nominal.enum_cases() {
                if covered_cases.contains(&case.type_symbol()) {
                    continue;
                }
                if case.payloads().is_empty() {
                    branches.push(format!(
                        "{enum_spelling}.{} -> error(\"TODO\")",
                        case.name()
                    ));
                } else {
                    branches.push(format!(
                        "is {enum_spelling}.{} -> error(\"TODO\")",
                        case.name()
                    ));
                }
            }
            if is_nullable && !covered_null {
                branches.push("null -> error(\"TODO\")".to_owned());
            }
            ("Add remaining branches", branches)
        }
        _ => (
            "Add 'else' branch",
            vec!["else -> error(\"TODO\")".to_owned()],
        ),
    }
}

fn collect_covered_atoms(
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    entries: &[WhenEntry],
) -> (bool, bool, bool, BTreeSet<UnitSymbolId>) {
    let mut covered_true = false;
    let mut covered_false = false;
    let mut covered_null = false;
    let mut covered_cases = BTreeSet::new();

    for entry in entries {
        for cond in &entry.conditions {
            match cond {
                WhenCondition::TypeTest {
                    negated: false,
                    type_ref,
                    ..
                } => {
                    let key = UnitTypeRefId::new(source_unit, *type_ref);
                    if let Some(ty) = typed
                        .type_ref_type(key)
                        .or_else(|| typed.signatures().type_ref_type(key))
                        && let Some(UnitTypeKind::EnumCase { case, .. }) = typed.types().get(ty)
                    {
                        covered_cases.insert(*case);
                    }
                }
                WhenCondition::Expression(expr_id) => {
                    let mut cur = *expr_id;
                    while let Ok(node) = parsed.ast().expressions().get(cur) {
                        match node.payload() {
                            Expression::Group { expression } => cur = *expression,
                            Expression::Literal(LiteralKind::Boolean(true)) => {
                                covered_true = true;
                                break;
                            }
                            Expression::Literal(LiteralKind::Boolean(false)) => {
                                covered_false = true;
                                break;
                            }
                            Expression::Literal(LiteralKind::Null) => {
                                covered_null = true;
                                break;
                            }
                            Expression::Name => {
                                record_enum_case_ref(
                                    typed,
                                    names,
                                    source_unit,
                                    node.span(),
                                    &mut covered_cases,
                                );
                                break;
                            }
                            Expression::Member { name_span, .. } => {
                                record_enum_case_ref(
                                    typed,
                                    names,
                                    source_unit,
                                    *name_span,
                                    &mut covered_cases,
                                );
                                break;
                            }
                            _ => break,
                        }
                    }
                }
                _ => {}
            }
        }
    }

    (covered_true, covered_false, covered_null, covered_cases)
}

fn record_enum_case_ref(
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    source_unit: SourceUnitId,
    span: Span,
    cases: &mut BTreeSet<UnitSymbolId>,
) {
    let Some(UnitReferenceTarget::Symbol(sym)) = names
        .references()
        .iter()
        .find(|r| r.source_unit() == source_unit && r.span() == span)
        .map(|r| r.target())
    else {
        return;
    };
    for sig in typed.signatures().declarations() {
        if let Some(nominal) = sig.nominal() {
            for case in nominal.enum_cases() {
                if case.value_symbol() == *sym {
                    cases.insert(case.type_symbol());
                }
            }
        }
    }
}

fn find_closing_brace(text: &str, when_span: Span) -> Option<usize> {
    let slice = text.get(when_span.start()..when_span.end())?;
    let rel = slice.rfind('}')?;
    Some(when_span.start() + rel)
}

fn line_indent(text: &str, offset: usize) -> String {
    let clamped = offset.min(text.len());
    let line_start = text[..clamped].rfind('\n').map_or(0, |i| i + 1);
    text[line_start..clamped]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}
