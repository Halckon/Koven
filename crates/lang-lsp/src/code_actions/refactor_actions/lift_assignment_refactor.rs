//! SPEC-0392 §906：`Lift assignment out of 'if'` 重构（统一 `if`-`else if`-`else` 各分支末行对同一纯目标的简单赋值 `=`）。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::SourceUnitId,
    parser::{AssignmentOperator, Expression, ParameterModeMarker, ParsedFile, Statement},
    source::{SourceId, SourceMap, Span},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

use super::{
    super::{build_single_file_edits, ranges_overlap},
    invert_if_refactor::{is_else_if_child_of_outer_if, unwrap_unbraced_else_if},
};

#[derive(Clone, PartialEq, Eq)]
struct LiftedTarget {
    raw: String,
    root_def: Option<(SourceUnitId, usize, usize)>,
}

/// 针对所有分支末尾均对同一外层纯目标执行简单赋值 `=` 的完整 `if`-`else` 语句，提供 `Lift assignment out of 'if'` 重构。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_lift_assignment_refactors(
    snapshot: &UnitAnalysisSnapshot,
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

    for (_, stmt_node) in parsed.ast().statements().iter() {
        let Statement::Expression { expression } = *stmt_node.payload() else {
            continue;
        };
        let Ok(expr_node) = parsed.ast().expressions().get(expression) else {
            continue;
        };
        let expr_span = expr_node.span();
        if expr_span.source_id() != source_id {
            continue;
        }
        let Expression::If { keyword_span, .. } = *expr_node.payload() else {
            continue;
        };
        if is_else_if_child_of_outer_if(parsed, expression, text) {
            continue;
        }
        if !ranges_overlap(span_range(sources, keyword_span)?, requested_range) {
            continue;
        }
        if !handled.insert((expr_span.start(), expr_span.end())) {
            continue;
        }

        let mut lifted_target: Option<LiftedTarget> = None;
        let mut removals: Vec<(usize, usize)> = Vec::new();
        if !collect_if_assignment_removals(
            snapshot,
            parsed,
            source_unit,
            expr_span,
            expression,
            text,
            &mut lifted_target,
            &mut removals,
        ) || removals.is_empty()
        {
            continue;
        }
        let Some(LiftedTarget {
            raw: target_text, ..
        }) = lifted_target
        else {
            continue;
        };

        let mut edits = Vec::with_capacity(removals.len() + 1);
        let insert_pos = utf16_position(sources, source_id, expr_span.start())?;
        edits.push(TextEdit::new(
            Range::new(insert_pos, insert_pos),
            format!("{target_text} = "),
        ));
        for (start, end) in removals {
            edits.push(TextEdit::new(
                Range::new(
                    utf16_position(sources, source_id, start)?,
                    utf16_position(sources, source_id, end)?,
                ),
                String::new(),
            ));
        }
        let edit = build_single_file_edits(uri, doc_version, edits, supports_document_changes);
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: "Lift assignment out of 'if'".to_owned(),
            kind: Some(CodeActionKind::REFACTOR_REWRITE),
            edit: Some(edit),
            ..CodeAction::default()
        }));
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn collect_if_assignment_removals(
    snapshot: &UnitAnalysisSnapshot,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    root_if_span: Span,
    if_expr_id: ExpressionId,
    text: &str,
    expected_target: &mut Option<LiftedTarget>,
    removals: &mut Vec<(usize, usize)>,
) -> bool {
    let Ok(node) = parsed.ast().expressions().get(if_expr_id) else {
        return false;
    };
    let Expression::If {
        then_branch,
        else_branch: Some(else_stmt),
        ..
    } = *node.payload()
    else {
        return false;
    };
    if !record_branch_assignment(
        snapshot,
        parsed,
        source_unit,
        root_if_span,
        then_branch,
        text,
        expected_target,
        removals,
    ) {
        return false;
    }

    if let Some(nested_if) = unwrap_unbraced_else_if(parsed, else_stmt, text) {
        return collect_if_assignment_removals(
            snapshot,
            parsed,
            source_unit,
            root_if_span,
            nested_if,
            text,
            expected_target,
            removals,
        );
    }
    record_branch_assignment(
        snapshot,
        parsed,
        source_unit,
        root_if_span,
        else_stmt,
        text,
        expected_target,
        removals,
    )
}

#[allow(clippy::too_many_arguments)]
fn record_branch_assignment(
    snapshot: &UnitAnalysisSnapshot,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    root_if_span: Span,
    stmt_id: StatementId,
    text: &str,
    expected_target: &mut Option<LiftedTarget>,
    removals: &mut Vec<(usize, usize)>,
) -> bool {
    let Some((target, removal)) = extract_branch_trailing_assignment(
        snapshot,
        parsed,
        source_unit,
        root_if_span,
        stmt_id,
        text,
    ) else {
        return false;
    };
    match expected_target {
        Some(existing) if existing != &target => return false,
        None => *expected_target = Some(target),
        Some(_) => {}
    }
    removals.push(removal);
    true
}

