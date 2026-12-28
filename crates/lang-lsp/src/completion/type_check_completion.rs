//! SPEC-0392 §878 `is ` / `!is ` 智能类型测试补全（`when` 枚举变体去重与接口具体实现类）。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    lexer::{Keyword, Lexeme, LexemeKind, Symbol, TokenKind},
    name_resolution::{
        CompilationUnitNames, DeclarationId, Namespace, SourceUnitId, UnitReferenceTarget,
        UnitSymbolId,
    },
    parser::{Expression, ParsedFile, WhenCondition, WhenEntry},
    source::SourceId,
    type_checking::{
        CompilationUnitTypes, NominalKind, UnitExpressionId, UnitTypeId, UnitTypeKind,
        UnitTypeRefId,
    },
};
use lsp_types::{CompletionItem, CompletionItemKind};

use super::matches_prefix;
use crate::{
    code_actions::resolve_nominal_type_spelling,
    scope_query::{
        expression_type_ending_at, find_local_symbol_in_scope, find_receiver_expression_start,
        recover_unit_snapshot, replace_span_with_spaces, visible_declarations,
    },
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

pub(super) struct TypeCheckContext<'a> {
    pub(super) op_start: usize,
    pub(super) lhs_tokens: &'a [Lexeme],
}

/// 检测光标是否紧跟在 `is` 或 `!is` 运算符之后。
pub(super) fn detect_type_check_context<'a>(
    before_prefix: &'a [Lexeme],
) -> Option<TypeCheckContext<'a>> {
    let last = before_prefix.last()?;
    if matches!(
        last.kind(),
        LexemeKind::Token(TokenKind::Keyword(Keyword::Is) | TokenKind::Symbol(Symbol::BangIs))
    ) {
        return Some(TypeCheckContext {
            op_start: last.span().start(),
            lhs_tokens: &before_prefix[..before_prefix.len() - 1],
        });
    }
    None
}

/// 为 `is ` / `!is ` 位置生成枚举变体或接口实现类补全候选。
#[allow(clippy::too_many_arguments)]
pub(super) fn type_check_completions(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    ctx: TypeCheckContext<'_>,
    erase_end: usize,
    prefix: &str,
) -> Option<Vec<CompletionItem>> {
    let recovered = replace_span_with_spaces(text, ctx.op_start, erase_end)
        .and_then(|repaired| recover_unit_snapshot(snapshot, source_unit, source_id, repaired));

    let (active_snap, active_su, active_sid) = match &recovered {
        Some((snap, su, sid)) => (snap, *su, *sid),
        None => (snapshot, source_unit, source_id),
    };

    let typed = active_snap.typed()?;
    let names = active_snap.name_snapshot().names();
    let sources = active_snap.name_snapshot().sources();
    let parsed = active_snap
        .name_snapshot()
        .parsed_files()
        .iter()
        .find(|p| p.source_id() == active_sid)?;

    let (tested_ty, when_entries): (UnitTypeId, Option<&[WhenEntry]>) =
        if let Some((subject_id, entries)) = enclosing_when_condition_site(parsed, ctx.op_start)
            && let Some(ty) = typed.expression_type(UnitExpressionId::new(active_su, subject_id))
        {
            (ty, Some(entries))
        } else {
            let lhs_ty = resolve_lhs_expression_type(
                typed,
                names,
                parsed,
                active_su,
                active_sid,
                text,
                ctx.lhs_tokens,
            )?;
            (lhs_ty, None)
        };

    let target_decl_id = unwrap_nominal_decl_id(typed, tested_ty)?;
    let target_decl = names
        .index()
        .declarations()
        .iter()
        .find(|d| d.id() == target_decl_id)?;
    let target_nominal = typed
        .signatures()
        .declaration(target_decl_id)
        .and_then(|s| s.nominal())?;

    let visible = visible_declarations(names, Some(parsed), sources, active_su);
    let prefix_lower = prefix.to_ascii_lowercase();

    let (covered_cases, covered_decls) = match when_entries {
        Some(entries) => collect_covered_when_targets(typed, names, parsed, active_su, entries),
        None => (BTreeSet::new(), BTreeSet::new()),
    };

    let mut items = Vec::new();
    match target_nominal.kind() {
        NominalKind::EnumClass => {
            let visible_types = visible
                .iter()
                .filter(|(_, d)| d.namespace() == Namespace::Type)
                .map(|(name, d)| (name.clone(), d.id()))
                .collect::<Vec<_>>();
            // 枚举在当前文件不可见时没有可写的 case。
            let enum_spelling =
                resolve_nominal_type_spelling(target_decl_id, names, active_su, &visible_types)?;
            for case in target_nominal.enum_cases() {
                if covered_cases.contains(&case.type_symbol()) {
                    continue;
                }
                let label = format!("{enum_spelling}.{}", case.name());
                if !prefix_lower.is_empty()
                    && !label.to_ascii_lowercase().starts_with(&prefix_lower)
                    && !case.name().to_ascii_lowercase().starts_with(&prefix_lower)
                {
                    continue;
                }
                let detail = crate::symbols::format_enum_case_detail(
                    case,
                    typed
                        .signatures()
                        .declaration(target_decl_id)
                        .map_or(tested_ty, |s| s.ty()),
                    &enum_spelling,
                    typed,
                    names,
                );
                items.push(CompletionItem {
                    label: label.clone(),
                    kind: Some(CompletionItemKind::ENUM_MEMBER),
                    detail: Some(detail),
                    filter_text: Some(format!("{label} {}", case.name())),
                    sort_text: Some(format!("0_{}", case.name())),
                    ..CompletionItem::default()
                });
            }
        }
        NominalKind::Interface => {
            let mut seen_decls: BTreeSet<DeclarationId> = BTreeSet::new();
            for (visible_name, decl) in &visible {
                if decl.namespace() != Namespace::Type
                    || decl.id() == target_decl_id
                    || covered_decls.contains(&decl.id())
                    || !seen_decls.insert(decl.id())
                {
                    continue;
                }
                let Some(cand_nominal) = typed
                    .signatures()
                    .declaration(decl.id())
                    .and_then(|s| s.nominal())
                else {
                    continue;
                };
                if cand_nominal.kind() == NominalKind::Interface {
                    continue;
                }
                let implements = cand_nominal.interfaces().iter().any(|&ty| {
                    matches!(
                        typed.types().get(ty),
                        Some(UnitTypeKind::Nominal { declaration, .. }) if *declaration == target_decl_id
                    )
                });
                if !implements || !matches_prefix(visible_name, &prefix_lower) {
                    continue;
                }
                let kind = match cand_nominal.kind() {
                    NominalKind::EnumClass => CompletionItemKind::ENUM,
                    _ => CompletionItemKind::CLASS,
                };
                items.push(CompletionItem {
                    label: visible_name.clone(),
                    kind: Some(kind),
                    detail: Some(format!("implements {}", target_decl.name())),
                    sort_text: Some(format!("0_{visible_name}")),
                    ..CompletionItem::default()
                });
            }
        }
        _ => return None,
    }

    (!items.is_empty()).then_some(items)
}

