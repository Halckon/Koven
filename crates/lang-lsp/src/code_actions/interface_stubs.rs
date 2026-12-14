//! `L0101` 缺失抽象接口成员 QuickFix（独立拆分以保持 `code_actions.rs` 精简）。

use std::collections::{BTreeMap, BTreeSet};

use lang_frontend::{
    name_resolution::{CompilationUnitNames, DeclarationId, Namespace, SourceUnitId, UnitSymbolId},
    parser::{Item, ParsedFile},
    source::SourceId,
    type_checking::{
        BorrowReturnOrigin, CallableResultSource, CompilationUnitTypes, ParameterMode, UnitTypeId,
        UnitTypeKind, UnitTypeParameterBound,
    },
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::{
    CONFLICTING_INTERFACE_DEFAULT_CODE, MISSING_INTERFACE_MEMBER_CODE, build_single_file_edit,
    format_type_in_scope, ranges_overlap, symbol_name_in_unit,
};
use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn add_missing_interface_member_actions(
    snapshot: &UnitAnalysisSnapshot,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    parsed_files: &[ParsedFile],
    sources: &lang_frontend::source::SourceMap,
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
    let mut handled_decls: BTreeSet<DeclarationId> = BTreeSet::new();
    let graph = names.index().source_units()[source_unit.index()]
        .project_name()
        .is_some();
    'diagnostic: for diag in snapshot.diagnostics() {
        let diag_code = diag.code().to_string();
        if (diag_code != MISSING_INTERFACE_MEMBER_CODE
            && diag_code != CONFLICTING_INTERFACE_DEFAULT_CODE)
            || diag.primary_span().source_id() != source_id
        {
            continue;
        }
        let diag_range = span_range(sources, diag.primary_span())?;
        if !ranges_overlap(diag_range, requested_range) {
            continue;
        }
        let Some(decl) = names.index().declarations().iter().find(|d| {
            d.source_unit() == source_unit
                && d.namespace() == Namespace::Type
                && d.name_span() == diag.primary_span()
        }) else {
            continue;
        };
        if !handled_decls.insert(decl.id()) {
            continue;
        }
        let Some(nominal) = typed
            .signatures()
            .declaration(decl.id())
            .and_then(|s| s.nominal())
        else {
            continue;
        };
        let existing_methods: Vec<(String, crate::signature_help::CallableSignatureKey)> = nominal
            .members()
            .iter()
            .map(|m| {
                (
                    m.name().to_owned(),
                    crate::signature_help::callable_signature_key(m, typed, names, &[]),
                )
            })
            .collect();
        let delegated_targets: Vec<_> = typed
            .signatures()
            .delegations()
            .iter()
            .filter(|plan| plan.owner() == decl.id())
            .flat_map(|plan| plan.forwarders().iter().map(|f| f.requirement()))
            .collect();
        let owner_tp_names: BTreeSet<String> = nominal
            .type_parameters()
            .iter()
            .filter_map(|&tp| symbol_name_in_unit(names, tp))
            .collect();

        // Pre-collect all interface method declarations (both default and abstract) across all
        // implemented interfaces so sub-interface overrides and abstract redeclarations shadow
        // super-interface defaults when resolving effective default counts.
        type MethodSigKey = (String, crate::signature_help::CallableSignatureKey);
        let mut interface_declarations: Vec<(MethodSigKey, Vec<(DeclarationId, bool)>)> =
            Vec::new();
        for &iface_ty in nominal.interfaces() {
            let Some(UnitTypeKind::Nominal {
                declaration: iface_id,
                arguments: iface_args,
            }) = typed.types().get(iface_ty)
            else {
                continue;
            };
            let Some(iface_nominal) = typed
                .signatures()
                .declaration(*iface_id)
                .and_then(|s| s.nominal())
            else {
                continue;
            };
            let substitutions: BTreeMap<UnitSymbolId, UnitTypeId> = iface_nominal
                .type_parameters()
                .iter()
                .copied()
                .zip(iface_args.iter().copied())
                .collect();
            let subst_slice = [substitutions];
            for member in iface_nominal.members() {
                let is_abstract = crate::scope_query::is_abstract_interface_method(
                    parsed_files,
                    member.name_span(),
                );
                let sig_key = (
                    member.name().to_owned(),
                    crate::signature_help::callable_signature_key(
                        member,
                        typed,
                        names,
                        &subst_slice,
                    ),
                );
                if let Some((_, providers)) = interface_declarations
                    .iter_mut()
                    .find(|(k, _)| *k == sig_key)
                {
                    if let Some((_, prev_abs)) =
                        providers.iter_mut().find(|(id, _)| *id == *iface_id)
                    {
                        *prev_abs &= is_abstract;
                    } else {
                        providers.push((*iface_id, is_abstract));
                    }
                } else {
                    interface_declarations.push((sig_key, vec![(*iface_id, is_abstract)]));
                }
            }
        }
        let default_method_counts: Vec<(
            (String, crate::signature_help::CallableSignatureKey),
            usize,
        )> = interface_declarations
            .into_iter()
            .map(|(sig_key, providers)| {
                let effective_defaults = providers
                    .iter()
                    .filter(|&&(prov, _)| {
                        !providers.iter().any(|&(other, _)| {
                            other != prov
                                && typed
                                    .signatures()
                                    .declaration(other)
                                    .and_then(|s| s.nominal())
                                    .is_some_and(|other_nom| {
                                        other_nom.interfaces().iter().any(|&ty| {
                                            matches!(
                                                typed.types().get(ty),
                                                Some(UnitTypeKind::Nominal { declaration, .. })
                                                    if *declaration == prov
                                            )
                                        })
                                    })
                        })
                    })
                    .filter(|&&(_, is_abstract)| !is_abstract)
                    .count();
                (sig_key, effective_defaults)
            })
            .collect();

        let mut stubs = Vec::new();
        let mut seen_sigs: Vec<(String, crate::signature_help::CallableSignatureKey)> = Vec::new();
        for &iface_ty in nominal.interfaces() {
            let Some(UnitTypeKind::Nominal {
                declaration: iface_id,
                arguments: iface_args,
            }) = typed.types().get(iface_ty)
            else {
                continue;
            };
            let Some(iface_nominal) = typed
                .signatures()
                .declaration(*iface_id)
                .and_then(|s| s.nominal())
            else {
                continue;
            };
            let substitutions: BTreeMap<UnitSymbolId, UnitTypeId> = iface_nominal
                .type_parameters()
                .iter()
                .copied()
                .zip(iface_args.iter().copied())
                .collect();
            let subst_slice = [substitutions.clone()];
            for member in iface_nominal.members() {
                if delegated_targets.contains(&member.target()) {
                    continue;
                }
                let sig_key = (
                    member.name().to_owned(),
                    crate::signature_help::callable_signature_key(
                        member,
                        typed,
                        names,
                        &subst_slice,
                    ),
                );
                let default_count = default_method_counts
                    .iter()
                    .find_map(|(k, count)| (*k == sig_key).then_some(*count))
                    .unwrap_or(0);
                let needs_override = crate::scope_query::is_abstract_interface_method(
                    parsed_files,
                    member.name_span(),
                ) || default_count > 1;
                if existing_methods.contains(&sig_key)
                    || default_count == 1
                    || !needs_override
                    || seen_sigs.contains(&sig_key)
                {
                    continue;
                }
                seen_sigs.push(sig_key);
                let mut occupied = owner_tp_names.clone();
                let mut renamed_tps: BTreeMap<UnitSymbolId, String> = BTreeMap::new();
                for &tp_sym in member.type_parameters() {
                    let orig = symbol_name_in_unit(names, tp_sym).unwrap_or_else(|| "T".to_owned());
                    if occupied.contains(&orig) {
                        let mut n = 1usize;
                        let fresh = loop {
                            let cand = format!("{orig}{n}");
                            if !occupied.contains(&cand) {
                                break cand;
                            }
                            n += 1;
                        };
                        occupied.insert(fresh.clone());
                        renamed_tps.insert(tp_sym, fresh);
                    } else {
                        occupied.insert(orig);
                    }
                }
                let renamed_opt = (!renamed_tps.is_empty()).then_some(&renamed_tps);
                let mut complete_signature = true;
                let mut spell_type = |ty| {
                    let spelling = format_type_in_scope(
                        ty,
                        typed,
                        names,
                        source_unit,
                        visible_types,
                        Some(&substitutions),
                        renamed_opt,
                        true,
                        0,
                    );
                    complete_signature &= spelling.is_some();
                    spelling
                };
                let mut params = Vec::with_capacity(member.parameters().len());
                for p in member.parameters() {
                    let pname = p.name().unwrap_or("_");
                    let pty = spell_type(p.ty()).unwrap_or_else(|| "Any".to_owned());
                    let mode_prefix = match p.mode() {
                        ParameterMode::Value => "own ",
                        ParameterMode::Borrow => "",
                        ParameterMode::Inout => "inout ",
                    };
                    params.push(format!("{mode_prefix}{pname}: {pty}"));
                }
                let ret = spell_type(member.return_type()).unwrap_or_else(|| "Unit".to_owned());
                let receiver_prefix = match member.receiver().map(|r| r.mode()) {
                    Some(ParameterMode::Value) => "own ",
                    Some(ParameterMode::Inout) => "inout ",
                    Some(ParameterMode::Borrow) | None => "",
                };
                let type_param_prefix = if member.type_parameters().is_empty() {
                    String::new()
                } else {
                    let tp_names: Vec<String> = member
                        .type_parameters()
                        .iter()
                        .map(|&tp_sym| {
                            let tp_name = renamed_tps
                                .get(&tp_sym)
                                .cloned()
                                .or_else(|| symbol_name_in_unit(names, tp_sym))
                                .unwrap_or_else(|| "T".to_owned());
                            match typed.signatures().type_parameter(tp_sym).map(|d| d.bound()) {
                                Some(UnitTypeParameterBound::Interface(b)) => spell_type(b)
                                    .map_or_else(
                                        || tp_name.clone(),
                                        |s| format!("{tp_name} : {s}"),
                                    ),
                                Some(UnitTypeParameterBound::Capability(c)) => {
                                    format!("{tp_name} : {c:?}")
                                }
                                _ => tp_name,
                            }
                        })
                        .collect();
                    format!("<{}> ", tp_names.join(", "))
                };
                // A graph edit must be able to name every type in the contract, including bounds.
                if graph && !complete_signature {
                    continue 'diagnostic;
                }
                let ret_clause = match member.result_source() {
                    CallableResultSource::Borrow(contract) => {
                        let origin = match contract.origin() {
                            BorrowReturnOrigin::Receiver => "this".to_owned(),
                            BorrowReturnOrigin::Parameter(idx) => member
                                .parameters()
                                .get(idx)
                                .and_then(|p| p.name())
                                .unwrap_or("_")
                                .to_owned(),
                        };
                        format!("borrow {ret} from {origin}")
                    }
                    CallableResultSource::Carrier(contract) if contract.from_span().is_some() => {
                        let origin = match contract.origin() {
                            BorrowReturnOrigin::Receiver => "this".to_owned(),
                            BorrowReturnOrigin::Parameter(idx) => member
                                .parameters()
                                .get(idx)
                                .and_then(|p| p.name())
                                .unwrap_or("_")
                                .to_owned(),
                        };
                        format!("{ret} from {origin}")
                    }
                    _ => ret,
                };
                stubs.push(format!(
                    "    public override {receiver_prefix}fun {type_param_prefix}{}({}): {ret_clause} {{ error(\"TODO\") }}",
                    member.name(),
                    params.join(", ")
                ));
            }
        }
        if stubs.is_empty() {
            continue;
        }

        let Ok(root_node) = parsed.ast().items().get(decl.root()) else {
            continue;
        };
        let classifier_payload = match root_node.payload() {
            Item::Modified { declaration, .. } => parsed
                .ast()
                .items()
                .get(*declaration)
                .ok()
                .map(|n| n.payload()),
            other => Some(other),
        };
        let Some(Item::Classifier(classifier)) = classifier_payload else {
            continue;
        };
        let (insert_pos, new_text) = if let Some(body) = &classifier.body
            && let Some(rbrace) = body.right_brace_span
        {
            let pos = utf16_position(sources, source_id, rbrace.start())?;
            let line_start = text[..rbrace.start()].rfind('\n').map_or(0, |i| i + 1);
            let leading_nl = if text[line_start..rbrace.start()].trim().is_empty() {
                ""
            } else {
                nl
            };
            (pos, format!("{leading_nl}{}{nl}", stubs.join(nl)))
        } else {
            let pos = utf16_position(sources, source_id, root_node.span().end())?;
            (pos, format!(" {{{nl}{}{nl}}}", stubs.join(nl)))
        };
        let edit = build_single_file_edit(
            uri,
            doc_version,
            TextEdit::new(Range::new(insert_pos, insert_pos), new_text),
            supports_document_changes,
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: "Implement missing interface members".to_owned(),
            kind: Some(CodeActionKind::QUICKFIX),
            is_preferred: Some(true),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }
    Ok(())
}
