//! SPEC-0392 §896 `Convert 'if' to 'when'` 重构：
//! - `Convert 'if' to 'when'` 针对含 `else if` 的顶层 `if` 链；单个 `if` 使用 §850 的 `Replace 'if' with 'when'`。
//! - 当所有分支均为同一简单主语的 `==` 比较时，自动提取为 `when (subject) { ... }`；否则生成无主语 `when { ... }`。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::SourceUnitId,
    parser::{BinaryOperator, Expression, LiteralKind, ParsedFile, PrefixOperator, Statement},
    source::{SourceId, SourceMap, Span},
    type_checking::{BuiltinType, CompilationUnitTypes, UnitExpressionId, UnitTypeKind},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use crate::{
    code_actions::{build_single_file_edit, ranges_overlap},
    position_adapter::{PositionMappingError, span_range, utf16_position},
};

use super::{
    flip_binary_refactor::is_provably_pure_operand,
    invert_if_refactor::{is_else_if_child_of_outer_if, unwrap_unbraced_else_if},
    when_to_if_refactor::is_statement_position_expr,
};

/// 为与 `requested_range` 重叠的 `if` 或 `if ... else if` 链生成转 `when` 重构。
#[allow(clippy::too_many_arguments)]
pub(super) fn add_if_to_when_refactors(
    typed: &CompilationUnitTypes,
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
    let exprs = parsed.ast().expressions();
    let stmts = parsed.ast().statements();

    let mut best: Option<(usize, ExpressionId)> = None;
    for (expr_id, node) in exprs.iter() {
        let Expression::If {
            keyword_span,
            then_branch,
            ..
        } = *node.payload()
        else {
            continue;
        };
        if keyword_span.source_id() != source_id {
            continue;
        }
        if is_else_if_child_of_outer_if(parsed, expr_id, text) {
            continue;
        }
        let Ok(then_node) = stmts.get(then_branch) else {
            continue;
        };
        let header_range = Range::new(
            utf16_position(sources, source_id, keyword_span.start())?,
            utf16_position(sources, source_id, then_node.span().start())?,
        );
        if !ranges_overlap(header_range, requested_range) {
            continue;
        }
        let span_len = node.span().len();
        if best.is_none_or(|(best_len, _)| span_len < best_len) {
            best = Some((span_len, expr_id));
        }
    }

    let Some((_, root_if)) = best else {
        return Ok(());
    };
    let Ok(root_node) = exprs.get(root_if) else {
        return Ok(());
    };
    let Some((when_text, branch_count)) =
        render_if_chain_as_when(typed, parsed, source_unit, root_if, text)
    else {
        return Ok(());
    };
    let edit = build_single_file_edit(
        uri,
        doc_version,
        TextEdit::new(span_range(sources, root_node.span())?, when_text),
        supports_document_changes,
    );
    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
        title: if branch_count > 1 {
            "Convert 'if' to 'when'"
        } else {
            "Replace 'if' with 'when'"
        }
        .to_owned(),
        kind: Some(CodeActionKind::REFACTOR_REWRITE),
        edit: Some(edit),
        ..CodeAction::default()
    }));
    Ok(())
}

const MAX_IF_TO_WHEN_BRANCHES: usize = 64;