fn enclosing_when_condition_site<'a>(
    parsed: &'a ParsedFile,
    op_start: usize,
) -> Option<(ExpressionId, &'a [WhenEntry])> {
    let mut best: Option<(usize, ExpressionId, &'a [WhenEntry])> = None;
    for (_, node) in parsed.ast().expressions().iter() {
        let Expression::When {
            subject: Some(subject_id),
            entries,
            ..
        } = node.payload()
        else {
            continue;
        };
        let span = node.span();
        if !(span.start() <= op_start && op_start <= span.end()) {
            continue;
        }
        let inside_subject = parsed
            .ast()
            .expressions()
            .get(*subject_id)
            .ok()
            .is_some_and(|s| s.span().start() <= op_start && op_start <= s.span().end());
        if inside_subject {
            continue;
        }
        let inside_entry_body = entries.iter().any(|entry| {
            parsed
                .ast()
                .statements()
                .get(entry.body)
                .ok()
                .is_some_and(|b| b.span().start() <= op_start && op_start <= b.span().end())
        });
        if inside_entry_body {
            continue;
        }
        let len = span.len();
        if best.is_none_or(|(best_len, _, _)| len < best_len) {
            best = Some((len, *subject_id, entries.as_slice()));
        }
    }
    best.map(|(_, subject_id, entries)| (subject_id, entries))
}

fn resolve_lhs_expression_type(
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    source_id: SourceId,
    text: &str,
    lhs_tokens: &[Lexeme],
) -> Option<UnitTypeId> {
    let last_tok = lhs_tokens.last()?;
    let expr_start = find_receiver_expression_start(lhs_tokens);
    if let Some(ty) = expression_type_ending_at(
        typed,
        names,
        Some(parsed),
        source_unit,
        expr_start,
        last_tok.span().end(),
    ) {
        return Some(ty);
    }
    let name = text.get(last_tok.span().start()..last_tok.span().end())?;
    let (sym_id, _) = find_local_symbol_in_scope(
        names,
        Some(parsed),
        source_unit,
        source_id,
        last_tok.span().start(),
        name,
    )?;
    typed.symbol_type(UnitSymbolId::new(source_unit, sym_id))
}

fn unwrap_nominal_decl_id(
    typed: &CompilationUnitTypes,
    mut ty_id: UnitTypeId,
) -> Option<DeclarationId> {
    for _ in 0..8 {
        match typed.types().get(ty_id)? {
            UnitTypeKind::Nullable(inner)
            | UnitTypeKind::EnumCase { root: inner, .. }
            | UnitTypeKind::StaticSelf(inner) => ty_id = *inner,
            UnitTypeKind::Nominal { declaration, .. } => return Some(*declaration),
            _ => return None,
        }
    }
    None
}

fn collect_covered_when_targets(
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    entries: &[WhenEntry],
) -> (BTreeSet<UnitSymbolId>, BTreeSet<DeclarationId>) {
    let mut cases = BTreeSet::new();
    let mut decls = BTreeSet::new();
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
                    {
                        match typed.types().get(ty) {
                            Some(UnitTypeKind::EnumCase { case, .. }) => {
                                cases.insert(*case);
                            }
                            Some(UnitTypeKind::Nominal { declaration, .. }) => {
                                decls.insert(*declaration);
                            }
                            _ => {}
                        }
                    }
                }
                WhenCondition::Expression(expr_id) => {
                    let mut cur = *expr_id;
                    while let Ok(node) = parsed.ast().expressions().get(cur) {
                        match node.payload() {
                            Expression::Group { expression } => cur = *expression,
                            Expression::Name => {
                                record_enum_case_ref(
                                    typed,
                                    names,
                                    source_unit,
                                    node.span(),
                                    &mut cases,
                                );
                                break;
                            }
                            Expression::Member { name_span, .. } => {
                                record_enum_case_ref(
                                    typed,
                                    names,
                                    source_unit,
                                    *name_span,
                                    &mut cases,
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
    (cases, decls)
}

fn record_enum_case_ref(
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    source_unit: SourceUnitId,
    span: lang_frontend::source::Span,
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