fn extract_branch_trailing_assignment(
    snapshot: &UnitAnalysisSnapshot,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    root_if_span: Span,
    stmt_id: StatementId,
    text: &str,
) -> Option<(LiftedTarget, (usize, usize))> {
    let stmt_node = parsed.ast().statements().get(stmt_id).ok()?;
    let (leaf_expr, preceding_stmts): (ExpressionId, &[StatementId]) = match stmt_node.payload() {
        Statement::Block { elements } | Statement::ControlBody { elements } => {
            let (last_id, prefix) = elements.split_last()?;
            let last_node = parsed.ast().statements().get(*last_id).ok()?;
            match *last_node.payload() {
                Statement::Expression { expression } => (expression, prefix),
                _ => return None,
            }
        }
        Statement::Expression { expression } => (*expression, &[]),
        _ => return None,
    };
    let expr_node = parsed.ast().expressions().get(leaf_expr).ok()?;
    let Expression::Assignment {
        target,
        operator: AssignmentOperator::Assign,
        value,
        ..
    } = *expr_node.payload()
    else {
        return None;
    };
    let (root_expr, is_member_target) = pure_assignment_target_root(parsed, target)?;
    let root_def =
        resolve_outer_target_def(snapshot, parsed, source_unit, root_if_span, root_expr)?;
    if is_member_target
        && !preceding_stmts.is_empty()
        && preceding_stmts_mutate_root(snapshot, parsed, source_unit, preceding_stmts, root_def)
    {
        return None;
    }
    let val_node = parsed.ast().expressions().get(value).ok()?;
    if matches!(val_node.payload(), Expression::Error) {
        return None;
    }
    let target_node = parsed.ast().expressions().get(target).ok()?;
    let target_raw = text
        .get(target_node.span().start()..target_node.span().end())?
        .trim();
    if target_raw.is_empty() || target_raw.contains('\n') {
        return None;
    }
    let assign_start = expr_node.span().start();
    let val_start = val_node.span().start();
    (assign_start < val_start).then_some((
        LiftedTarget {
            raw: target_raw.to_owned(),
            root_def,
        },
        (assign_start, val_start),
    ))
}

/// 提取纯赋值目标的根表达式（`Name` 或 `This`）并标明是否经过成员访问。
fn pure_assignment_target_root(
    parsed: &ParsedFile,
    mut expr_id: ExpressionId,
) -> Option<(ExpressionId, bool)> {
    let mut is_member = false;
    for _ in 0..32 {
        let node = parsed.ast().expressions().get(expr_id).ok()?;
        match *node.payload() {
            Expression::Name | Expression::This => return Some((expr_id, is_member)),
            Expression::Member {
                receiver,
                safe: false,
                ..
            } => {
                is_member = true;
                expr_id = receiver;
            }
            _ => return None,
        }
    }
    None
}

/// 解析根目标的唯一外层定义位置，严格排除分支内声明或遮蔽的局部 `var`。
fn resolve_outer_target_def(
    snapshot: &UnitAnalysisSnapshot,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    root_if_span: Span,
    root_expr: ExpressionId,
) -> Option<Option<(SourceUnitId, usize, usize)>> {
    let root_node = parsed.ast().expressions().get(root_expr).ok()?;
    match root_node.payload() {
        Expression::This => Some(None),
        Expression::Name => {
            let (_, targets) = snapshot
                .definitions()
                .entry_at(source_unit, root_node.span().start())?;
            if targets.len() != 1 {
                return None;
            }
            let def = &targets[0];
            let declared_inside_if = def.source_unit == source_unit
                && def.span.start() >= root_if_span.start()
                && def.span.end() <= root_if_span.end();
            if declared_inside_if {
                return None;
            }
            Some(Some((def.source_unit, def.span.start(), def.span.end())))
        }
        _ => None,
    }
}

/// 对成员赋值 `b.v = ...`，若分支前序语句重绑定或修改了根接收者 `b`（如 `b = Box(1)`），禁止抬升以免改变接收者求值时机。
fn preceding_stmts_mutate_root(
    snapshot: &UnitAnalysisSnapshot,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    preceding_stmts: &[StatementId],
    root_def: Option<(SourceUnitId, usize, usize)>,
) -> bool {
    let Some(expected_def) = root_def else {
        return true;
    };
    let stmts = parsed.ast().statements();
    let exprs = parsed.ast().expressions();
    let defs = snapshot.definitions();
    for &sid in preceding_stmts {
        let Ok(stmt_node) = stmts.get(sid) else {
            return true;
        };
        let s_span = stmt_node.span();
        for (_, node) in exprs.iter() {
            let e_span = node.span();
            if e_span.source_id() != s_span.source_id()
                || e_span.start() < s_span.start()
                || e_span.end() > s_span.end()
            {
                continue;
            }
            let check_expr = |mut id: ExpressionId| -> bool {
                for _ in 0..32 {
                    let Ok(n) = exprs.get(id) else { return false };
                    match *n.payload() {
                        Expression::Group { expression } => id = expression,
                        Expression::Member { receiver, .. }
                        | Expression::Index { receiver, .. } => id = receiver,
                        Expression::Name => {
                            return defs.entry_at(source_unit, n.span().start()).is_some_and(
                                |(_, ts)| {
                                    ts.iter().any(|d| {
                                        (d.source_unit, d.span.start(), d.span.end())
                                            == expected_def
                                    })
                                },
                            );
                        }
                        _ => return false,
                    }
                }
                false
            };
            match node.payload() {
                Expression::Assignment { target, .. } if check_expr(*target) => return true,
                Expression::Call { arguments, .. }
                    if arguments.iter().any(|arg| {
                        matches!(arg.mode_marker, Some(ParameterModeMarker::Inout(_)))
                            && check_expr(arg.value)
                    }) =>
                {
                    return true;
                }
                _ => {}
            }
        }
    }
    false
}