fn render_if_chain_as_when(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    root_if: ExpressionId,
    text: &str,
) -> Option<(String, usize)> {
    let exprs = parsed.ast().expressions();
    let mut branches: Vec<(ExpressionId, StatementId)> = Vec::new();
    let mut final_else: Option<StatementId> = None;
    let mut current = root_if;
    let mut completed = false;

    for _ in 0..MAX_IF_TO_WHEN_BRANCHES {
        let Expression::If {
            condition,
            then_branch,
            else_branch,
            ..
        } = *exprs.get(current).ok()?.payload()
        else {
            return None;
        };
        branches.push((condition, then_branch));
        match else_branch {
            None => {
                completed = true;
                break;
            }
            Some(else_stmt) => {
                if let Some(next_if) = unwrap_unbraced_else_if(parsed, else_stmt, text) {
                    current = next_if;
                } else {
                    final_else = Some(else_stmt);
                    completed = true;
                    break;
                }
            }
        }
    }
    if !completed {
        return None;
    }
    // 无 `else` 的 `when` 只在语句位置合法。
    if final_else.is_none() && !is_statement_position_expr(parsed, root_if, 0) {
        return None;
    }

    let root_span = exprs.get(root_if).ok()?.span();
    let base_indent = line_indent(text, root_span.start());
    let arm_indent = format!("{base_indent}    ");
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };

    if has_duplicate_branch_conditions(parsed, &branches, text) {
        return None;
    }
    if early_exit_narrows_following_code(
        typed,
        parsed,
        source_unit,
        root_span,
        &branches,
        final_else,
        text,
    ) {
        return None;
    }
    // Try extracting a shared equality subject (`x == v1`, `x == v2`, ...).
    let shared_subject = (branches.len() > 1)
        .then(|| extract_shared_equality_subject(parsed, &branches, text))
        .flatten();
    if shared_subject.is_none()
        && subjectless_when_breaks_branch_narrowing(parsed, &branches, final_else, text)
    {
        return None;
    }

    let mut out = String::new();
    if let Some((subject, _)) = &shared_subject {
        out.push_str(&format!("when ({subject}) {{{nl}"));
    } else {
        out.push_str(&format!("when {{{nl}"));
    }

    for (idx, &(cond_id, body_stmt)) in branches.iter().enumerate() {
        let cond_text = if let Some((_, patterns)) = &shared_subject {
            patterns[idx].clone()
        } else {
            let cond_span = exprs.get(cond_id).ok()?.span();
            text.get(cond_span.start()..cond_span.end())?
                .trim()
                .to_owned()
        };
        let body_text = render_arm_body(parsed, body_stmt, text, &arm_indent, nl)?;
        out.push_str(&format!("{arm_indent}{cond_text} -> {body_text}{nl}"));
    }

    if let Some(else_stmt) = final_else {
        let else_text = render_arm_body(parsed, else_stmt, text, &arm_indent, nl)?;
        out.push_str(&format!("{arm_indent}else -> {else_text}{nl}"));
    }

    out.push_str(&format!("{base_indent}}}"));
    Some((out, branches.len()))
}

fn has_duplicate_branch_conditions(
    parsed: &ParsedFile,
    branches: &[(ExpressionId, StatementId)],
    text: &str,
) -> bool {
    let exprs = parsed.ast().expressions();
    let mut seen_raw: BTreeSet<String> = BTreeSet::new();
    let mut seen_pure_eq: BTreeSet<(String, String)> = BTreeSet::new();

    for &(cond_id, _) in branches {
        let unwrapped = unwrap_group_expr(parsed, cond_id);
        let Ok(node) = exprs.get(unwrapped) else {
            return true;
        };
        let Some(raw) = text.get(node.span().start()..node.span().end()) else {
            return true;
        };
        if !seen_raw.insert(raw.trim().to_owned()) {
            return true;
        }
        if let Expression::Binary {
            left,
            operator: BinaryOperator::Equal,
            right,
            ..
        } = *node.payload()
            && is_provably_pure_operand(parsed, left, text, 0)
            && is_provably_pure_operand(parsed, right, text, 0)
            && let (Some(l_txt), Some(r_txt)) = (
                unwrapped_expr_text(parsed, left, text),
                unwrapped_expr_text(parsed, right, text),
            )
        {
            let pair = if l_txt <= r_txt {
                (l_txt, r_txt)
            } else {
                (r_txt, l_txt)
            };
            if !seen_pure_eq.insert(pair) {
                return true;
            }
        }
    }
    false
}

fn unwrap_group_expr(parsed: &ParsedFile, mut expr_id: ExpressionId) -> ExpressionId {
    let exprs = parsed.ast().expressions();
    for _ in 0..32 {
        let Ok(node) = exprs.get(expr_id) else {
            break;
        };
        if let Expression::Group { expression } = *node.payload() {
            expr_id = expression;
        } else {
            break;
        }
    }
    expr_id
}

