//! 单块正常返回没有合流。沿实际检查次序记录每个空槽最近一次成功交付的位置。
use super::{FlowEvent, FlowPass, FlowState, validate_move_only_flow, visit_block};
use crate::{
    Failure,
    input::{Block, Edge, Input, LocalId, Op, Span},
};

/// 单块正常返回流中的一次拒绝，按检查次序记录。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinearRejection {
    /// 同区间的不同语句仍有独立身份。
    pub statement: usize,
    /// 诊断码。
    pub code: &'static str,
    /// 出错的局部。
    pub local: LocalId,
    /// 出错操作数在源码中的区间。
    pub span: Span,
    /// 关联的冲突位置，没有则为 `None`。
    pub conflict: Option<Span>,
    /// 仅在当前值已被成功交付时提供。未初始化的槽没有来源。
    pub prior_move: Option<Span>,
}

/// 按语句和实参求值顺序返回全部拒绝，失败实参不建立借用或移走值，后续实参继续检查。
/// 结构或存储错误使整次查询失败。旧的首错查询仍按源码区间选取。
pub fn linear_diagnostics(input: &Input) -> Result<Vec<LinearRejection>, Failure> {
    validate_move_only_flow(input, true)?;
    collect_linear_diagnostics(input, FlowPass::Linear)
}

/// 放宽单块多错误检查到 `check_flow` 的局部与操作集合（含 Copyable、Inout/Borrow 形参根、
/// 借用局部、两阶段 receiver、写入、分量移出、逃逸与跨线程捕获），仍要求单块正常返回。
/// 保留原有 `linear_diagnostics` 的窄切片契约不变。
pub fn linear_flow_diagnostics(input: &Input) -> Result<Vec<LinearRejection>, Failure> {
    super::validate_locals(input, true)?;
    collect_linear_diagnostics(input, FlowPass::Linear)
}

/// 仅供每条 Transfer 都初始化新局部的单块宿主。与 [`linear_diagnostics`] 同范围，
/// 移动失败仍报告来源错误，后续按新绑定已建立继续诊断，不授予清理资格。
pub fn linear_binding_diagnostics(input: &Input) -> Result<Vec<LinearRejection>, Failure> {
    validate_move_only_flow(input, true)?;
    collect_linear_diagnostics(input, FlowPass::LinearBindings)
}

/// [`linear_flow_diagnostics`] 的新局部恢复入口。宿主须满足 [`linear_binding_diagnostics`]
/// 的 Transfer 前提，覆盖已有局部必须用 ReplaceFrom。
pub fn linear_flow_binding_diagnostics(input: &Input) -> Result<Vec<LinearRejection>, Failure> {
    super::validate_locals(input, true)?;
    collect_linear_diagnostics(input, FlowPass::LinearBindings)
}

/// 宽切片多块多错误检查：在 `check_flow` 支持的完整控制流图（含分支、提前返回与循环回边）上
/// 收集全部语义拒绝，并为 `MOVE_UNAVAILABLE` / `LOAN_UNAVAILABLE` 附带唯一可达先前移动点。
/// 若遇需要联合路径见证的赋值（`needs_witness`）返回 `Unsupported`，保持窄切片入口不变。
pub fn flow_diagnostics(input: &Input) -> Result<Vec<LinearRejection>, Failure> {
    flow_diagnostics_with_quiet(input, &[])
}

