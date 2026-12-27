//! K02（ADR-0050 阶段 A：直线局部与整值移出）多错误顺序、历史移动点标签与公开清理事实只读对照。
//!
//! 严格维持 ADR-0048 只读边界：不修改任何前端诊断或 lowering facts，仅在单块直线 MoveOnly
//! 切片上并行运行 `linear_flow_binding_diagnostics` 与 `cleanup::dag_flags`，并与前端公开产物逐项核对。
mod declarations;
mod divergence;

use super::{FrontendDiag, collect_frontend_diags, expected_frontend_code};
use crate::{
    name_resolution::{
        CompilationUnitNames, SourceUnit, SourceUnitInput, SourceUnitInputKey, SourceUnitKey,
        SymbolKind, UnitSymbolId,
    },
    ownership_checking::{CompilationUnitOwnership, UnitDropTarget},
    source::{SourceId, SourceMap},
    type_checking::CompilationUnitTypes,
};
use lang_frontend_kernel::{
    Failure,
    cleanup::{checked_flow_flags, dag_flags, flow_flags},
    input::{LocalId, Root, TypeClass},
    ownership::{
        LinearRejection, flow_diagnostics, flow_diagnostics_with_quiet,
        linear_flow_binding_diagnostics,
    },
};

use super::super::{Projection, project_function, source::Source};
use declarations::Declarations;
use std::collections::HashMap;

/// 单个顶层函数的 K02 多错与清理影子对照结论。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum K02Outcome {
    /// 双方拒绝，且逐条诊断的数量、顺序、完整主区间、映射诊断码及冲突/先前移动标签全部一致。
    AgreeDiagnostics {
        /// 对齐的语义拒绝条数。
        rejected_count: usize,
    },
    /// 双方接受，且内核 `cleanup::dag_flags` 与前端公开 `UnitDropFact` 的具名释放身份和词法逆序一致。
    AgreeAcceptedAndCleanup {
        /// 词法资源（`LexicalResource`）在作用域离域、覆盖及返回处的析构数量。
        lexical_drops: usize,
        /// 纯移动槽的立即释放数量。单块按次计数，多块或闭包按不同符号计数。
        immediate_releases: usize,
    },
    /// 双方均接受本函数且内核 `dag_flags` 成功，但同编译单元存在其他函数报错或 deferred codegen facts 导致前端未产出公开 `drops()`。
    AgreeAcceptedWithoutUnitDrops,
    /// 前端与内核对接受/拒绝的判定不一致。
    VerdictDiffers {
        /// 内核是否拒绝。
        kernel_rejected: bool,
        /// 前端是否拒绝。
        frontend_rejected: bool,
    },
    /// 双方均拒绝，但语义拒绝总数不一致。
    DiagnosticCountDiffers {
        /// 内核拒绝条数。
        kernel: usize,
        /// 前端拒绝条数。
        frontend: usize,
    },
    /// 第 `index` 条拒绝的诊断码或完整主区间 `(start, end)` 不一致。
    DiagnosticOrderOrSpanDiffers {
        /// 首个不匹配的诊断序号（0-based）。
        index: usize,
        /// 内核映射后的 `(code, start, end)`。
        kernel: (String, usize, usize),
        /// 前端实际的 `(code, start, end)`。
        frontend: (String, usize, usize),
    },
    /// 第 `index` 条拒绝的冲突来源、历史移动点或所选形参标签不符合预期。
    DiagnosticLabelDiffers {
        /// 首个不匹配的诊断序号（0-based）。
        index: usize,
        /// 诊断码。
        code: String,
        /// 对照期望的次级标签区间 `(start, end)`。
        expected_label: (usize, usize),
        /// 前端实际提供的次级标签区间列表。核对形参时仅列出同一声明文件内符合角色的标签。
        frontend_labels: Vec<(usize, usize)>,
    },
    /// 双方均接受，但内核清理计划与前端公开 `UnitDropFact` 的具名符号、单块释放次数或词法逆序不一致。
    CleanupDiffers {
        /// 内核预测的词法返回析构符号序列（逆声明序）。
        kernel_lexical: Vec<UnitSymbolId>,
        /// 前端公开 `UnitDropFact` 中属于本函数跟踪词法资源的符号序列。
        frontend_lexical: Vec<UnitSymbolId>,
        /// 内核预测的纯移动槽释放符号，排序后单块保留重复项，多块或闭包去重。
        kernel_immediate: Vec<UnitSymbolId>,
        /// 前端公开 `UnitDropFact` 中的纯移动槽符号，按与内核相同的规则整理。
        frontend_immediate: Vec<UnitSymbolId>,
    },
    /// 投影成功但内核报告输入无效。
    KernelFailed {
        /// 内核失败原因。
        reason: String,
    },
    /// 超出 K02 直线 MoveOnly 切片（如多块控制流、lambda、借用局部、无跟踪槽等），不作判定。
    OutOfK02Scope {
        /// 范围外原因。
        reason: String,
    },
    /// 前端只报告了自身不支持的写法，不作判定。
    FrontendUnsupported,
}

