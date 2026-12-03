//! 对整值移动失败，在合法执行前缀上查找唯一的先前消费点。
use super::{inspect_flow, transfer_block, validate_flow_input};
use crate::Failure;
use crate::input::{BlockId, Input, LocalId, Mode, Op, Span};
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

/// 对已验证的整值操作查询先前移动；同步调用交付的值定位到具体 Own 实参。
/// 多个失败操作、多个来源或从未持有值均返回 None。
/// 输入含不支持的可达操作或不符合结构、存储合同，返回相应 Failure。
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
    let mut root = None;
    let mut eligible = true;
    let mut supported = true;
    inspect_flow(input, |block, state| {
        supported &= block.statements.iter().all(|stmt| {
            matches!(
                stmt.op,
                Op::StorageLive(_)
                    | Op::StorageDead(_)
                    | Op::Init(_)
                    | Op::ReplaceFresh(_)
                    | Op::Move(_)
                    | Op::Transfer { .. }
                    | Op::CallUnit { .. }
                    | Op::CallSharedFieldOwn { .. }
            )
        });
        transfer_block(
            input,
            block,
            state,
            Some(&mut |(_, local, code, _)| {
                eligible &= code == "MOVE_UNAVAILABLE"
                    && root.is_none_or(|previous| !require_single_failure && previous == local);
                root = Some(local);
            }),
        )
    })?;
    if !supported {
        return Err(Failure::Unsupported(
            "prior move requires whole-value storage, moves or calls",
        ));
    }
    Ok(root
        .filter(|_| eligible)
        .and_then(|local| prior_site(input, local)))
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
            let mut consume = |span| match state {
                State::Available => {
                    state = State::Moved(Site {
                        block: id,
                        statement: index,
                        span,
                    });
                    ControlFlow::Continue(())
                }
                State::Moved(site) => ControlFlow::Break(Some(site)),
                State::Unknown => ControlFlow::Break(None),
            };
            let access = match &stmt.op {
                Op::StorageLive(slot) | Op::StorageDead(slot) if *slot == local => {
                    state = State::Unknown;
                    continue;
                }
                // 全图失败均属于当前根，从另一根转入时该源已经通过可用性检查。
                Op::Init(to) | Op::ReplaceFresh(to) | Op::Transfer { to, .. } if *to == local => {
                    state = State::Available;
                    continue;
                }
                Op::Move(from) | Op::Transfer { from, .. } if *from == local => consume(stmt.span),
                Op::CallSharedFieldOwn {
                    arguments: [_, owned],
                    ..
                } if owned.local == local => consume(owned.span),
                Op::CallUnit { callee, arguments } => input.callees[*callee]
                    .iter()
                    .zip(arguments)
                    .filter(|(p, a)| p.mode == Mode::Own && a.local == local)
                    .try_for_each(|(_, a)| consume(a.span)),
                _ => continue,
            };
            if let ControlFlow::Break(prior) = access {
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