fn unwrapped_expr_text(parsed: &ParsedFile, expr_id: ExpressionId, text: &str) -> Option<String> {
    let inner = unwrap_group_expr(parsed, expr_id);
    let node = parsed.ast().expressions().get(inner).ok()?;
    text.get(node.span().start()..node.span().end())
        .map(|s| s.trim().to_owned())
}

fn extract_shared_equality_subject(
    parsed: &ParsedFile,
    branches: &[(ExpressionId, StatementId)],
    text: &str,
) -> Option<(String, Vec<String>)> {
    let mut candidates: Vec<Vec<(String, String, String)>> = Vec::with_capacity(branches.len());
    for &(cond_id, _) in branches {
        let pairs = equality_subject_pairs(parsed, cond_id, text);
        if pairs.is_empty() {
            return None;
        }
        candidates.push(pairs);
    }
    for (subject, _, _) in &candidates[0] {
        let mut patterns = Vec::with_capacity(branches.len());
        let mut seen_patterns = BTreeSet::new();
        let mut matched_all = true;
        for branch_pairs in &candidates {
            if let Some((_, pat, norm_pat)) = branch_pairs.iter().find(|(s, _, _)| s == subject) {
                if !seen_patterns.insert(norm_pat.clone()) {
                    matched_all = false;
                    break;
                }
                patterns.push(pat.clone());
            } else {
                matched_all = false;
                break;
            }
        }
        if matched_all {
            return Some((subject.clone(), patterns));
        }
    }
    None
}

fn equality_subject_pairs(
    parsed: &ParsedFile,
    expr_id: ExpressionId,
    text: &str,
) -> Vec<(String, String, String)> {
    let exprs = parsed.ast().expressions();
    let expr_id = unwrap_group_expr(parsed, expr_id);
    let Ok(node) = exprs.get(expr_id) else {
        return Vec::new();
    };
    let Expression::Binary {
        left,
        operator: BinaryOperator::Equal,
        right,
        ..
    } = *node.payload()
    else {
        return Vec::new();
    };
    let (Ok(l_node), Ok(r_node)) = (exprs.get(left), exprs.get(right)) else {
        return Vec::new();
    };
    let (Some(l_txt), Some(r_txt)) = (
        text.get(l_node.span().start()..l_node.span().end()),
        text.get(r_node.span().start()..r_node.span().end()),
    ) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    // Only hoist a shared subject when both subject and pattern are provably pure:
    // otherwise single-evaluation `when (subject)` or LHS/RHS reordering changes semantics
    // (e.g. `bump(&x) == x` or `x == bump(&x)` followed by `x == 2`).
    if is_simple_subject_expr(parsed, left)
        && is_provably_pure_operand(parsed, left, text, 0)
        && is_provably_pure_operand(parsed, right, text, 0)
    {
        let norm =
            unwrapped_expr_text(parsed, right, text).unwrap_or_else(|| r_txt.trim().to_owned());
        out.push((l_txt.trim().to_owned(), r_txt.trim().to_owned(), norm));
    }
    if is_simple_subject_expr(parsed, right)
        && is_provably_pure_operand(parsed, right, text, 0)
        && is_provably_pure_operand(parsed, left, text, 0)
    {
        let norm =
            unwrapped_expr_text(parsed, left, text).unwrap_or_else(|| l_txt.trim().to_owned());
        out.push((r_txt.trim().to_owned(), l_txt.trim().to_owned(), norm));
    }
    out
}

fn is_simple_subject_expr(parsed: &ParsedFile, mut expr_id: ExpressionId) -> bool {
    let exprs = parsed.ast().expressions();
    for _ in 0..8 {
        let Ok(node) = exprs.get(expr_id) else {
            return false;
        };
        match *node.payload() {
            Expression::Name | Expression::This => return true,
            Expression::Group { expression } => expr_id = expression,
            Expression::Member {
                receiver,
                safe: false,
                ..
            } => expr_id = receiver,
            _ => return false,
        }
    }
    false
}