impl K02Outcome {
    /// 是否属于 K02 分歧。
    #[must_use]
    pub const fn is_divergence(&self) -> bool {
        matches!(
            self,
            Self::VerdictDiffers { .. }
                | Self::DiagnosticCountDiffers { .. }
                | Self::DiagnosticOrderOrSpanDiffers { .. }
                | Self::DiagnosticLabelDiffers { .. }
                | Self::CleanupDiffers { .. }
                | Self::KernelFailed { .. }
        )
    }
}

/// 单个用户顶层函数的 K02 影子对照记录。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct K02ShadowFunction {
    /// 所在源文件。
    pub source: SourceId,
    /// 函数名。
    pub name: String,
    /// 函数声明起点字节。无法信任解析输入时定位到声明名。
    pub start: usize,
    /// 函数声明终点字节（不含）。
    pub end: usize,
    /// K02 对照结论。
    pub outcome: K02Outcome,
}

/// 对 `user` 中的全部顶层函数执行 K02 多错误与公开清理轨迹只读对照。
/// 跨轮产物或请求文件的解析输入不唯一、不匹配时，报告内部失败，不执行投影。
#[must_use]
pub fn k02_shadow_compare(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &CompilationUnitNames,
    typed: &CompilationUnitTypes,
    user: &[SourceId],
    owned: &CompilationUnitOwnership,
) -> Vec<K02ShadowFunction> {
    // 同一个索引可多次分析，声明位置和局部编号相同不代表产物兼容。
    let compatible =
        owned.matches_raw_types(typed) && typed.signatures().is_compatible_with_names(names);
    let mut requested = HashMap::with_capacity(user.len());
    for (order, &id) in user.iter().enumerate() {
        requested.entry(id).or_insert_with(|| (order, Vec::new()));
    }
    for input in inputs {
        if let Some((_, files)) = requested.get_mut(&input.source_id()) {
            files.push(input);
        }
    }
    let index = names.index();
    let mut rows = Vec::new();
    let mut sites = HashMap::new();
    for decl in index.declarations() {
        if decl.kind() != SymbolKind::Function {
            continue;
        }
        let Some(unit) = index.source_units().get(decl.source_unit().index()) else {
            continue;
        };
        let source = unit.source_id();
        let Some((_, files)) = requested.get(&source) else {
            continue;
        };
        let parsed = match files.as_slice() {
            [input]
                if input.key() == indexed_source_key(unit)
                    && input.parsed().source_id() == source =>
            {
                Some(input.parsed())
            }
            _ => None,
        };
        let parsed = parsed
            .filter(|file| file.roots().contains(&decl.root()))
            .and_then(|file| {
                let ast = file.ast();
                ast.items()
                    .get(decl.root())
                    .ok()
                    .map(|node| (ast, node.span()))
            });
        let span = parsed.map_or(decl.name_span(), |(_, span)| span);
        let (start, end) = (span.start(), span.end());
        let outcome = match parsed {
            None => K02Outcome::KernelFailed {
                reason: "missing, duplicate or mismatched source input".into(),
            },
            Some(_) if !compatible => K02Outcome::KernelFailed {
                reason: "incompatible name, type or ownership analysis".into(),
            },
            Some((ast, _)) => match sources.source_text(source) {
                Ok(text) => compare_projection(
                    project_function(text, ast, names, typed, decl),
                    &collect_frontend_diags(owned.diagnostics(), source, start, end),
                    owned,
                    sites.entry(decl.source_unit()).or_insert_with(|| {
                        Declarations::new(&Source {
                            ast,
                            names,
                            typed,
                            unit: decl.source_unit(),
                        })
                    }),
                ),
                Err(error) => K02Outcome::KernelFailed {
                    reason: error.to_string(),
                },
            },
        };
        rows.push(K02ShadowFunction {
            source,
            name: decl.name().to_owned(),
            start,
            end,
            outcome,
        });
    }
    rows.sort_by_key(|f| (requested[&f.source].0, f.start));
    rows
}