/// 同 [`flow_diagnostics`]，另接受需跳过回边传播的静音循环头集合 `quiet`（SPEC-0996：当循环体
/// 内的 lambda 体或返回来源已有错误时，前端不做该循环的回边检查）。
pub fn flow_diagnostics_with_quiet(
    input: &Input,
    quiet: &[crate::input::BlockId],
) -> Result<Vec<LinearRejection>, Failure> {
    super::validate_locals(input, true)?;
    if matches!(
        input.blocks.as_slice(),
        [Block {
            edge: Edge::Return,
            ..
        }]
    ) {
        return collect_linear_diagnostics(input, FlowPass::Linear);
    }

    let all_back = crate::graph::back_edges(input);
    let muted_back: Vec<(crate::input::BlockId, crate::input::BlockId)> = if quiet.is_empty() {
        Vec::new()
    } else {
        all_back
            .iter()
            .copied()
            .filter(|(_, header)| quiet.contains(header))
            .collect()
    };
    let active_back: Vec<(crate::input::BlockId, crate::input::BlockId)> = all_back
        .iter()
        .copied()
        .filter(|edge| !muted_back.contains(edge))
        .collect();

    let incoming = if muted_back.is_empty() {
        crate::graph::flow_entries(
            input,
            FlowState::entry(input),
            |id, state| super::transfer_block(input, &input.blocks[id], state, None).map(|_| ()),
            super::merge,
        )?
    } else {
        flow_entries_muting(input, &muted_back)?
    };

    let (mut raw, needs_witness) = collect_block_rejections(input, incoming)?;
    if needs_witness {
        return Err(Failure::Unsupported(
            "flow diagnostics require no joint-path witness",
        ));
    }

    // 为不可用错误按局部计算多块唯一先前移动点。
    let mut locals_needing_prior: Vec<LocalId> = raw
        .iter()
        .filter(|(_, e)| matches!(e.code, "MOVE_UNAVAILABLE" | "LOAN_UNAVAILABLE"))
        .map(|(_, e)| e.local)
        .collect();
    locals_needing_prior.sort_unstable();
    locals_needing_prior.dedup();

    for local in locals_needing_prior {
        let sites = collect_prior_moves_for_local(input, local, &muted_back);
        for (block_id, err) in &mut raw {
            if err.local == local
                && matches!(err.code, "MOVE_UNAVAILABLE" | "LOAN_UNAVAILABLE")
                && let Some(&PriorWitness::Single(site)) = sites.get(&(*block_id, err.statement))
            {
                err.prior_move = Some(site.span);
            }
        }
    }

    // 与前端 `check_loop_backedge` 对齐：若循环回边导致同一局部在循环内部（含提前返回分支）
    // 产生多条回边诱发的不可用拒绝，则每个循环头对每个局部只保留首条重复边移动点处的
    // `MOVE_UNAVAILABLE`（并保留其自身为 `prior_move`），不影响循环外后续使用或首轮错误。
    if !active_back.is_empty() && !raw.is_empty() {
        let forward_incoming = flow_entries_muting(input, &all_back)?;
        let (forward_raw, _) = collect_block_rejections(input, forward_incoming)?;
        dedup_loop_backedge_rejections(input, &active_back, &forward_raw, &mut raw);
    }

    raw.sort_by_key(|&(block_id, e)| (e.span.start, e.span.end, e.code, block_id, e.statement));
    Ok(raw.into_iter().map(|(_, e)| e).collect())
}

fn flow_entries_muting(
    input: &Input,
    muted: &[(crate::input::BlockId, crate::input::BlockId)],
) -> Result<Vec<Option<FlowState>>, Failure> {
    let mut entries: Vec<Option<FlowState>> = vec![None; input.blocks.len()];
    entries[input.entry] = Some(FlowState::entry(input));
    let mut pending = std::collections::VecDeque::from([input.entry]);
    while let Some(id) = pending.pop_front() {
        let mut state = entries[id].clone().expect("已入队的块必有入口状态");
        super::transfer_block(input, &input.blocks[id], &mut state, None)?;
        for next in input.blocks[id].edge.successors() {
            if muted.contains(&(id, next)) {
                continue;
            }
            if super::merge(&mut entries[next], &state) {
                pending.push_back(next);
            }
        }
    }
    Ok(entries)
}

fn collect_block_rejections(
    input: &Input,
    incoming: Vec<Option<FlowState>>,
) -> Result<(Vec<(usize, LinearRejection)>, bool), Failure> {
    let mut raw: Vec<(usize, LinearRejection)> = Vec::new();
    let mut needs_witness = false;
    for (block_id, state) in incoming.into_iter().enumerate() {
        let Some(mut state) = state else {
            continue;
        };
        let block = &input.blocks[block_id];
        let mut block_errors: Vec<LinearRejection> = Vec::new();
        let witness = visit_block(
            input,
            block,
            &mut state,
            FlowPass::Linear,
            |statement, event| {
                if let FlowEvent::Rejected((span, local, code, conflict)) = event {
                    let stmt = &block.statements[statement];
                    if matches!(stmt.op, Op::BorrowOpen { .. })
                        && code == "LOAN_UNAVAILABLE"
                        && block_errors.iter().any(|prev| {
                            prev.local == local
                                && stmt.span.start <= prev.span.start
                                && prev.span.end <= stmt.span.end
                        })
                    {
                        return;
                    }
                    block_errors.push(LinearRejection {
                        statement,
                        code,
                        local,
                        span,
                        conflict,
                        prior_move: None,
                    });
                }
            },
        )?;
        needs_witness |= witness;
        for err in block_errors {
            raw.push((block_id, err));
        }
    }
    Ok((raw, needs_witness))
}

