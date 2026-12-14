//! SPEC-0392 §889：`L0087`（`return` 形态与函数返回类型不匹配）QuickFix。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::{ExpressionId, ItemId},
    name_resolution::{CompilationUnitNames, DeclarationId, Namespace, SourceUnitId},
    parser::{Expression, FunctionForm, Item, NameMarker, ParsedFile},
    source::{SourceId, SourceMap, Span},
    type_checking::{BuiltinType, CompilationUnitTypes, UnitExpressionId, UnitTypeKind},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    scope_query::visible_declarations,
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

use super::{build_single_file_edit, format_type_in_scope, ranges_overlap};

const RETURN_SHAPE_MISMATCH_CODE: &str = "L0087";

/// 针对 `L0087` 提供修改函数返回类型或移除多余返回值的确定性 QuickFix。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_return_shape_l0087_quickfixes(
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
    let mut visible_types_cache: Option<Vec<(String, DeclarationId)>> = None;

    for diag in snapshot.diagnostics() {
        if diag.code().to_string() != RETURN_SHAPE_MISMATCH_CODE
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

        let Some(ReturnSite {
            span: ret_span,
            keyword_span,
            value: value_expr,
        }) = find_return_for_diag(parsed, primary)
        else {
            continue;
        };
        let Some(enclosing_fn_id) = find_innermost_enclosing_function(parsed, ret_span) else {
            continue;
        };
        let Ok(fn_node) = parsed.ast().items().get(enclosing_fn_id) else {
            continue;
        };
        if has_enclosing_lambda_inside_function(parsed, fn_node.span(), ret_span) {
            continue;
        }
        let is_override = function_is_override(parsed, enclosing_fn_id);
        let (has_bare_return, has_value_return) =
            scan_direct_returns_in_function(parsed, enclosing_fn_id, fn_node.span());

        match value_expr {
            Some((val_id, val_span)) => {
                // Case 1: `return <expr>` inside a `Unit` function.
                let mut offered_change_ret = false;
                if !is_override && !has_bare_return {
                    let visible_types = visible_types_cache.get_or_insert_with(|| {
                        visible_declarations(names, Some(parsed), sources, source_unit)
                            .into_iter()
                            .filter(|(_, d)| d.namespace() == Namespace::Type)
                            .map(|(n, d)| (n, d.id()))
                            .collect()
                    });
                    if let Some(ty_id) =
                        typed.expression_type(UnitExpressionId::new(source_unit, val_id))
                        && !matches!(
                            typed.types().get(ty_id),
                            Some(UnitTypeKind::Builtin(BuiltinType::Unit))
                        )
                        && let Some(ty_text) =
                            format_return_type(ty_id, typed, names, source_unit, visible_types)
                        && let Some(sig_edit) = build_change_return_type_edit(
                            parsed,
                            sources,
                            source_id,
                            text,
                            enclosing_fn_id,
                            &ty_text,
                        )?
                    {
                        let edit = build_single_file_edit(
                            uri,
                            doc_version,
                            sig_edit,
                            supports_document_changes,
                        );
                        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                            title: format!("Change return type to '{ty_text}'"),
                            kind: Some(CodeActionKind::QUICKFIX),
                            is_preferred: Some(true),
                            edit: Some(edit),
                            ..CodeAction::default()
                        }));
                        offered_change_ret = true;
                    }
                }

                // Always offer removing the return value (`return <expr>` -> `return`).
                if keyword_span.end() <= val_span.end() {
                    let remove_range = Range::new(
                        utf16_position(sources, source_id, keyword_span.end())?,
                        utf16_position(sources, source_id, val_span.end())?,
                    );
                    let edit = build_single_file_edit(
                        uri,
                        doc_version,
                        TextEdit::new(remove_range, String::new()),
                        supports_document_changes,
                    );
                    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                        title: "Remove return value".to_owned(),
                        kind: Some(CodeActionKind::QUICKFIX),
                        is_preferred: Some(!offered_change_ret),
                        edit: Some(edit),
                        ..CodeAction::default()
                    }));
                }
            }
            None => {
                // Case 2: bare `return` inside a non-`Unit` function.
                if !is_override
                    && !has_value_return
                    && let Some(sig_edit) = build_change_return_type_edit(
                        parsed,
                        sources,
                        source_id,
                        text,
                        enclosing_fn_id,
                        "Unit",
                    )?
                {
                    let edit = build_single_file_edit(
                        uri,
                        doc_version,
                        sig_edit,
                        supports_document_changes,
                    );
                    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                        title: "Change return type to 'Unit'".to_owned(),
                        kind: Some(CodeActionKind::QUICKFIX),
                        is_preferred: Some(true),
                        edit: Some(edit),
                        ..CodeAction::default()
                    }));
                }
            }
        }
    }

    Ok(())
}

struct ReturnSite {
    span: Span,
    keyword_span: Span,
    value: Option<(ExpressionId, Span)>,
}