// 借用现有索引中的来源键，不重新索引或推断项目依赖。
fn indexed_source_key(unit: &SourceUnit) -> SourceUnitInputKey<'_> {
    match unit.key() {
        SourceUnitKey::MemoryDocument => SourceUnitInputKey::MemoryDocument,
        SourceUnitKey::Rooted { root, logical_path } => SourceUnitInputKey::Rooted {
            project: unit.project_name(),
            root_identity: root.as_str(),
            logical_path: logical_path.as_str(),
        },
    }
}

fn compare_projection(
    projection: Result<Projection, String>,
    inside: &[FrontendDiag],
    owned: &CompilationUnitOwnership,
    declarations: &Declarations,
) -> K02Outcome {
    let rejects: Vec<&FrontendDiag> = inside.iter().filter(|d| !d.unsupported).collect();
    if !inside.is_empty() && rejects.is_empty() {
        return K02Outcome::FrontendUnsupported;
    }
    let projection = match projection {
        Ok(projection) => projection,
        Err(reason) => return K02Outcome::OutOfK02Scope { reason },
    };
    if projection.tracked == 0 {
        return K02Outcome::OutOfK02Scope {
            reason: "k02: no tracked move-only locals".into(),
        };
    }
    if !projection.lambdas.is_empty() || !projection.return_errors.is_empty() {
        if rejects.is_empty() && projection.return_errors.is_empty() {
            return compare_multi_block_accepted(&projection, owned);
        }
        return match collect_projection_diagnostics(&projection) {
            Ok(errors) => compare_multi_diagnostics(&errors, &rejects, None),
            Err(Failure::Unsupported(reason)) => K02Outcome::OutOfK02Scope {
                reason: reason.to_owned(),
            },
            Err(Failure::Invalid(reason)) => K02Outcome::KernelFailed {
                reason: format!("invalid: {reason}"),
            },
            Err(Failure::Reject { code, .. }) => K02Outcome::KernelFailed {
                reason: format!("unexpected direct reject: {code}"),
            },
        };
    }
    // 本投影仅在 declare 为新局部生成 Transfer。对已有目标的赋值使用 ReplaceFrom。
    let kernel_errors = match linear_flow_binding_diagnostics(&projection.input) {
        Ok(errors) => errors,
        Err(Failure::Unsupported("linear diagnostics require one returning block")) => {
            if rejects.is_empty() {
                return compare_multi_block_accepted(&projection, owned);
            }
            match flow_diagnostics(&projection.input) {
                Ok(errors) => errors,
                Err(Failure::Unsupported(reason)) => {
                    return K02Outcome::OutOfK02Scope {
                        reason: reason.to_owned(),
                    };
                }
                Err(Failure::Invalid(reason)) => {
                    return K02Outcome::KernelFailed {
                        reason: format!("invalid: {reason}"),
                    };
                }
                Err(Failure::Reject { code, .. }) => {
                    return K02Outcome::KernelFailed {
                        reason: format!("unexpected direct reject: {code}"),
                    };
                }
            }
        }
        Err(Failure::Unsupported(reason)) => {
            return K02Outcome::OutOfK02Scope {
                reason: reason.to_owned(),
            };
        }
        Err(Failure::Invalid(reason)) => {
            return K02Outcome::KernelFailed {
                reason: format!("invalid: {reason}"),
            };
        }
        Err(Failure::Reject { code, .. }) => {
            return K02Outcome::KernelFailed {
                reason: format!("unexpected direct reject: {code}"),
            };
        }
    };

    if !kernel_errors.is_empty() || !rejects.is_empty() {
        let single = (projection.input.blocks.len() == 1).then_some(declarations);
        return compare_multi_diagnostics(&kernel_errors, &rejects, single);
    }

    let plan = match dag_flags(&projection.input).or_else(|err| match err {
        Failure::Unsupported(_) => checked_flow_flags(&projection.input),
        other => Err(other),
    }) {
        Ok(plan) => plan,
        Err(Failure::Unsupported(reason)) => {
            return K02Outcome::OutOfK02Scope {
                reason: format!("cleanup: {reason}"),
            };
        }
        Err(Failure::Invalid(reason)) => {
            return K02Outcome::KernelFailed {
                reason: format!("cleanup invalid: {reason}"),
            };
        }
        Err(Failure::Reject { code, .. }) => {
            return K02Outcome::KernelFailed {
                reason: format!("cleanup unexpected reject: {code}"),
            };
        }
    };

    if !owned.diagnostics().is_empty() || owned.has_deferred_facts() {
        return K02Outcome::AgreeAcceptedWithoutUnitDrops;
    }

    compare_cleanup(&projection, &plan, owned, declarations)
}