fn render_arm_body(
    parsed: &ParsedFile,
    stmt_id: StatementId,
    text: &str,
    arm_indent: &str,
    nl: &str,
) -> Option<String> {
    let stmts = parsed.ast().statements();
    let stmt_node = stmts.get(stmt_id).ok()?;
    if let Statement::ControlBody { elements } = stmt_node.payload()
        && let [single] = elements.as_slice()
        && let Ok(inner_stmt) = stmts.get(*single)
        && let Statement::Expression { expression } = *inner_stmt.payload()
        && let Ok(expr_node) = parsed.ast().expressions().get(expression)
        && let Some(expr_txt) = text.get(expr_node.span().start()..expr_node.span().end())
        && !expr_txt.contains('\n')
    {
        return Some(expr_txt.trim().to_owned());
    }
    let raw = text.get(stmt_node.span().start()..stmt_node.span().end())?;
    let mut lines = raw.lines();
    let first = lines.next()?;
    let mut out = first.to_owned();
    for line in lines {
        out.push_str(nl);
        if !line.trim().is_empty() {
            out.push_str("    ");
        }
        out.push_str(line);
    }
    let _ = arm_indent;
    Some(out)
}

pub(super) fn line_indent(text: &str, offset: usize) -> &str {
    let bytes = text.as_bytes();
    let mut line_start = offset;
    while line_start > 0 && bytes[line_start - 1] != b'\n' {
        line_start -= 1;
    }
    let mut indent_end = line_start;
    while indent_end < bytes.len() && (bytes[indent_end] == b' ' || bytes[indent_end] == b'\t') {
        indent_end += 1;
    }
    &text[line_start..indent_end]
}

#[derive(Default)]
struct BranchNarrowingGuards {
    names: BTreeSet<String>,
    /// 直接受测试的名字；字段与调用结果在 `if` 分支体内本来就不收窄。
    direct: BTreeSet<String>,
    /// `this` 直接受测试；分支体可以裸写收窄后的载荷名，无法按名字判断是否依赖收窄。
    direct_this: bool,
    has_unknown_or_this: bool,
}

/// 无主题 `when` 不会把前驱分支的否定判空/类型收窄传播到后续分支条件或分支体，
/// 因此只要前驱条件对某绑定执行判空或 `is`/`!is` 测试且后续分支引用该绑定，便禁止转换。
/// 它同样不在分支体内收窄自身条件测试过的名字；条件内部的后续合取项不受影响。
fn subjectless_when_breaks_branch_narrowing(
    parsed: &ParsedFile,
    branches: &[(ExpressionId, StatementId)],
    final_else: Option<StatementId>,
    text: &str,
) -> bool {
    let exprs = parsed.ast().expressions();
    let stmts = parsed.ast().statements();
    let mut accumulated = BranchNarrowingGuards::default();

    for (idx, &(cond_id, body_stmt)) in branches.iter().enumerate() {
        if idx > 0 {
            let cond_span = exprs.get(cond_id).ok().map(|n| n.span());
            let body_span = stmts.get(body_stmt).ok().map(|n| n.span());
            if cond_span.is_some_and(|s| span_references_guarded(parsed, s, text, &accumulated))
                || body_span.is_some_and(|s| span_references_guarded(parsed, s, text, &accumulated))
            {
                return true;
            }
        }
        let mut own = BranchNarrowingGuards::default();
        collect_narrowing_guards(parsed, cond_id, text, 0, &mut own);
        if own.direct_this {
            return true;
        }
        let direct = BranchNarrowingGuards {
            names: own.direct,
            ..Default::default()
        };
        if stmts
            .get(body_stmt)
            .is_ok_and(|node| span_references_guarded(parsed, node.span(), text, &direct))
        {
            return true;
        }
        accumulated.names.extend(own.names);
        accumulated.has_unknown_or_this |= own.has_unknown_or_this;
    }

    if let Some(else_stmt) = final_else
        && let Ok(else_node) = stmts.get(else_stmt)
        && span_references_guarded(parsed, else_node.span(), text, &accumulated)
    {
        return true;
    }
    false
}

