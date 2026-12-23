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
    collect_linear_diagnostics(input)
}

/// 放宽单块多错误检查到 `check_flow` 的局部与操作集合（含 Copyable、Inout/Borrow 形参根、
/// 借用局部、两阶段 receiver、写入、分量移出、逃逸与跨线程捕获），仍要求单块正常返回。
/// 保留原有 `linear_diagnostics` 的窄切片契约不变。
pub fn linear_flow_diagnostics(input: &Input) -> Result<Vec<LinearRejection>, Failure> {
    super::validate_locals(input, true)?;
    collect_linear_diagnostics(input)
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
        return collect_linear_diagnostics(input);
    }

    let muted_back: Vec<(crate::input::BlockId, crate::input::BlockId)> = if quiet.is_empty() {
        Vec::new()
    } else {
        crate::graph::back_edges(input)
            .into_iter()
            .filter(|(_, header)| quiet.contains(header))
            .collect()
    };

    let incoming = if muted_back.is_empty() {
        crate::graph::flow_entries(
            input,
            FlowState::entry(input),
            |id, state| super::transfer_block(input, &input.blocks[id], state, None).map(|_| ()),
            super::merge,
        )?
    } else {
        let mut entries: Vec<Option<FlowState>> = vec![None; input.blocks.len()];
        entries[input.entry] = Some(FlowState::entry(input));
        let mut pending = std::collections::VecDeque::from([input.entry]);
        while let Some(id) = pending.pop_front() {
            let mut state = entries[id].clone().expect("已入队的块必有入口状态");
            super::transfer_block(input, &input.blocks[id], &mut state, None)?;
            for next in input.blocks[id].edge.successors() {
                if muted_back.contains(&(id, next)) {
                    continue;
                }
                if super::merge(&mut entries[next], &state) {
                    pending.push_back(next);
                }
            }
        }
        entries
    };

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

    raw.sort_by_key(|&(block_id, e)| (e.span.start, e.span.end, e.code, block_id, e.statement));
    Ok(raw.into_iter().map(|(_, e)| e).collect())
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

fn collect_linear_diagnostics(input: &Input) -> Result<Vec<LinearRejection>, Failure> {
    let block = single_returning_block(input)?;
    let mut collector = LinearCollector::new(input.locals.len());
    visit_block(
        input,
        block,
        &mut FlowState::entry(input),
        FlowPass::Linear,
        |statement, event| collector.observe(block, statement, event),
    )?;
    Ok(collector.errors)
}

#[cfg(kani)]
#[path = "linear_kani.rs"]
mod kani_proofs;