/// 递归收集带 lambda 体与借用返回来源错误的完整多错误列表，按前端捕获跳过规则、静音循环回边
/// （SPEC-0996）与源码次序对齐。
fn collect_projection_diagnostics(
    projection: &Projection,
) -> Result<Vec<LinearRejection>, Failure> {
    let mut quiet: Vec<usize> = projection
        .return_errors
        .iter()
        .flat_map(|error| error.loops.iter().copied())
        .collect();
    let mut lambda_bodies = Vec::with_capacity(projection.lambdas.len());
    for lambda in &projection.lambdas {
        let body = collect_projection_diagnostics(&lambda.projection)?;
        if !body.is_empty() {
            quiet.extend_from_slice(&lambda.loops);
        }
        lambda_bodies.push(body);
    }

    let mut outer = if projection.input.locals.is_empty() {
        Vec::new()
    } else {
        flow_diagnostics_with_quiet(&projection.input, &quiet)?
    };

    for err in &mut outer {
        if let Some(pair) = &projection.selected_conflicts
            && let Failure::Reject {
                code: c1,
                local: l1,
                span: s1,
                conflict: f1,
            } = pair[1]
            && err.code == c1
            && err.local == l1
            && err.span == s1
            && err.conflict == f1
            && let Failure::Reject {
                code: c0,
                local: l0,
                span: s0,
                conflict: f0,
            } = pair[0]
        {
            err.code = c0;
            err.local = l0;
            err.span = s0;
            err.conflict = f0;
        }
        if err.code == "CLOSURE_ESCAPE"
            && let Some((at, formed)) = projection.selected_escape
            && at == err.span
        {
            err.conflict = Some(formed);
        }
        if matches!(err.code, "LOAN_UNAVAILABLE" | "LOAN_CONFLICT")
            && let Some((_, _, full)) = projection
                .field_reads
                .iter()
                .find(|(root, at, _)| *root == err.local && *at == err.span)
        {
            err.span = *full;
        }
    }
    if let Some((at, _)) = projection.selected_escape {
        let mut kept_selected_escape = false;
        outer.retain(|err| {
            if err.code == "CLOSURE_ESCAPE" && err.span == at {
                if kept_selected_escape {
                    return false;
                }
                kept_selected_escape = true;
            }
            true
        });
    }

    let failed_captures: Vec<_> = outer
        .iter()
        .filter(|e| {
            matches!(
                e.code,
                "MOVE_UNAVAILABLE"
                    | "LOAN_UNAVAILABLE"
                    | "LOAN_CONFLICT"
                    | "MOVE_BORROWED"
                    | "ILLEGAL_OWNED_CAPTURE"
            )
        })
        .map(|e| e.span)
        .collect();

    let mut all = outer;
    for (lambda, body) in projection.lambdas.iter().zip(lambda_bodies) {
        let skipped = !lambda.looped
            && failed_captures
                .iter()
                .any(|at| lambda.formed.start <= at.start && at.end <= lambda.formed.end);
        if !skipped {
            all.extend(body);
        }
    }

    for ret_err in &projection.return_errors {
        if let Failure::Reject {
            code,
            local,
            span,
            conflict,
        } = ret_err.failure
        {
            all.push(LinearRejection {
                statement: usize::MAX,
                code,
                local,
                span,
                conflict,
                prior_move: None,
            });
        }
    }

    all.sort_by_key(|e| (e.span.start, e.span.end, e.code));
    Ok(all)
}

