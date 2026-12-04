//! 对单次移动或借用不可用，在合法执行前缀上查找唯一的先前消费点。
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
/// 输入含不支持的可达操作、超过联合路径预算或不符合结构、存储合同，返回相应 Failure。
pub fn unique_prior_move(input: &Input) -> Result<Option<Span>, Failure> {
    validate_flow_input(input)?;
    let mut failure = None;
    let mut multiple = false;
    let mut supported = true;
    let needs_witness = inspect_flow(input, |block, state| {
        supported &= block.statements.iter().all(|stmt| {
            matches!(
                stmt.op,
                Op::StorageLive(_)
                    | Op::StorageDead(_)
                    | Op::Init(_)
                    | Op::ReplaceFresh(_)
                    | Op::ReplaceFrom { .. }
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
            Some(&mut |_, diagnostic| {
                multiple |= failure.is_some();
                failure = Some(diagnostic);
            }),
        )
    })?;
    if !supported {
        return Err(Failure::Unsupported(
            "prior move requires whole-value storage, moves or calls",
        ));
    }
    if needs_witness {
        // 粗略合流可能多报。只用具体入口的报告，同一失败实参可从多个入口到达。
        let mut previous = None;
        multiple = false;
        inspect_recovery(input, |block, index, diagnostic| {
            let current = (block, index, diagnostic);
            multiple |= previous.is_some_and(|prior| prior != current);
            previous = Some(current);
        })?;
        failure = previous.map(|(_, _, diagnostic)| diagnostic);
    }
    match failure {
        Some((_, local, "MOVE_UNAVAILABLE" | "LOAN_UNAVAILABLE", _)) if !multiple => {
            Ok(prior_site(input, local))
        }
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
                Op::StorageLive(slot) | Op::StorageDead(slot) if *slot == local => {
                    state = State::Unknown;
                    continue;
                }
                Op::ReplaceFrom { source, to } if source.local == local => {
                    // 自赋值要求源可用，但保留原实例。
                    access(source.span, *to != local)
                }
                // 转入当前根时，另一根 RHS 必已成功，否则全图唯一失败就不会属于当前根。
                Op::Init(to)
                | Op::ReplaceFresh(to)
                | Op::Transfer { to, .. }
                | Op::ReplaceFrom { to, .. }
                    if *to == local =>
                {
                    state = State::Available;
                    continue;
                }
                Op::Move(from) | Op::Transfer { from, .. } if *from == local => {
                    access(stmt.span, true)
                }
                Op::CallSharedFieldOwn {
                    callee, arguments, ..
                } => call(*callee, arguments),
                Op::CallUnit { callee, arguments } => call(*callee, arguments),
                _ => continue,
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
