//! 对单个整值移动失败，在合法执行前缀上查找唯一的先前消费点。
use super::{inspect_flow, transfer_block, validate_flow_input};
use crate::Failure;
use crate::input::{BlockId, Input, LocalId, Op, Span};
use std::collections::VecDeque;

type Site = (BlockId, usize);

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

/// 对已验证的整值操作查询先前移动。多个失败操作、多个来源或从未持有值均返回 None。
/// 输入含不支持的可达操作或不符合结构、存储合同，返回相应 Failure。
pub fn unique_prior_move(input: &Input) -> Result<Option<Span>, Failure> {
    validate_flow_input(input)?;
    let mut failure = None;
    let mut multiple = false;
    let mut supported = true;
    inspect_flow(input, |block, state| {
        supported &= block.statements.iter().all(|stmt| {
            matches!(
                stmt.op,
                Op::StorageLive(_)
                    | Op::StorageDead(_)
                    | Op::Init(_)
                    | Op::Move(_)
                    | Op::Transfer { .. }
            )
        });
        transfer_block(
            input,
            block,
            state,
            Some(&mut |diagnostic| {
                multiple |= failure.is_some();
                failure = Some(diagnostic);
            }),
        )
    })?;
    if !supported {
        return Err(Failure::Unsupported(
            "prior move requires whole-value storage and moves",
        ));
    }
    match failure {
        Some((_, local, "MOVE_UNAVAILABLE", _)) if !multiple => Ok(prior_site(input, local)),
        _ => Ok(None),
    }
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
            match stmt.op {
                Op::StorageLive(slot) | Op::StorageDead(slot) if slot == local => {
                    state = State::Unknown
                }
                // 全图唯一失败属于当前根，从另一根转入时该源已经通过可用性检查。
                Op::Init(to) | Op::Transfer { to, .. } if to == local => state = State::Available,
                Op::Move(from) | Op::Transfer { from, .. } if from == local => match state {
                    State::Available => state = State::Moved((id, index)),
                    State::Unknown => return None,
                    State::Moved(site) => {
                        if witness.replace(site).is_some_and(|other| other != site) {
                            return None;
                        }
                        continue 'paths; // 失败语句之后的操作不能成为本次或下一轮的原因。
                    }
                },
                _ => {}
            }
        }
        queue.extend(block.edge.successors().map(|next| (next, state)));
    }
    witness.map(|(id, index)| input.blocks[id].statements[index].span)
}