/// 逐条核对 K02 直线流的多错误列表：总数、顺序、完整主区间、诊断码以及冲突/先前移动标签。
fn compare_multi_diagnostics(
    kernel_errors: &[LinearRejection],
    frontend_rejects: &[&FrontendDiag],
    single: Option<&Declarations>,
) -> K02Outcome {
    if kernel_errors.is_empty() != frontend_rejects.is_empty() {
        return K02Outcome::VerdictDiffers {
            kernel_rejected: !kernel_errors.is_empty(),
            frontend_rejected: !frontend_rejects.is_empty(),
        };
    }
    if kernel_errors.len() != frontend_rejects.len() {
        return K02Outcome::DiagnosticCountDiffers {
            kernel: kernel_errors.len(),
            frontend: frontend_rejects.len(),
        };
    }
    for (index, (k, f)) in kernel_errors
        .iter()
        .zip(frontend_rejects.iter())
        .enumerate()
    {
        let Some(expected_code) = expected_frontend_code(k.code) else {
            return K02Outcome::DiagnosticOrderOrSpanDiffers {
                index,
                kernel: (k.code.to_owned(), k.span.start, k.span.end),
                frontend: (f.code.clone(), f.start, f.end),
            };
        };
        if f.code != expected_code || f.start != k.span.start || f.end != k.span.end {
            return K02Outcome::DiagnosticOrderOrSpanDiffers {
                index,
                kernel: (expected_code.to_owned(), k.span.start, k.span.end),
                frontend: (f.code.clone(), f.start, f.end),
            };
        }
        for label in [k.conflict, k.prior_move].into_iter().flatten() {
            let expected = (label.start, label.end);
            let matches = if k.prior_move == Some(label) {
                f.prior_move == Some(expected)
            } else {
                f.labels.contains(&expected)
            };
            if !matches {
                return K02Outcome::DiagnosticLabelDiffers {
                    index,
                    code: expected_code.to_owned(),
                    expected_label: expected,
                    frontend_labels: f.labels.clone(),
                };
            }
        }
        if matches!(k.code, "MOVE_UNAVAILABLE" | "LOAN_UNAVAILABLE")
            && let Some(difference) =
                single.and_then(|sites| sites.parameter_difference(index, k.span, f))
        {
            return difference;
        }
    }
    K02Outcome::AgreeDiagnostics {
        rejected_count: kernel_errors.len(),
    }
}

fn symbol_of(projection: &Projection, local: LocalId) -> Option<UnitSymbolId> {
    projection
        .symbols
        .iter()
        .find_map(|&(sym, id)| (id == local).then_some(sym))
}