fn dedup_loop_backedge_rejections(
    input: &Input,
    active_back: &[(crate::input::BlockId, crate::input::BlockId)],
    forward_raw: &[(usize, LinearRejection)],
    raw: &mut Vec<(usize, LinearRejection)>,
) {
    use std::collections::{BTreeSet, VecDeque};

    let n = input.blocks.len();
    let mut preds: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (id, block) in input.blocks.iter().enumerate() {
        for next in block.edge.successors() {
            preds[next].push(id);
        }
    }

    let mut headers: Vec<usize> = active_back.iter().map(|&(_, h)| h).collect();
    headers.sort_unstable();
    headers.dedup();

    let is_forward = |block_id: usize, err: &LinearRejection| {
        forward_raw.iter().any(|(fb, fe)| {
            *fb == block_id
                && fe.statement == err.statement
                && fe.local == err.local
                && fe.code == err.code
                && fe.span == err.span
        })
    };

    let mut drop_indices: BTreeSet<usize> = BTreeSet::new();
    for header in headers {
        // 1. 计算自然循环节点集合（含 header 与所有可到达回边尾的循环体块）。
        let mut natural = vec![false; n];
        natural[header] = true;
        let mut queue = VecDeque::new();
        for &(tail, h) in active_back {
            if h == header && !natural[tail] {
                natural[tail] = true;
                queue.push_back(tail);
            }
        }
        while let Some(node) = queue.pop_front() {
            for &pred in &preds[node] {
                if !natural[pred] {
                    natural[pred] = true;
                    queue.push_back(pred);
                }
            }
        }

        // 2. 计算循环内部块集合：natural ∪ 被 (natural \ {header}) 支配的提前退出块。
        let mut outside = vec![false; n];
        if !(natural[input.entry] && input.entry != header) {
            outside[input.entry] = true;
            let mut q = VecDeque::from([input.entry]);
            while let Some(node) = q.pop_front() {
                for next in input.blocks[node].edge.successors() {
                    let in_body = natural[next] && next != header;
                    if !outside[next] && !in_body {
                        outside[next] = true;
                        q.push_back(next);
                    }
                }
            }
        }
        let in_interior = |b: usize| natural[b] || !outside[b];

        // 3. 与前端 `if self.diagnostics.len() == errors { check_loop_backedge(...) }` 对齐：
        // 若循环内部首轮前向遍历已产生语义拒绝，则跳过该循环内部的全部回边诱发拒绝；
        // 否则对循环内部回边诱发的不可用拒绝按局部去重，仅保留首条重复边移动点。
        let has_forward_error = raw.iter().enumerate().any(|(idx, (b, e))| {
            !drop_indices.contains(&idx) && in_interior(*b) && is_forward(*b, e)
        });
        if has_forward_error {
            for (idx, (b, e)) in raw.iter().enumerate() {
                if !drop_indices.contains(&idx) && in_interior(*b) && !is_forward(*b, e) {
                    drop_indices.insert(idx);
                }
            }
            continue;
        }

        let mut locals: Vec<LocalId> = raw
            .iter()
            .enumerate()
            .filter(|(idx, (b, e))| {
                !drop_indices.contains(idx)
                    && in_interior(*b)
                    && matches!(e.code, "MOVE_UNAVAILABLE" | "LOAN_UNAVAILABLE")
                    && !is_forward(*b, e)
            })
            .map(|(_, (_, e))| e.local)
            .collect();
        locals.sort_unstable();
        locals.dedup();

        for local in locals {
            let group: Vec<usize> = raw
                .iter()
                .enumerate()
                .filter(|(idx, (b, e))| {
                    !drop_indices.contains(idx)
                        && in_interior(*b)
                        && e.local == local
                        && matches!(e.code, "MOVE_UNAVAILABLE" | "LOAN_UNAVAILABLE")
                        && !is_forward(*b, e)
                })
                .map(|(idx, _)| idx)
                .collect();
            if group.len() <= 1 {
                continue;
            }
            let keeper = select_loop_backedge_keeper(&group, |idx| {
                let (b, e) = &raw[idx];
                (natural[*b], e)
            });
            if let Some(keep_idx) = keeper {
                if raw[keep_idx].1.prior_move.is_none() {
                    raw[keep_idx].1.prior_move = Some(raw[keep_idx].1.span);
                }
                for idx in group {
                    if idx != keep_idx {
                        drop_indices.insert(idx);
                    }
                }
            }
        }
    }

    if !drop_indices.is_empty() {
        let mut idx = 0usize;
        raw.retain(|_| {
            let keep = !drop_indices.contains(&idx);
            idx += 1;
            keep
        });
    }
}