fn find_return_for_diag(parsed: &ParsedFile, primary: Span) -> Option<ReturnSite> {
    for (_, node) in parsed.ast().expressions().iter() {
        let Expression::Return {
            keyword_span,
            value,
        } = *node.payload()
        else {
            continue;
        };
        match value {
            Some(val_id) => {
                let val_span = parsed.ast().expressions().get(val_id).ok()?.span();
                if val_span == primary {
                    return Some(ReturnSite {
                        span: node.span(),
                        keyword_span,
                        value: Some((val_id, val_span)),
                    });
                }
            }
            None => {
                if keyword_span == primary {
                    return Some(ReturnSite {
                        span: node.span(),
                        keyword_span,
                        value: None,
                    });
                }
            }
        }
    }
    None
}

fn find_innermost_enclosing_function(parsed: &ParsedFile, span: Span) -> Option<ItemId> {
    let mut best: Option<(usize, ItemId)> = None;
    for (item_id, node) in parsed.ast().items().iter() {
        if !matches!(node.payload(), Item::Function { .. }) {
            continue;
        }
        let s = node.span();
        if s.start() <= span.start() && span.end() <= s.end() {
            let len = s.end().saturating_sub(s.start());
            if best.is_none_or(|(best_len, _)| len < best_len) {
                best = Some((len, item_id));
            }
        }
    }
    best.map(|(_, id)| id)
}

fn has_enclosing_lambda_inside_function(
    parsed: &ParsedFile,
    fn_span: Span,
    ret_span: Span,
) -> bool {
    parsed.ast().expressions().iter().any(|(_, node)| {
        if !matches!(node.payload(), Expression::Lambda { .. }) {
            return false;
        }
        let s = node.span();
        fn_span.start() <= s.start()
            && s.end() <= fn_span.end()
            && s.start() <= ret_span.start()
            && ret_span.end() <= s.end()
    })
}

fn function_is_override(parsed: &ParsedFile, fn_item_id: ItemId) -> bool {
    parsed.ast().items().iter().any(|(_, node)| {
        matches!(
            node.payload(),
            Item::Modified {
                modifiers,
                declaration,
            } if *declaration == fn_item_id && modifiers.override_span.is_some()
        )
    })
}

fn scan_direct_returns_in_function(
    parsed: &ParsedFile,
    fn_item_id: ItemId,
    fn_span: Span,
) -> (bool, bool) {
    let mut has_bare = false;
    let mut has_value = false;
    for (_, node) in parsed.ast().expressions().iter() {
        let Expression::Return { value, .. } = *node.payload() else {
            continue;
        };
        let s = node.span();
        if s.start() < fn_span.start() || s.end() > fn_span.end() {
            continue;
        }
        if find_innermost_enclosing_function(parsed, s) != Some(fn_item_id) {
            continue;
        }
        if has_enclosing_lambda_inside_function(parsed, fn_span, s) {
            continue;
        }
        if value.is_some() {
            has_value = true;
        } else {
            has_bare = true;
        }
    }
    (has_bare, has_value)
}

fn format_return_type(
    ty_id: lang_frontend::type_checking::UnitTypeId,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    source_unit: SourceUnitId,
    visible_types: &[(String, DeclarationId)],
) -> Option<String> {
    if matches!(
        typed.types().get(ty_id),
        Some(UnitTypeKind::IntegerLiteral(_))
    ) {
        return Some("Int".to_owned());
    }
    format_type_in_scope(
        ty_id,
        typed,
        names,
        source_unit,
        visible_types,
        None,
        None,
        false,
        0,
    )
}

fn build_change_return_type_edit(
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_id: SourceId,
    text: &str,
    fn_item_id: ItemId,
    new_type: &str,
) -> Result<Option<TextEdit>, PositionMappingError> {
    let Ok(fn_node) = parsed.ast().items().get(fn_item_id) else {
        return Ok(None);
    };
    let Item::Function {
        name,
        parameters,
        form,
        ..
    } = fn_node.payload()
    else {
        return Ok(None);
    };

    match *form {
        FunctionForm::ImplicitUnitBlock(body_stmt) => {
            let Ok(body_node) = parsed.ast().statements().get(body_stmt) else {
                return Ok(None);
            };
            let NameMarker::Present(name_span) = *name else {
                return Ok(None);
            };
            let search_start = parameters.last().map_or(name_span.end(), |p| p.span.end());
            let body_start = body_node.span().start();
            let Some(header_slice) = text.get(search_start..body_start) else {
                return Ok(None);
            };
            let Some(rparen_rel) = header_slice.rfind(')') else {
                return Ok(None);
            };
            let insert_offset = search_start + rparen_rel + 1;
            let insert_pos = utf16_position(sources, source_id, insert_offset)?;
            Ok(Some(TextEdit::new(
                Range::new(insert_pos, insert_pos),
                format!(": {new_type}"),
            )))
        }
        FunctionForm::Explicit {
            type_ref,
            result_source: None,
            ..
        } => {
            let Ok(type_node) = parsed.ast().type_refs().get(type_ref) else {
                return Ok(None);
            };
            let type_range = span_range(sources, type_node.span())?;
            Ok(Some(TextEdit::new(type_range, new_type.to_owned())))
        }
        _ => Ok(None),
    }
}