fn compare_cleanup(
    projection: &Projection,
    plan: &lang_frontend_kernel::cleanup::FlowFlagPlan,
    owned: &CompilationUnitOwnership,
    declarations: &Declarations,
) -> K02Outcome {
    // 两侧都依赖这张映射。若同时跳过无符号的清理，缺证会被误报成一致。
    // 只约束已接受的单块：借用代理没有所有权，匿名逃逸在诊断阶段已拒绝。
    let invalid = || K02Outcome::KernelFailed {
        reason: "cleanup: invalid single-block symbol mapping".into(),
    };
    let locals = &projection.input.locals;
    let mut by_local = vec![None; locals.len()];
    let mut by_symbol = HashMap::with_capacity(projection.symbols.len());
    for &(symbol, local) in &projection.symbols {
        let Some(slot) = by_local.get_mut(local) else {
            return invalid();
        };
        if slot.replace(symbol).is_some() || by_symbol.insert(symbol, local).is_some() {
            return invalid();
        }
    }
    if locals
        .iter()
        .zip(&by_local)
        .any(|(local, symbol)| local.root == Root::Owned && symbol.is_none())
    {
        return invalid();
    }

    if !declarations.matches(&projection.input, &by_local) {
        return K02Outcome::KernelFailed {
            reason: "cleanup: symbol does not match its declaration".into(),
        };
    }
    let entry = projection.input.entry;
    let mut lexical_events: Vec<_> = plan
        .overwrites
        .iter()
        .chain(&plan.storage_ends)
        .filter(|&(&(block, _), _)| block == entry)
        .map(|(&(_, stmt), slot)| (stmt, slot))
        .collect();
    lexical_events.sort_by_key(|&(stmt, _)| stmt);
    let mut kernel_lexical = Vec::new();
    for slot in lexical_events
        .into_iter()
        .map(|(_, slot)| slot)
        .chain(plan.returns.get(&entry).into_iter().flatten())
    {
        let Some(&Some(symbol)) = by_local.get(slot.owner) else {
            return invalid();
        };
        kernel_lexical.push(symbol);
    }
    let mut kernel_immediate = Vec::new();
    for slot in plan
        .immediate
        .overwrites
        .values()
        .chain(plan.immediate.storage_ends.values())
        .chain(plan.immediate.returns.get(&entry).into_iter().flatten())
    {
        let Some(&Some(symbol)) = by_local.get(slot.owner) else {
            return invalid();
        };
        kernel_immediate.push(symbol);
    }
    // 纯移动值可在最后使用后提前释放。单块按符号比较次数，同槽重建不能合并。
    kernel_immediate.sort_unstable();

    let mut frontend_lexical = Vec::new();
    let mut frontend_immediate = Vec::new();
    for drop in owned.drops() {
        let UnitDropTarget::Named(sym) = drop.target() else {
            continue;
        };
        let Some(&local) = by_symbol.get(&sym) else {
            continue;
        };
        if projection.input.locals[local].root != Root::Owned {
            continue;
        }
        match projection.input.types[projection.input.locals[local].ty] {
            TypeClass::LexicalResource => frontend_lexical.push(sym),
            TypeClass::PureMoveOnly => frontend_immediate.push(sym),
            _ => {}
        }
    }
    frontend_immediate.sort_unstable();

    if kernel_lexical != frontend_lexical || kernel_immediate != frontend_immediate {
        return K02Outcome::CleanupDiffers {
            kernel_lexical,
            frontend_lexical,
            kernel_immediate,
            frontend_immediate,
        };
    }

    K02Outcome::AgreeAcceptedAndCleanup {
        lexical_drops: kernel_lexical.len(),
        immediate_releases: kernel_immediate.len(),
    }
}

/// 多块且前端接受的函数：先用 `check_flow_in_evaluation_order` 验证接受结论一致，
/// 再用 `dag_flags`（遇环回退 `flow_flags`）核对具名清理符号集合。
fn compare_multi_block_accepted(
    projection: &Projection,
    owned: &CompilationUnitOwnership,
) -> K02Outcome {
    match projection.check() {
        Ok(()) => {}
        Err(Failure::Reject { .. }) => {
            return K02Outcome::VerdictDiffers {
                kernel_rejected: true,
                frontend_rejected: false,
            };
        }
        Err(Failure::Unsupported(reason)) => {
            return K02Outcome::OutOfK02Scope {
                reason: reason.to_owned(),
            };
        }
        Err(Failure::Invalid(reason)) => {
            return K02Outcome::KernelFailed {
                reason: format!("invalid: {reason}"),
            };
        }
    }

    let mut kernel_lexical = Vec::new();
    let mut kernel_immediate = Vec::new();
    let mut frontend_lexical = Vec::new();
    let mut frontend_immediate = Vec::new();
    if let Err(outcome) = collect_tree_cleanup(
        projection,
        owned,
        &mut kernel_lexical,
        &mut kernel_immediate,
        &mut frontend_lexical,
        &mut frontend_immediate,
    ) {
        return outcome;
    }

    if !owned.diagnostics().is_empty() || owned.has_deferred_facts() {
        return K02Outcome::AgreeAcceptedWithoutUnitDrops;
    }

    kernel_lexical.sort_unstable();
    kernel_lexical.dedup();
    kernel_immediate.sort_unstable();
    kernel_immediate.dedup();
    frontend_lexical.sort_unstable();
    frontend_lexical.dedup();
    frontend_immediate.sort_unstable();
    frontend_immediate.dedup();

    if kernel_lexical != frontend_lexical || kernel_immediate != frontend_immediate {
        return K02Outcome::CleanupDiffers {
            kernel_lexical,
            frontend_lexical,
            kernel_immediate,
            frontend_immediate,
        };
    }

    K02Outcome::AgreeAcceptedAndCleanup {
        lexical_drops: kernel_lexical.len(),
        immediate_releases: kernel_immediate.len(),
    }
}

