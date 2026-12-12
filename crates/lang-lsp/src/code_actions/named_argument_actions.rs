//! SPEC-0392 §886：`L0120`（无效具名实参 / 重复具名实参 / 具名后位置实参）QuickFix。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{CompilationUnitNames, DeclarationVisibility, Namespace, SourceUnitId},
    parser::{CallArgument, Expression, ParsedFile},
    source::{SourceId, SourceMap, Span},
    type_checking::{CompilationUnitTypes, UnitExpressionId, UnitTypeKind},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    scope_query::visible_declarations,
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

use super::{build_single_file_edit, ranges_overlap};

const INVALID_NAMED_ARGUMENT_CODE: &str = "L0120";
const MAX_SUGGESTIONS: usize = 3;

/// 针对 `L0120` 提供拼写修正、重复具名改名与具名后位置实参补名 QuickFix。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_invalid_named_argument_l0120_quickfixes(
    snapshot: &UnitAnalysisSnapshot,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let mut handled: BTreeSet<(usize, usize)> = BTreeSet::new();

    for diag in snapshot.diagnostics() {
        if diag.code().to_string() != INVALID_NAMED_ARGUMENT_CODE
            || diag.primary_span().source_id() != source_id
        {
            continue;
        }
        let primary = diag.primary_span();
        let diag_range = span_range(sources, primary)?;
        if !ranges_overlap(diag_range, requested_range) {
            continue;
        }
        if !handled.insert((primary.start(), primary.end())) {
            continue;
        }

        let Some((callee, arguments, arg_idx)) = find_call_and_argument(parsed, primary) else {
            continue;
        };
        let candidates = resolve_callee_parameter_lists(
            snapshot,
            typed,
            names,
            parsed,
            sources,
            source_unit,
            text,
            callee,
        );
        let Some(params) = select_parameter_list(&candidates, arguments, arg_idx, text) else {
            continue;
        };
        let unbound = collect_unbound_parameters(&params, arguments, arg_idx, text);
        if unbound.is_empty() {
            continue;
        }

        let offending = &arguments[arg_idx];
        if let Some(prefix) = offending.named_prefix {
            let Some(typed_name) = text.get(prefix.name_span.start()..prefix.name_span.end())
            else {
                continue;
            };
            let mut ranked: Vec<(usize, usize, &str)> = unbound
                .iter()
                .map(|&(param_idx, name)| (levenshtein(typed_name, name), param_idx, name))
                .collect();
            ranked.sort_by_key(|&(dist, param_idx, _)| (dist, param_idx));
            ranked.truncate(MAX_SUGGESTIONS);

            let replace_range = span_range(sources, prefix.name_span)?;
            let best_is_unique_match = ranked.len() == 1
                || (ranked[0].0 <= 2 && ranked.get(1).is_none_or(|second| ranked[0].0 < second.0));

            for (rank, &(_, _, param_name)) in ranked.iter().enumerate() {
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(replace_range, param_name.to_owned()),
                    supports_document_changes,
                );
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: format!("Change argument name to '{param_name}'"),
                    kind: Some(CodeActionKind::QUICKFIX),
                    is_preferred: Some(rank == 0 && best_is_unique_match),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
            }
        } else {
            let insert_pos = utf16_position(sources, source_id, offending.span.start())?;
            let unique = unbound.len() == 1;
            for (rank, &(_, param_name)) in unbound.iter().take(MAX_SUGGESTIONS).enumerate() {
                let edit = build_single_file_edit(
                    uri,
                    doc_version,
                    TextEdit::new(
                        Range::new(insert_pos, insert_pos),
                        format!("{param_name} = "),
                    ),
                    supports_document_changes,
                );
                actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                    title: format!("Add argument name '{param_name}'"),
                    kind: Some(CodeActionKind::QUICKFIX),
                    is_preferred: Some(rank == 0 && unique),
                    edit: Some(edit),
                    ..CodeAction::default()
                }));
            }
        }
    }

    Ok(())
}