/// 可能不正常完成的分支使其后代码只在条件的另一侧可达，被测试的绑定因此收窄；`when` 不保证
/// 传播该事实。其后（直到所在函数体末尾）仍引用这些绑定时禁止转换。
fn early_exit_narrows_following_code(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    root_span: Span,
    branches: &[(ExpressionId, StatementId)],
    final_else: Option<StatementId>,
    text: &str,
) -> bool {
    let exits = branches
        .iter()
        .map(|&(_, body)| body)
        .chain(final_else)
        .any(|body| {
            contains_exit(typed, parsed, source_unit, body)
                || branch_never_completes(typed, parsed, source_unit, body)
        });
    if !exits {
        return false;
    }
    let mut guards = BranchNarrowingGuards::default();
    for &(condition, _) in branches {
        collect_narrowing_guards(parsed, condition, text, 0, &mut guards);
    }
    // 收窄可穿过内层块继续生效，因此取包含该 `if` 的最外层函数体。
    let body_end = parsed
        .ast()
        .statements()
        .iter()
        .map(|(_, node)| node.span())
        .filter(|span| {
            span.source_id() == root_span.source_id()
                && span.start() <= root_span.start()
                && root_span.end() <= span.end()
        })
        .map(|span| span.end())
        .max()
        .unwrap_or(root_span.end());
    if !guards.has_unknown_or_this && guards.names.is_empty() {
        return false;
    }
    parsed.ast().expressions().iter().any(|(_, node)| {
        let span = node.span();
        if span.source_id() != root_span.source_id()
            || span.start() < root_span.end()
            || span.end() > body_end
        {
            return false;
        }
        if guards.has_unknown_or_this {
            return true;
        }
        matches!(node.payload(), Expression::Name)
            && text
                .get(span.start()..span.end())
                .map(str::trim)
                .is_some_and(|name| guards.names.contains(name))
    })
}

/// 分支内（不含嵌套 lambda 自身）是否有跳转、`Nothing` 表达式或 `loop`。
/// 它们可以藏在 initializer、实参或嵌套 `when` 中，逐一证明是否必经不值得，一律视为可能退出。
fn contains_exit(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    branch: StatementId,
) -> bool {
    let ast = parsed.ast();
    let Ok(branch) = ast.statements().get(branch) else {
        return true;
    };
    let branch = branch.span();
    let within = |outer: Span, inner: Span| {
        outer.source_id() == inner.source_id()
            && outer.start() <= inner.start()
            && inner.end() <= outer.end()
    };
    let mut exits: Vec<_> = ast
        .statements()
        .iter()
        .filter(|(_, node)| matches!(node.payload(), Statement::Loop { .. }))
        .map(|(_, node)| node.span())
        .filter(|&span| within(branch, span))
        .collect();
    let mut lambdas = Vec::new();
    for (id, node) in ast.expressions().iter() {
        if !within(branch, node.span()) {
            continue;
        }
        match node.payload() {
            Expression::Return { .. } | Expression::Break { .. } | Expression::Continue { .. } => {
                exits.push(node.span());
            }
            Expression::Lambda { .. } => lambdas.push(node.span()),
            _ if typed
                .expression_type(UnitExpressionId::new(source_unit, id))
                .is_some_and(|ty| {
                    typed.types().get(ty) == Some(&UnitTypeKind::Builtin(BuiltinType::Nothing))
                }) =>
            {
                exits.push(node.span());
            }
            _ => {}
        }
    }
    exits
        .iter()
        .any(|&exit| !lambdas.iter().any(|&lambda| within(lambda, exit)))
}

/// 分支顺序执行时是否会在某个元素处离开；类型未知时保守返回 `true`。
fn branch_never_completes(
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    statement: StatementId,
) -> bool {
    let Ok(node) = parsed.ast().statements().get(statement) else {
        return true;
    };
    match node.payload() {
        Statement::Expression { expression } => matches!(
            typed
                .expression_type(UnitExpressionId::new(source_unit, *expression))
                .and_then(|ty| typed.types().get(ty)),
            None | Some(UnitTypeKind::Builtin(BuiltinType::Nothing) | UnitTypeKind::Error)
        ),
        Statement::Block { elements } | Statement::ControlBody { elements } => elements
            .iter()
            .any(|&element| branch_never_completes(typed, parsed, source_unit, element)),
        _ => false,
    }
}