fn collect_tree_cleanup(
    projection: &Projection,
    owned: &CompilationUnitOwnership,
    kernel_lexical: &mut Vec<UnitSymbolId>,
    kernel_immediate: &mut Vec<UnitSymbolId>,
    frontend_lexical: &mut Vec<UnitSymbolId>,
    frontend_immediate: &mut Vec<UnitSymbolId>,
) -> Result<(), K02Outcome> {
    if !projection.input.locals.is_empty() {
        let plan = dag_flags(&projection.input)
            .or_else(|err| match err {
                Failure::Unsupported(_) => flow_flags(&projection.input),
                other => Err(other),
            })
            .or_else(|err| match err {
                Failure::Unsupported(_) => checked_flow_flags(&projection.input),
                other => Err(other),
            })
            .map_err(|err| match err {
                Failure::Unsupported(reason) => K02Outcome::OutOfK02Scope {
                    reason: format!("cleanup: {reason}"),
                },
                Failure::Invalid(reason) => K02Outcome::KernelFailed {
                    reason: format!("cleanup invalid: {reason}"),
                },
                Failure::Reject { code, .. } => K02Outcome::KernelFailed {
                    reason: format!("cleanup unexpected reject: {code}"),
                },
            })?;

        // 发散边只为闭合图而模拟返回。先前真实离域和覆盖仍生效；纯内存值
        // 若不再被调用或活动借用持有，可在发散前提前释放。这里仍只核对符号集合。
        let exits = divergence::Exits::new(projection);
        for (immediate, overwrites, storage, returns, out) in [
            (
                false,
                &plan.overwrites,
                &plan.storage_ends,
                &plan.returns,
                &mut *kernel_lexical,
            ),
            (
                true,
                &plan.immediate.overwrites,
                &plan.immediate.storage_ends,
                &plan.immediate.returns,
                &mut *kernel_immediate,
            ),
        ] {
            let ends = storage.iter().filter_map(|(&(block, i), slot)| {
                exits
                    .includes(block, Some(i), immediate, slot.owner)
                    .then_some(slot)
            });
            let returns = returns.iter().flat_map(|(&block, slots)| {
                let exits = &exits;
                slots
                    .iter()
                    .filter(move |slot| exits.includes(block, None, immediate, slot.owner))
            });
            out.extend(
                overwrites
                    .values()
                    .chain(ends)
                    .chain(returns)
                    .filter(|slot| !projection.owned_captures.contains(&slot.owner))
                    .filter_map(|slot| symbol_of(projection, slot.owner)),
            );
        }

        for drop in owned.drops() {
            let UnitDropTarget::Named(sym) = drop.target() else {
                continue;
            };
            let Some(&(_, local)) = projection.symbols.iter().find(|&&(s, _)| s == sym) else {
                continue;
            };
            if projection.input.locals[local].root != Root::Owned
                || projection.owned_captures.contains(&local)
            {
                continue;
            }
            match projection.input.types[projection.input.locals[local].ty] {
                TypeClass::LexicalResource => frontend_lexical.push(sym),
                TypeClass::PureMoveOnly => frontend_immediate.push(sym),
                _ => {}
            }
        }
    }
    for lambda in &projection.lambdas {
        collect_tree_cleanup(
            &lambda.projection,
            owned,
            kernel_lexical,
            kernel_immediate,
            frontend_lexical,
            frontend_immediate,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostic::{Diagnostic, Severity, codes};
    use lang_frontend_kernel::input::Span;

    // 对照层必须核对历史移动的角色、顺序、唯一性与来源。
    #[test]
    fn prior_move_needs_its_own_first_label_before_deduplication() {
        let mut files = SourceMap::new();
        let text = "012345678901234567890123456789";
        let file = files.add_source("main.ko", text).unwrap();
        let other = files.add_source("peer.ko", text).unwrap();
        let moved = files.span(file, 10, 11).unwrap();
        let foreign = files.span(other, 10, 11).unwrap();
        let primary = files.span(file, 20, 21).unwrap();
        let catalog = codes::catalog().unwrap();
        let code = catalog.resolve(codes::USE_AFTER_MOVE).unwrap();
        let compare = |message: &str, labels: &[(crate::source::Span, &str)]| {
            let mut diag =
                Diagnostic::new(&files, Severity::Error, code, message, primary).unwrap();
            for &(span, role) in labels {
                diag.add_label(&files, span, role).unwrap();
            }
            let frontend = collect_frontend_diags(&[diag], file, 0, text.len());
            let err = linear_err(1, "MOVE_UNAVAILABLE", 20, 21, Some((10, 11)));
            compare_multi_diagnostics(&[err], &[&frontend[0]], None)
        };
        let value = "use of moved value";
        let history = "value was moved here";
        let receiver = "receiver was moved here";
        let formal = "selected parameter declared here";
        let agree = K02Outcome::AgreeDiagnostics { rejected_count: 1 };
        assert_eq!(
            compare(value, &[(moved, history), (foreign, formal)]),
            agree
        );
        assert_eq!(
            compare("use of moved this receiver", &[(moved, receiver)]),
            agree
        );
        for labels in [
            vec![(moved, formal)],
            vec![(moved, receiver)],
            vec![(foreign, history), (moved, formal)],
            vec![(foreign, formal), (moved, history)],
            vec![(moved, history), (moved, history)],
            vec![(moved, history), (foreign, history)],
        ] {
            assert!(
                matches!(
                    compare(value, &labels),
                    K02Outcome::DiagnosticLabelDiffers { index: 0, .. }
                ),
                "{labels:?}"
            );
        }
    }

    fn linear_err(
        statement: usize,
        code: &'static str,
        start: usize,
        end: usize,
        prior_move: Option<(usize, usize)>,
    ) -> LinearRejection {
        LinearRejection {
            statement,
            code,
            local: 0,
            span: Span { start, end },
            conflict: None,
            prior_move: prior_move.map(|(s, e)| Span { start: s, end: e }),
        }
    }

    fn fe_diag(start: usize, end: usize, code: &str, labels: Vec<(usize, usize)>) -> FrontendDiag {
        FrontendDiag {
            start,
            end,
            code: code.to_owned(),
            unsupported: false,
            prior_move: labels.first().copied(),
            selected_parameter: None,
            labels,
        }
    }

    #[test]
    fn fault_injection_detects_count_order_and_prior_move_label_mismatches() {
        let k = [
            linear_err(1, "MOVE_UNAVAILABLE", 20, 21, Some((10, 11))),
            linear_err(2, "MOVE_UNAVAILABLE", 30, 31, Some((10, 11))),
        ];
        let f1 = fe_diag(20, 21, "L0131", vec![(10, 11)]);
        let f2 = fe_diag(30, 31, "L0131", vec![(10, 11)]);
        assert_eq!(
            compare_multi_diagnostics(&k, &[&f1, &f2], None),
            K02Outcome::AgreeDiagnostics { rejected_count: 2 }
        );
        // 丢掉第二条前端诊断
        assert_eq!(
            compare_multi_diagnostics(&k, &[&f1], None),
            K02Outcome::DiagnosticCountDiffers {
                kernel: 2,
                frontend: 1,
            }
        );
        // 颠倒两条诊断顺序
        assert!(matches!(
            compare_multi_diagnostics(&k, &[&f2, &f1], None),
            K02Outcome::DiagnosticOrderOrSpanDiffers { index: 0, .. }
        ));
        // 篡改第二条诊断的历史移动点标签
        let f2_bad_label = fe_diag(30, 31, "L0131", vec![(99, 100)]);
        assert_eq!(
            compare_multi_diagnostics(&k, &[&f1, &f2_bad_label], None),
            K02Outcome::DiagnosticLabelDiffers {
                index: 1,
                code: "L0131".into(),
                expected_label: (10, 11),
                frontend_labels: vec![(99, 100)],
            }
        );
    }
}

#[cfg(test)]
mod immediate_tests;

#[cfg(test)]
mod identity_tests;

#[cfg(test)]
mod parameter_tests;
