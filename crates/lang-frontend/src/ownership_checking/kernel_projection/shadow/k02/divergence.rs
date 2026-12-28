//! 发散点没有正常出口。和其余多块对照一样，此处核对具名符号集合，不推导可执行清理表。
use super::super::super::{reachable_blocks, takes_whole_root};
use super::Projection;
use lang_frontend_kernel::input::{BlockId, LocalId, Op, TypeClass};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Exits<'a> {
    projection: &'a Projection,
    earlier: BTreeSet<LocalId>,
}

impl<'a> Exits<'a> {
    pub(super) fn new(projection: &'a Projection) -> Self {
        let earlier = if !projection.diverging_returns.is_empty() {
            earlier_releases(projection)
        } else {
            BTreeSet::new()
        };
        Self {
            projection,
            earlier,
        }
    }

    pub(super) fn includes(
        &self,
        block: BlockId,
        statement: Option<usize>,
        immediate: bool,
        owner: LocalId,
    ) -> bool {
        let Some(exit) = self
            .projection
            .diverging_returns
            .iter()
            .find(|exit| exit.block == block)
        else {
            return true;
        };
        let steps = &self.projection.input.blocks[block].statements;
        let end = steps.len() - exit.synthetic_steps;
        if statement.is_some_and(|i| i < end) {
            return true;
        }
        if !immediate || exit.held.contains(&owner) {
            return false;
        }
        // 正常汇合可以在进入后续块之前释放，后续写入仍需要该根则不能提前。
        // 直接终止的臂没有正常出口，必须另有在最后一次使用后释放的证据。
        self.earlier.contains(&owner)
            || (block != self.projection.input.entry
                && !exit.arm_entry
                && !steps[..end]
                    .iter()
                    .any(|s| matches!(&s.op, Op::Write(arg) if arg.local == owner)))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Last {
    Available,
    NoRelease,
}

// 独立寻找发散前的释放点。一个根可能在另一条路径上仍要交付，
// 不能只看发散臂结束时仍然占用的槽。按块记录最后一次操作，避免旧值的移出污染重建值。
fn earlier_releases(projection: &Projection) -> BTreeSet<LocalId> {
    use Last::*;
    let input = &projection.input;
    let reachable = reachable_blocks(&input.blocks);
    let mut predecessors = vec![Vec::new(); input.blocks.len()];
    let mut by_owner = BTreeMap::<LocalId, BTreeMap<BlockId, Last>>::new();
    for (block, body) in input.blocks.iter().enumerate() {
        if !reachable[block] {
            continue;
        }
        for next in body.edge.successors() {
            predecessors[next].push(block);
        }
        let mut record = |id: LocalId, last| {
            if input.types[input.locals[id].ty] == TypeClass::PureMoveOnly {
                by_owner.entry(id).or_default().insert(block, last);
            }
        };
        for step in &body.statements {
            match &step.op {
                Op::Init(id) | Op::ReplaceFresh(id) => record(*id, Available),
                // 写字段只保留原根；建立借用后可在正常归还处释放，未归还的根由 held 排除。
                Op::Write(arg) => record(arg.local, NoRelease),
                Op::BorrowOpen { source, .. } => record(source.local, Available),
                Op::Move(id) | Op::MoveCapture(id) => record(*id, NoRelease),
                Op::Transfer { from, to } | Op::BindOwn { from, to } => {
                    record(*from, NoRelease);
                    record(*to, Available);
                }
                Op::ReplaceFrom { source, to } => {
                    record(source.local, NoRelease);
                    record(*to, Available);
                }
                Op::CallUnit {
                    callee, arguments, ..
                } => {
                    for (arg, param) in arguments.iter().zip(&input.callees[*callee]) {
                        record(
                            arg.local,
                            if takes_whole_root(param, arg) {
                                NoRelease
                            } else {
                                Available
                            },
                        );
                    }
                }
                _ => {}
            }
        }
        if let Some(exit) = projection
            .diverging_returns
            .iter()
            .find(|e| e.block == block)
        {
            for &id in &exit.held {
                record(id, NoRelease);
            }
        }
    }
    let mut released = BTreeSet::new();
    for (owner, uses) in by_owner {
        // 能到达后续交付、写入或持续借用的块不能证明最后使用。只走可达前驱，回边去重。
        let mut pending: Vec<_> = uses
            .iter()
            .filter_map(|(&block, &last)| (last == NoRelease).then_some(block))
            .collect();
        let mut blocked = BTreeSet::new();
        while let Some(block) = pending.pop() {
            if blocked.insert(block) {
                pending.extend(&predecessors[block]);
            }
        }
        if uses
            .iter()
            .any(|(block, last)| *last == Available && !blocked.contains(block))
        {
            released.insert(owner);
        }
    }
    released
}
