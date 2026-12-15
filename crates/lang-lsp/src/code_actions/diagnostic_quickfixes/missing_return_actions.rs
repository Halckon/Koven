//! SPEC-0392 §900：`L0088`（非 `Unit` 函数缺少返回路径）QuickFix。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::ItemId,
    name_resolution::SourceUnitId,
    parser::{Expression, FunctionBody, FunctionForm, Item, ParsedFile, Statement},
    source::{SourceId, SourceMap, Span},
    type_checking::{
        BuiltinType, CompilationUnitTypes, UnitExpressionId, UnitTypeId, UnitTypeKind,
        UnitTypeRefId,
    },
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

use super::super::{build_single_file_edit, ranges_overlap};

const MISSING_RETURN_CODE: &str = "L0088";

/// 针对 `L0088` 提供补全 `return` 关键字或将返回类型改为 `Unit` 的确定性 QuickFix。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_missing_return_l0088_quickfixes(
    snapshot: &UnitAnalysisSnapshot,
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    sources: &SourceMap,
    source_unit: SourceUnitId,
    source_id: SourceId,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    let mut handled: BTreeSet<(usize, usize)> = BTreeSet::new();

    for diag in snapshot.diagnostics() {
        if diag.code().to_string() != MISSING_RETURN_CODE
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

        let Some(enclosing_fn_id) = find_innermost_enclosing_function(parsed, primary) else {
            continue;
        };
        let Ok(fn_node) = parsed.ast().items().get(enclosing_fn_id) else {
            continue;
        };
        let Item::Function {
            form:
                FunctionForm::Explicit {
                    type_ref,
                    result_source: None,
                    body: FunctionBody::Block(body_stmt),
                    ..
                },
            ..
        } = fn_node.payload()
        else {
            continue;
        };

        let Some(ret_ty) = typed.type_ref_type(UnitTypeRefId::new(source_unit, *type_ref)) else {
            continue;
        };

        let mut offered_add_return = false;
        if let Ok(body_node) = parsed.ast().statements().get(*body_stmt)
            && let Statement::Block { elements } = body_node.payload()
            && let Some(&last_stmt_id) = elements.last()
            && let Ok(last_stmt) = parsed.ast().statements().get(last_stmt_id)
            && let Statement::Expression { expression } = *last_stmt.payload()
            && let Ok(expr_node) = parsed.ast().expressions().get(expression)
            && !matches!(
                expr_node.payload(),
                Expression::Return { .. }
                    | Expression::Break { .. }
                    | Expression::Continue { .. }
                    | Expression::Assignment { .. }
                    | Expression::Error
            )
            && let Some(expr_ty) =
                typed.expression_type(UnitExpressionId::new(source_unit, expression))
            && return_expr_matches_declared_type(typed, expr_ty, ret_ty)
        {
            let insert_pos = utf16_position(sources, source_id, expr_node.span().start())?;
            let edit = build_single_file_edit(
                uri,
                doc_version,
                TextEdit::new(Range::new(insert_pos, insert_pos), "return ".to_owned()),
                supports_document_changes,
            );
            actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                title: "Add 'return' keyword".to_owned(),
                kind: Some(CodeActionKind::QUICKFIX),
                is_preferred: Some(true),
                edit: Some(edit),
                ..CodeAction::default()
            }));
            offered_add_return = true;
        }

        let is_override = function_is_override(parsed, enclosing_fn_id);
        if !offered_add_return
            && !is_override
            && !has_direct_valued_return(parsed, enclosing_fn_id, fn_node.span())
            && let Ok(type_node) = parsed.ast().type_refs().get(*type_ref)
        {
            let type_range = span_range(sources, type_node.span())?;
            let edit = build_single_file_edit(
                uri,
                doc_version,
                TextEdit::new(type_range, "Unit".to_owned()),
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

    Ok(())
}

fn return_expr_matches_declared_type(
    typed: &CompilationUnitTypes,
    expr_ty: UnitTypeId,
    ret_ty: UnitTypeId,
) -> bool {
    let (Some(expr_kind), Some(ret_kind)) = (typed.types().get(expr_ty), typed.types().get(ret_ty))
    else {
        return false;
    };
    if matches!(
        expr_kind,
        UnitTypeKind::Error
            | UnitTypeKind::Deferred(_)
            | UnitTypeKind::Builtin(BuiltinType::Unit | BuiltinType::Nothing)
    ) || matches!(
        ret_kind,
        UnitTypeKind::Error
            | UnitTypeKind::Deferred(_)
            | UnitTypeKind::Builtin(BuiltinType::Unit | BuiltinType::Nothing)
    ) {
        return false;
    }
    if expr_ty == ret_ty {
        return true;
    }
    matches!(
        (expr_kind, ret_kind),
        (
            UnitTypeKind::IntegerLiteral(_),
            UnitTypeKind::Builtin(
                BuiltinType::Int
                    | BuiltinType::Long
                    | BuiltinType::Short
                    | BuiltinType::Byte
                    | BuiltinType::UInt
                    | BuiltinType::ULong
                    | BuiltinType::UShort
                    | BuiltinType::UByte
            )
        )
    )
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

fn has_direct_valued_return(parsed: &ParsedFile, fn_item_id: ItemId, fn_span: Span) -> bool {
    parsed.ast().expressions().iter().any(|(_, node)| {
        let Expression::Return { value: Some(_), .. } = *node.payload() else {
            return false;
        };
        let s = node.span();
        if s.start() < fn_span.start() || s.end() > fn_span.end() {
            return false;
        }
        if find_innermost_enclosing_function(parsed, s) != Some(fn_item_id) {
            return false;
        }
        !has_enclosing_lambda_inside_function(parsed, fn_span, s)
    })
}

fn has_enclosing_lambda_inside_function(parsed: &ParsedFile, fn_span: Span, span: Span) -> bool {
    parsed.ast().expressions().iter().any(|(_, node)| {
        if !matches!(node.payload(), Expression::Lambda { .. }) {
            return false;
        }
        let s = node.span();
        fn_span.start() <= s.start()
            && s.end() <= fn_span.end()
            && s.start() <= span.start()
            && span.end() <= s.end()
    })
}
