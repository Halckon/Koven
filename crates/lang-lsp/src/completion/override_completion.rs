//! SPEC-0392 §877 `override ` 接口覆写方法补全（含泛型参数替换与已实现方法去重）。

use std::collections::{BTreeMap, BTreeSet};

use lang_frontend::{
    lexer::{Keyword, Lexeme, LexemeKind, TokenKind},
    name_resolution::{DeclarationId, Namespace, SourceUnitId, UnitSymbolId},
    parser::{Item, ParsedFile},
    source::SourceId,
    type_checking::{
        BorrowReturnOrigin, CallableResultSource, ParameterMode, UnitTypeId, UnitTypeKind,
        UnitTypeParameterBound,
    },
};
use lsp_types::{CompletionItem, CompletionItemKind};

use crate::{
    code_actions::{format_type_in_scope, symbol_name_in_unit},
    scope_query::{
        enclosing_instance_nominal_decl, recover_unit_snapshot, replace_span_with_spaces,
        visible_declarations,
    },
    signature_help::{CallableSignatureKey, callable_signature_key},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

pub(super) struct OverrideContext {
    pub(super) erase_start: usize,
    pub(super) after_fun: bool,
}

/// 检测光标是否处于 `override <prefix>` 或 `override fun <prefix>` 的成员覆写声明位置。
pub(super) fn detect_override_context(before_prefix: &[Lexeme]) -> Option<OverrideContext> {
    let last = before_prefix.last()?;
    if matches!(
        last.kind(),
        LexemeKind::Token(TokenKind::Keyword(Keyword::Override))
    ) {
        return Some(OverrideContext {
            erase_start: last.span().start(),
            after_fun: false,
        });
    }
    if matches!(
        last.kind(),
        LexemeKind::Token(TokenKind::Keyword(Keyword::Fun))
    ) && before_prefix.len() >= 2
    {
        let prev = before_prefix[before_prefix.len() - 2];
        if matches!(
            prev.kind(),
            LexemeKind::Token(TokenKind::Keyword(Keyword::Override))
        ) {
            return Some(OverrideContext {
                erase_start: prev.span().start(),
                after_fun: true,
            });
        }
    }
    None
}

/// 为外层名义类型尚未实现的接口方法生成覆写存根补全项。
#[allow(clippy::too_many_arguments)]
pub(super) fn override_completions(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    ctx: OverrideContext,
    erase_end: usize,
    prefix: &str,
) -> Option<Vec<CompletionItem>> {
    // Erase the incomplete `override ...` clause so the enclosing class parses and type-checks cleanly.
    let recovered = replace_span_with_spaces(text, ctx.erase_start, erase_end)
        .and_then(|repaired| recover_unit_snapshot(snapshot, source_unit, source_id, repaired));

    let (active_snap, active_su, active_sid) = match &recovered {
        Some((snap, su, sid)) => (snap, *su, *sid),
        None => (snapshot, source_unit, source_id),
    };

    let typed = active_snap.typed()?;
    let names = active_snap.name_snapshot().names();
    let sources = active_snap.name_snapshot().sources();
    let parsed_files = active_snap.name_snapshot().parsed_files();
    let parsed = parsed_files.iter().find(|p| p.source_id() == active_sid)?;

    let owner_decl = enclosing_instance_nominal_decl(names, parsed, active_su, ctx.erase_start)?;
    if is_inside_member_function_body(parsed, owner_decl.root(), ctx.erase_start) {
        return None;
    }

    let nominal = typed
        .signatures()
        .declaration(owner_decl.id())
        .and_then(|s| s.nominal())?;
    if nominal.interfaces().is_empty() {
        return None;
    }

    let existing_methods: Vec<(String, CallableSignatureKey)> = nominal
        .members()
        .iter()
        .map(|m| {
            (
                m.name().to_owned(),
                callable_signature_key(m, typed, names, &[]),
            )
        })
        .collect();
    let delegated_targets: Vec<_> = typed
        .signatures()
        .delegations()
        .iter()
        .filter(|plan| plan.owner() == owner_decl.id())
        .flat_map(|plan| plan.forwarders().iter().map(|f| f.requirement()))
        .collect();
    let owner_tp_names: BTreeSet<String> = nominal
        .type_parameters()
        .iter()
        .filter_map(|&tp| symbol_name_in_unit(names, tp))
        .collect();
    let visible_types: Vec<(String, DeclarationId)> =
        visible_declarations(names, Some(parsed), sources, active_su)
            .into_iter()
            .filter(|(_, d)| d.namespace() == Namespace::Type)
            .map(|(n, d)| (n, d.id()))
            .collect();

    let prefix_lower = prefix.to_ascii_lowercase();
    let mut seen_sigs: Vec<(String, CallableSignatureKey)> = Vec::new();
    let mut items = Vec::new();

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
                callable_signature_key(member, typed, names, &subst_slice),
            );
            if existing_methods.contains(&sig_key) || seen_sigs.contains(&sig_key) {
                continue;
            }
            seen_sigs.push(sig_key);

            let label = if ctx.after_fun {
                member.name().to_owned()
            } else {
                format!("fun {}", member.name())
            };
            if !prefix_lower.is_empty()
                && !member
                    .name()
                    .to_ascii_lowercase()
                    .starts_with(&prefix_lower)
                && !label.to_ascii_lowercase().starts_with(&prefix_lower)
            {
                continue;
            }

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

            let mut params = Vec::with_capacity(member.parameters().len());
            for p in member.parameters() {
                let pname = p.name().unwrap_or("_");
                let pty = format_type_in_scope(
                    p.ty(),
                    typed,
                    names,
                    active_su,
                    &visible_types,
                    Some(&substitutions),
                    renamed_opt,
                    true,
                    0,
                )
                .unwrap_or_else(|| "Any".to_owned());
                let mode_prefix = match p.mode() {
                    ParameterMode::Value => "own ",
                    ParameterMode::Borrow => "",
                    ParameterMode::Inout => "inout ",
                };
                params.push(format!("{mode_prefix}{pname}: {pty}"));
            }
            let ret = format_type_in_scope(
                member.return_type(),
                typed,
                names,
                active_su,
                &visible_types,
                Some(&substitutions),
                renamed_opt,
                true,
                0,
            )
            .unwrap_or_else(|| "Unit".to_owned());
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
                            Some(UnitTypeParameterBound::Interface(b)) => format_type_in_scope(
                                b,
                                typed,
                                names,
                                active_su,
                                &visible_types,
                                Some(&substitutions),
                                renamed_opt,
                                true,
                                0,
                            )
                            .map_or_else(|| tp_name.clone(), |s| format!("{tp_name} : {s}")),
                            Some(UnitTypeParameterBound::Capability(c)) => {
                                format!("{tp_name} : {c:?}")
                            }
                            _ => tp_name,
                        }
                    })
                    .collect();
                format!("<{}> ", tp_names.join(", "))
            };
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

            let sig_head = format!(
                "{receiver_prefix}fun {type_param_prefix}{}({}): {ret_clause}",
                member.name(),
                params.join(", ")
            );
            let insert_text = if ctx.after_fun {
                format!(
                    "{type_param_prefix}{}({}): {ret_clause} {{ error(\"TODO\") }}",
                    member.name(),
                    params.join(", ")
                )
            } else {
                format!("{sig_head} {{ error(\"TODO\") }}")
            };

            items.push(CompletionItem {
                label,
                kind: Some(CompletionItemKind::METHOD),
                detail: Some(sig_head),
                filter_text: Some(format!("{} fun {}", member.name(), member.name())),
                sort_text: Some(format!("0_{}", member.name())),
                insert_text: Some(insert_text),
                ..CompletionItem::default()
            });
        }
    }

    Some(items)
}

fn is_inside_member_function_body(
    parsed: &ParsedFile,
    owner_root: lang_frontend::ast::ItemId,
    offset: usize,
) -> bool {
    let Ok(root_node) = parsed.ast().items().get(owner_root) else {
        return false;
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
        return false;
    };
    let Some(body) = &classifier.body else {
        return false;
    };
    body.members.iter().any(|&member_id| {
        parsed
            .ast()
            .items()
            .get(member_id)
            .ok()
            .is_some_and(|node| {
                let inner = match node.payload() {
                    Item::Modified { declaration, .. } => parsed
                        .ast()
                        .items()
                        .get(*declaration)
                        .ok()
                        .map(|n| n.payload()),
                    other => Some(other),
                };
                matches!(inner, Some(Item::Function { .. } | Item::Deinit { .. }))
                    && node.span().start() <= offset
                    && offset <= node.span().end()
            })
    })
}