fn span_references_guarded(
    parsed: &ParsedFile,
    span: Span,
    text: &str,
    guards: &BranchNarrowingGuards,
) -> bool {
    if guards.has_unknown_or_this {
        return true;
    }
    if guards.names.is_empty() {
        return false;
    }
    parsed.ast().expressions().iter().any(|(_, node)| {
        let s = node.span();
        if s.source_id() != span.source_id() || s.start() < span.start() || s.end() > span.end() {
            return false;
        }
        match node.payload() {
            Expression::Name => text
                .get(s.start()..s.end())
                .map(str::trim)
                .is_some_and(|name| guards.names.contains(name)),
            _ => false,
        }
    })
}

fn collect_narrowing_guards(
    parsed: &ParsedFile,
    expr_id: ExpressionId,
    text: &str,
    depth: usize,
    out: &mut BranchNarrowingGuards,
) {
    if depth >= 32 {
        out.has_unknown_or_this = true;
        return;
    }
    let Ok(node) = parsed.ast().expressions().get(expr_id) else {
        out.has_unknown_or_this = true;
        return;
    };
    match *node.payload() {
        Expression::Group { expression }
        | Expression::Prefix {
            operator: PrefixOperator::Not,
            operand: expression,
            ..
        } => collect_narrowing_guards(parsed, expression, text, depth + 1, out),
        Expression::TypeTest { expression, .. } => {
            record_guard_root(parsed, expression, text, depth + 1, out);
        }
        Expression::Binary {
            left,
            operator: BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr,
            right,
            ..
        } => {
            collect_narrowing_guards(parsed, left, text, depth + 1, out);
            collect_narrowing_guards(parsed, right, text, depth + 1, out);
        }
        Expression::Binary {
            left,
            operator: BinaryOperator::Equal | BinaryOperator::NotEqual,
            right,
            ..
        } => {
            let l_null = is_null_lit(parsed, left);
            let r_null = is_null_lit(parsed, right);
            if l_null && !r_null {
                record_guard_root(parsed, right, text, depth + 1, out);
            } else if r_null && !l_null {
                record_guard_root(parsed, left, text, depth + 1, out);
            } else {
                collect_narrowing_guards(parsed, left, text, depth + 1, out);
                collect_narrowing_guards(parsed, right, text, depth + 1, out);
            }
        }
        _ => {}
    }
}

fn record_guard_root(
    parsed: &ParsedFile,
    mut expr_id: ExpressionId,
    text: &str,
    depth: usize,
    out: &mut BranchNarrowingGuards,
) {
    let mut through_member = false;
    for _ in depth..32 {
        let Ok(node) = parsed.ast().expressions().get(expr_id) else {
            out.has_unknown_or_this = true;
            return;
        };
        match *node.payload() {
            Expression::Group { expression } => expr_id = expression,
            Expression::Member { receiver, .. } => {
                through_member = true;
                expr_id = receiver;
            }
            Expression::Name => {
                if let Some(name) = text.get(node.span().start()..node.span().end()) {
                    out.names.insert(name.trim().to_owned());
                    if !through_member {
                        out.direct.insert(name.trim().to_owned());
                    }
                } else {
                    out.has_unknown_or_this = true;
                }
                return;
            }
            ref other => {
                out.direct_this |= !through_member && matches!(other, Expression::This);
                out.has_unknown_or_this = true;
                return;
            }
        }
    }
    out.has_unknown_or_this = true;
}

fn is_null_lit(parsed: &ParsedFile, mut expr_id: ExpressionId) -> bool {
    for _ in 0..32 {
        let Ok(node) = parsed.ast().expressions().get(expr_id) else {
            return false;
        };
        match *node.payload() {
            Expression::Group { expression } => expr_id = expression,
            Expression::Literal(LiteralKind::Null) => return true,
            _ => return false,
        }
    }
    false
}