/// 从同一循环内部回边诱发的不可用拒绝组中选取唯一保留项：
/// 仅考虑位于自然循环体内的 `MOVE_UNAVAILABLE`，优先选择 `prior_move == Some(span)`
/// 的自指重复边移动点，并在同类候选中按源码区间 `(start, end)` 取最早者。
pub(super) fn select_loop_backedge_keeper<'a, F>(group: &[usize], inspect: F) -> Option<usize>
where
    F: Fn(usize) -> (bool, &'a LinearRejection),
{
    let mut best_self: Option<(usize, usize, usize)> = None;
    let mut best_any: Option<(usize, usize, usize)> = None;
    for &idx in group {
        let (in_natural, err) = inspect(idx);
        if !in_natural || err.code != "MOVE_UNAVAILABLE" {
            continue;
        }
        let key = (err.span.start, err.span.end);
        if err.prior_move == Some(err.span) {
            if best_self.is_none_or(|(_, s, e)| key < (s, e)) {
                best_self = Some((idx, key.0, key.1));
            }
        } else if best_any.is_none_or(|(_, s, e)| key < (s, e)) {
            best_any = Some((idx, key.0, key.1));
        }
    }
    best_self.or(best_any).map(|(idx, _, _)| idx)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct PriorSite {
    block: crate::input::BlockId,
    statement: usize,
    span: Span,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PriorState {
    Available,
    Moved(PriorSite),
    Unknown,
}

#[derive(Default)]
struct PriorEntry {
    available: bool,
    unavailable: Option<PriorState>,
}

impl PriorEntry {
    fn admit(&mut self, state: PriorState) -> Option<PriorState> {
        if state == PriorState::Available {
            if self.available {
                return None;
            }
            self.available = true;
            return Some(state);
        }
        let merged = match self.unavailable {
            None => state,
            Some(prev) if prev == state || prev == PriorState::Unknown => return None,
            Some(_) => PriorState::Unknown,
        };
        self.unavailable = Some(merged);
        Some(merged)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PriorWitness {
    Single(PriorSite),
    Ambiguous,
}

fn record_prior_witness(
    map: &mut std::collections::BTreeMap<(crate::input::BlockId, usize), PriorWitness>,
    key: (crate::input::BlockId, usize),
    state: PriorState,
) {
    match state {
        PriorState::Available => {}
        PriorState::Moved(site) => {
            map.entry(key)
                .and_modify(|existing| {
                    if *existing != PriorWitness::Single(site) {
                        *existing = PriorWitness::Ambiguous;
                    }
                })
                .or_insert(PriorWitness::Single(site));
        }
        PriorState::Unknown => {
            map.insert(key, PriorWitness::Ambiguous);
        }
    }
}

fn collect_prior_moves_for_local(
    input: &Input,
    local: LocalId,
    muted_back: &[(crate::input::BlockId, crate::input::BlockId)],
) -> std::collections::BTreeMap<(crate::input::BlockId, usize), PriorWitness> {
    use crate::input::{Argument, Mode, TypeClass};
    use std::collections::{BTreeMap, VecDeque};

    let is_copy = super::copyable(input, local);
    let mut entries: Vec<PriorEntry> = (0..input.blocks.len())
        .map(|_| PriorEntry::default())
        .collect();
    let mut queue = VecDeque::from([(input.entry, PriorState::Unknown)]);
    let mut witnesses: BTreeMap<(crate::input::BlockId, usize), PriorWitness> = BTreeMap::new();

    while let Some((id, state)) = queue.pop_front() {
        let Some(mut state) = entries[id].admit(state) else {
            continue;
        };
        let block = &input.blocks[id];
        for (index, stmt) in block.statements.iter().enumerate() {
            let mut access = |span: Span, consumes: bool| match state {
                PriorState::Available => {
                    if consumes && !is_copy {
                        state = PriorState::Moved(PriorSite {
                            block: id,
                            statement: index,
                            span,
                        });
                    }
                }
                PriorState::Moved(_) | PriorState::Unknown => {
                    record_prior_witness(&mut witnesses, (id, index), state);
                }
            };
            let mut call = |callee: usize, arguments: &[Argument]| {
                for (parameter, argument) in input.callees[callee].iter().zip(arguments) {
                    if argument.local != local {
                        continue;
                    }
                    let copy = parameter.mode == Mode::Own
                        && input.types[parameter.ty] == TypeClass::Copyable;
                    let consumes = parameter.mode == Mode::Own
                        && !copy
                        && argument.field.is_none()
                        && argument.element.is_none();
                    access(argument.span, consumes);
                }
            };
            match &stmt.op {
                Op::StorageLive(slot) | Op::StorageDead(slot) => {
                    if *slot == local {
                        state = PriorState::Unknown;
                    }
                }
                Op::ReplaceFrom { source, to } if source.local == local => {
                    access(source.span, *to != local);
                }
                Op::Transfer { from, .. } | Op::BindOwn { from, .. } if *from == local => {
                    access(stmt.span, true);
                }
                Op::Init(to)
                | Op::ReplaceFresh(to)
                | Op::Transfer { to, .. }
                | Op::BindOwn { to, .. }
                | Op::ReplaceFrom { to, .. } => {
                    if *to == local {
                        state = PriorState::Available;
                    }
                }
                Op::Move(from) | Op::MoveCapture(from) => {
                    if *from == local {
                        access(stmt.span, true);
                    }
                }
                Op::CallSharedFieldOwn {
                    callee, arguments, ..
                } => call(*callee, arguments),
                Op::CallUnit {
                    callee, arguments, ..
                } => call(*callee, arguments),
                Op::BorrowOpen { source, .. }
                | Op::BorrowRebind { source, .. }
                | Op::Write(source)
                | Op::MoveComponent { place: source, .. }
                | Op::Escape(source) => {
                    if source.local == local {
                        access(source.span, false);
                    }
                }
                Op::BorrowUse(_) | Op::BorrowClose(_) | Op::ThreadCapture { .. } => {}
            }
        }
        queue.extend(
            block
                .edge
                .successors()
                .filter(|&next| !muted_back.contains(&(id, next)))
                .map(|next| (next, state)),
        );
    }
    witnesses
}

fn single_returning_block(input: &Input) -> Result<&Block, Failure> {
    let [
        block @ Block {
            edge: Edge::Return, ..
        },
    ] = input.blocks.as_slice()
    else {
        return Err(Failure::Unsupported(
            "linear diagnostics require one returning block",
        ));
    };
    Ok(block)
}

struct LinearCollector {
    prior: Vec<Option<Span>>,
    errors: Vec<LinearRejection>,
}

impl LinearCollector {
    fn new(locals: usize) -> Self {
        Self {
            prior: vec![None; locals],
            errors: Vec::new(),
        }
    }

    fn observe(&mut self, block: &Block, statement: usize, event: FlowEvent) {
        match event {
            FlowEvent::Moved(local, span) => self.prior[local] = Some(span),
            FlowEvent::Forget(local) => self.prior[local] = None,
            FlowEvent::Rejected((span, local, code, conflict)) => {
                // `borrow val x = call(...)` 在投影中拆成 CallUnit + BorrowOpen：
                // 若同一语句区间内的右值求值已对该局部报过拒绝，BorrowOpen 不再重复报第二次不可用。
                let stmt = &block.statements[statement];
                if matches!(stmt.op, Op::BorrowOpen { .. })
                    && code == "LOAN_UNAVAILABLE"
                    && self.errors.iter().any(|prev| {
                        prev.local == local
                            && stmt.span.start <= prev.span.start
                            && prev.span.end <= stmt.span.end
                    })
                {
                    return;
                }
                let prior_move = match code {
                    "MOVE_UNAVAILABLE" | "LOAN_UNAVAILABLE" => self.prior[local],
                    _ => None,
                };
                self.errors.push(LinearRejection {
                    statement,
                    code,
                    local,
                    span,
                    conflict,
                    prior_move,
                });
            }
        }
    }
}

fn collect_linear_diagnostics(
    input: &Input,
    pass: FlowPass,
) -> Result<Vec<LinearRejection>, Failure> {
    let block = single_returning_block(input)?;
    let mut collector = LinearCollector::new(input.locals.len());
    visit_block(
        input,
        block,
        &mut FlowState::entry(input),
        pass,
        |statement, event| collector.observe(block, statement, event),
    )?;
    Ok(collector.errors)
}

#[cfg(kani)]
#[path = "linear_kani.rs"]
mod kani_proofs;
