//! 对移动或借用不可用，在合法执行前缀上查找唯一的先前消费点。
use super::{inspect_flow, inspect_recovery, transfer_block, validate_flow_input};
use crate::Failure;
use crate::input::{Argument, BlockId, Input, LocalId, Mode, Op, Span};
use std::collections::VecDeque;
use std::ops::ControlFlow;

// 不同语句允许共用源码区间；同一调用的实参已经验证为非空且互不重叠。
#[derive(Clone, Copy, PartialEq, Eq)]
struct Site {
    block: BlockId,
    statement: usize,
    span: Span,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Available,
    Moved(Site),
    Unknown,
}

#[derive(Default)]
struct Entry {
    available: bool,
    unavailable: Option<State>,
}

impl Entry {
    // 已消费路径仅保存一个站点。第二个不同站点使该事实变为 Unknown。
    fn admit(&mut self, state: State) -> Option<State> {
        if state == State::Available {
            if self.available {
                return None;
            }
            self.available = true;
            return Some(state);
        }
        let merged = match self.unavailable {
            None => state,
            Some(previous) if previous == state || previous == State::Unknown => return None,
            Some(_) => State::Unknown,
        };
        self.unavailable = Some(merged);
        Some(merged)
    }
}

/// 移动或借用因根不可用而失败时查询先前移动；调用交付定位到 Own 实参，异根赋值定位到 RHS。
/// 多个失败操作、多个来源或从未持有值均返回 None。
/// 输入超出支持的类型或联合路径预算，或不符合结构、存储合同，返回相应 Failure。
pub fn unique_prior_move(input: &Input) -> Result<Option<Span>, Failure> {
    query(input, true)
}

/// 允许多个失败操作，但所有可达错误都必须是同一根的 MOVE_UNAVAILABLE。
/// 只比较各合法执行前缀首次失败的消费来源。来源缺失或站点不同则返回 None。
/// 支持的输入和错误优先级与 [unique_prior_move] 相同。
pub fn common_prior_move(input: &Input) -> Result<Option<Span>, Failure> {
    query(input, false)
}

fn query(input: &Input, require_single_failure: bool) -> Result<Option<Span>, Failure> {
    validate_flow_input(input)?;
    let mut reports = Vec::new();
    let needs_witness = inspect_flow(input, |_, block, state| {
        transfer_block(
            input,
            block,
            state,
            Some(&mut |_, diagnostic| reports.push(diagnostic)),
        )
    })?;
    if needs_witness {
        // 粗略合流可能多报。只用具体入口的报告，同一失败实参可从多个入口到达。
        let mut sites = Vec::new();
        inspect_recovery(
            input,
            |_, to| Some(to),
            &[],
            |block, index, diagnostic, _| {
                sites.push((block, index, diagnostic));
            },
        )?;
        sites.dedup();
        reports = sites
            .into_iter()
            .map(|(_, _, diagnostic)| diagnostic)
            .collect();
    }
    let Some(&(_, local, code, _)) = reports.first() else {
        return Ok(None);
    };
    let eligible = if require_single_failure {
        reports.len() == 1 && matches!(code, "MOVE_UNAVAILABLE" | "LOAN_UNAVAILABLE")
    } else {
        reports
            .iter()
            .all(|&(_, other, code, _)| other == local && code == "MOVE_UNAVAILABLE")
    };
    Ok(if eligible {
        prior_site(input, local)
    } else {
        None
    })
}

fn prior_site(input: &Input, local: LocalId) -> Option<Span> {
    let mut entries: Vec<_> = (0..input.blocks.len()).map(|_| Entry::default()).collect();
    let mut queue = VecDeque::from([(input.entry, State::Unknown)]);
    let mut witness = None;
    'paths: while let Some((id, state)) = queue.pop_front() {
        let Some(mut state) = entries[id].admit(state) else {
            continue;
        };
        let block = &input.blocks[id];
        for (index, stmt) in block.statements.iter().enumerate() {
            let mut access = |span, consumes| match state {
                State::Available => {
                    if consumes {
                        state = State::Moved(Site {
                            block: id,
                            statement: index,
                            span,
                        });
                    }
                    ControlFlow::Continue(())
                }
                State::Moved(site) => ControlFlow::Break(Some(site)),
                State::Unknown => ControlFlow::Break(None),
            };
            // 同一调用内也可能先交付再借用。按实参顺序检查，每次借用只读取状态。
            let mut call = |callee: usize, arguments: &[Argument]| {
                input.callees[callee]
                    .iter()
                    .zip(arguments)
                    .filter(|(_, argument)| argument.local == local)
                    .try_for_each(|(parameter, argument)| {
                        access(argument.span, parameter.mode == Mode::Own)
                    })
            };
            let result = match &stmt.op {
                Op::StorageLive(slot) | Op::StorageDead(slot) => {
                    if *slot == local {
                        state = State::Unknown;
                    }
                    continue;
                }
                Op::ReplaceFrom { source, to } if source.local == local => {
                    // 自赋值要求源可用，但保留原实例。
                    access(source.span, *to != local)
                }
                // 绑定失败在实参处截止。只有成功进入被调方才给形参建立新来源。
                Op::Transfer { from, .. } | Op::BindOwn { from, .. } if *from == local => {
                    access(stmt.span, true)
                }
                // 转入当前根时，另一根 RHS 必已成功，否则全图失败就不会都属于当前根。
                Op::Init(to)
                | Op::ReplaceFresh(to)
                | Op::Transfer { to, .. }
                | Op::BindOwn { to, .. }
                | Op::ReplaceFrom { to, .. } => {
                    if *to == local {
                        state = State::Available;
                    }
                    continue;
                }
                Op::Move(from) | Op::MoveCapture(from) => {
                    if *from != local {
                        continue;
                    }
                    access(stmt.span, true)
                }
                Op::CallSharedFieldOwn {
                    callee, arguments, ..
                } => call(*callee, arguments),
                Op::CallUnit {
                    callee, arguments, ..
                } => call(*callee, arguments),
                // 入口已按范围外拒绝借用局部、写入、分量移出与闭包交付检查。
                Op::BorrowOpen { .. }
                | Op::BorrowRebind { .. }
                | Op::BorrowUse(_)
                | Op::BorrowClose(_)
                | Op::Write(_)
                | Op::MoveComponent { .. }
                | Op::Escape(_)
                | Op::ThreadCapture { .. } => {
                    continue;
                }
            };
            if let ControlFlow::Break(prior) = result {
                let site = prior?;
                if witness.replace(site).is_some_and(|other| other != site) {
                    return None;
                }
                continue 'paths; // 失败实参之后的操作不能成为本次或下一轮的原因。
            }
        }
        queue.extend(block.edge.successors().map(|next| (next, state)));
    }
    witness.map(|site| site.span)
}

#[cfg(kani)]
#[path = "prior_move_kani.rs"]
mod prior_move_kani;