fn find_call_and_argument(
    parsed: &ParsedFile,
    primary: Span,
) -> Option<(ExpressionId, &[CallArgument], usize)> {
    for (_, node) in parsed.ast().expressions().iter() {
        let Expression::Call {
            callee, arguments, ..
        } = node.payload()
        else {
            continue;
        };
        for (idx, arg) in arguments.iter().enumerate() {
            let matches = arg
                .named_prefix
                .is_some_and(|prefix| prefix.name_span == primary)
                || (arg.named_prefix.is_none() && arg.span == primary);
            if matches {
                return Some((*callee, arguments.as_slice(), idx));
            }
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn resolve_callee_parameter_lists(
    snapshot: &UnitAnalysisSnapshot,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_unit: SourceUnitId,
    text: &str,
    mut callee: ExpressionId,
) -> Vec<Vec<Option<String>>> {
    while let Ok(node) = parsed.ast().expressions().get(callee) {
        if let Expression::Group { expression } = node.payload() {
            callee = *expression;
        } else {
            break;
        }
    }
    let Ok(callee_node) = parsed.ast().expressions().get(callee) else {
        return Vec::new();
    };

    let mut out: Vec<Vec<Option<String>>> = Vec::new();
    let callee_name_span = match callee_node.payload() {
        Expression::Name => Some(callee_node.span()),
        Expression::Member { name_span, .. } | Expression::SuperMember { name_span, .. } => {
            Some(*name_span)
        }
        _ => None,
    };

    // 1. Primary path: resolve via definition index at callee identifier.
    if let Some(name_span) = callee_name_span
        && let Some((_, targets)) = snapshot
            .definitions()
            .entry_at(source_unit, name_span.start())
    {
        for target in targets {
            if let Some(decl) = names
                .index()
                .declarations()
                .iter()
                .find(|d| d.source_unit() == target.source_unit && d.name_span() == target.span)
                && let Some(sig) = typed.signatures().declaration(decl.id())
            {
                if let Some(callable) = sig.callable() {
                    out.push(callable_param_names(callable));
                    for sibling in names.index().declarations() {
                        if sibling.id() == decl.id()
                            || sibling.package() != decl.package()
                            || sibling.name() != decl.name()
                            || sibling.namespace() != Namespace::Value
                        {
                            continue;
                        }
                        let accessible = sibling.source_unit() == source_unit
                            || matches!(
                                sibling.visibility(),
                                DeclarationVisibility::Public | DeclarationVisibility::Internal
                            );
                        if accessible
                            && let Some(sib_callable) = typed
                                .signatures()
                                .declaration(sibling.id())
                                .and_then(|s| s.callable())
                        {
                            out.push(callable_param_names(sib_callable));
                        }
                    }
                } else if let Some(nominal) = sig.nominal() {
                    out.push(
                        nominal
                            .fields()
                            .iter()
                            .map(|f| Some(f.name().to_owned()))
                            .collect(),
                    );
                }
            } else {
                for decl in names.index().declarations() {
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
                        .find(|m| m.name_span() == target.span)
                    {
                        collect_nominal_methods_by_name(
                            typed,
                            nominal,
                            member.name(),
                            decl.source_unit() == source_unit,
                            &mut out,
                        );
                    } else if let Some(member) = nominal
                        .companion_members()
                        .iter()
                        .find(|m| m.name_span() == target.span)
                    {
                        for m in nominal.companion_members() {
                            if m.name() == member.name() {
                                out.push(callable_param_names(m));
                            }
                        }
                    } else if let Some(case) = nominal
                        .enum_cases()
                        .iter()
                        .find(|c| c.name_span() == target.span && !c.payloads().is_empty())
                    {
                        out.push(
                            case.payloads()
                                .iter()
                                .map(|f| Some(f.name().to_owned()))
                                .collect(),
                        );
                    }
                }
            }
        }
    }

    // 2. Fallback for member calls where failed argument mapping omitted `typed.calls()` entries.
    if out.is_empty()
        && let Expression::Member {
            receiver,
            name_span,
            ..
        } = *callee_node.payload()
        && let Some(method_name) = text.get(name_span.start()..name_span.end())
    {
        if let Some(recv_ty) = typed.expression_type(UnitExpressionId::new(source_unit, receiver))
            && let Some(decl_id) = unwrap_nominal_decl_id(typed, recv_ty)
            && let Some(nominal) = typed
                .signatures()
                .declaration(decl_id)
                .and_then(|s| s.nominal())
        {
            let same_unit = names
                .index()
                .declarations()
                .get(decl_id.index())
                .is_some_and(|d| d.source_unit() == source_unit);
            collect_nominal_methods_by_name(typed, nominal, method_name, same_unit, &mut out);
        }

        if out.is_empty()
            && let Ok(recv_node) = parsed.ast().expressions().get(receiver)
            && let Some((_, targets)) = snapshot
                .definitions()
                .entry_at(source_unit, recv_node.span().start())
        {
            for target in targets {
                if let Some(decl) = names.index().declarations().iter().find(|d| {
                    d.source_unit() == target.source_unit
                        && d.name_span() == target.span
                        && d.namespace() == Namespace::Type
                }) && let Some(nominal) = typed
                    .signatures()
                    .declaration(decl.id())
                    .and_then(|s| s.nominal())
                {
                    for m in nominal.companion_members() {
                        if m.name() == method_name {
                            out.push(callable_param_names(m));
                        }
                    }
                    for case in nominal.enum_cases() {
                        if case.name() == method_name && !case.payloads().is_empty() {
                            out.push(
                                case.payloads()
                                    .iter()
                                    .map(|f| Some(f.name().to_owned()))
                                    .collect(),
                            );
                        }
                    }
                }
            }
        }
    }

    // 3. Fallback for bare calls (`foo(...)` / `Box(...)`) resolved via visible declarations.
    if out.is_empty()
        && matches!(callee_node.payload(), Expression::Name)
        && let Some(callee_name) = text.get(callee_node.span().start()..callee_node.span().end())
    {
        for (visible_name, decl) in visible_declarations(names, Some(parsed), sources, source_unit)
        {
            if visible_name != callee_name {
                continue;
            }
            if let Some(sig) = typed.signatures().declaration(decl.id()) {
                if let Some(callable) = sig.callable() {
                    out.push(callable_param_names(callable));
                } else if let Some(nominal) = sig.nominal() {
                    out.push(
                        nominal
                            .fields()
                            .iter()
                            .map(|f| Some(f.name().to_owned()))
                            .collect(),
                    );
                }
            }
        }
    }

    out.sort();
    out.dedup();
    out
}

fn callable_param_names(
    callable: &lang_frontend::type_checking::UnitCallableSignature,
) -> Vec<Option<String>> {
    callable
        .parameters()
        .iter()
        .map(|p| p.name().map(str::to_owned))
        .collect()
}

fn unwrap_nominal_decl_id(
    typed: &CompilationUnitTypes,
    mut ty: lang_frontend::type_checking::UnitTypeId,
) -> Option<lang_frontend::name_resolution::DeclarationId> {
    for _ in 0..8 {
        match typed.types().get(ty)? {
            UnitTypeKind::Nominal { declaration, .. } => return Some(*declaration),
            UnitTypeKind::Nullable(inner)
            | UnitTypeKind::EnumCase { root: inner, .. }
            | UnitTypeKind::StaticSelf(inner) => ty = *inner,
            _ => return None,
        }
    }
    None
}

fn collect_nominal_methods_by_name(
    typed: &CompilationUnitTypes,
    nominal: &lang_frontend::type_checking::UnitNominalSignature,
    method_name: &str,
    same_unit: bool,
    out: &mut Vec<Vec<Option<String>>>,
) {
    for m in nominal.members() {
        if m.name() == method_name
            && (same_unit || m.visibility() != DeclarationVisibility::Private)
        {
            out.push(callable_param_names(m));
        }
    }
    for &iface_ty in nominal.interfaces() {
        if let Some(UnitTypeKind::Nominal { declaration, .. }) = typed.types().get(iface_ty)
            && let Some(iface_nominal) = typed
                .signatures()
                .declaration(*declaration)
                .and_then(|s| s.nominal())
        {
            for m in iface_nominal.members() {
                if m.name() == method_name && m.visibility() != DeclarationVisibility::Private {
                    out.push(callable_param_names(m));
                }
            }
        }
    }
}

fn select_parameter_list(
    candidates: &[Vec<Option<String>>],
    arguments: &[CallArgument],
    arg_idx: usize,
    text: &str,
) -> Option<Vec<Option<String>>> {
    if candidates.is_empty() {
        return None;
    }
    let other_named: Vec<&str> = arguments
        .iter()
        .enumerate()
        .filter(|&(i, _)| i != arg_idx)
        .filter_map(|(_, arg)| arg.named_prefix)
        .filter_map(|p| text.get(p.name_span.start()..p.name_span.end()))
        .collect();

    let compatible = |cand: &Vec<Option<String>>| -> bool {
        other_named
            .iter()
            .all(|name| cand.iter().any(|p| p.as_deref() == Some(*name)))
    };

    let exact_arity: Vec<&Vec<Option<String>>> = candidates
        .iter()
        .filter(|c| c.len() == arguments.len() && compatible(c))
        .collect();
    let pool = if !exact_arity.is_empty() {
        exact_arity
    } else {
        let ge_arity: Vec<&Vec<Option<String>>> = candidates
            .iter()
            .filter(|c| c.len() >= arguments.len() && compatible(c))
            .collect();
        if !ge_arity.is_empty() {
            ge_arity
        } else {
            candidates.iter().filter(|c| compatible(c)).collect()
        }
    };

    let first = pool.first()?;
    if pool.len() == 1 {
        return Some((*first).clone());
    }
    // Only proceed across overloads if every remaining overload yields identical unbound parameter names.
    let first_unbound: Vec<&str> = collect_unbound_parameters(first, arguments, arg_idx, text)
        .into_iter()
        .map(|(_, name)| name)
        .collect();
    if pool.iter().skip(1).all(|other| {
        let other_unbound: Vec<&str> = collect_unbound_parameters(other, arguments, arg_idx, text)
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        other_unbound == first_unbound
    }) {
        Some((*first).clone())
    } else {
        None
    }
}

fn collect_unbound_parameters<'a>(
    params: &'a [Option<String>],
    arguments: &[CallArgument],
    arg_idx: usize,
    text: &str,
) -> Vec<(usize, &'a str)> {
    let mut used = vec![false; params.len()];
    let mut saw_named = false;
    let mut next_pos = 0usize;

    for (i, arg) in arguments.iter().enumerate() {
        if i == arg_idx {
            if arg.named_prefix.is_some() {
                saw_named = true;
            }
            continue;
        }
        if let Some(prefix) = arg.named_prefix {
            saw_named = true;
            if let Some(name) = text.get(prefix.name_span.start()..prefix.name_span.end())
                && let Some(pos) = params.iter().position(|p| p.as_deref() == Some(name))
            {
                used[pos] = true;
            }
        } else if !saw_named {
            while next_pos < used.len() && used[next_pos] {
                next_pos += 1;
            }
            if next_pos < used.len() {
                used[next_pos] = true;
                next_pos += 1;
            }
        }
    }

    params
        .iter()
        .enumerate()
        .filter_map(|(idx, p)| (!used[idx]).then_some(p.as_deref().map(|name| (idx, name)))?)
        .collect()
}

fn levenshtein(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b_chars.len()).collect();
    let mut curr = vec![0usize; b_chars.len() + 1];
    for (i, &ca) in a_chars.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in b_chars.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b_chars.len()]
}
