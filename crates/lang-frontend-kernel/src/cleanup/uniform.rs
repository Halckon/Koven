//! 在无环图上按返回块汇总所有可达路径的资源义务。
use std::collections::BTreeMap;

use super::{Action, ResourceId, check_effects, replay_events, trace::Disposition};
use crate::Failure;
use crate::input::{BlockId, Edge, Input, LocalId};
use crate::ownership::Checked;

/// 按当前 owner 的占用情况判断是否执行；返回摘要不生成运行时标志或标志更新。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuardedAction {
    /// 无条件执行：所有路径上该槽都持有该实例。
    Always(Action),
    /// 仅在返回时该槽仍持有值才执行。
    IfOwned(Action),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Known(ResourceId),
    MaybeOwned(ResourceId),
    Multiple,
}

impl From<ResourceId> for Slot {
    fn from(id: ResourceId) -> Self {
        Self::Known(id)
    }
}

// 缺少前驱槽意味着该前驱的所有路径均为空。第一个可达前驱直接移交整张槽表。
pub(super) trait ReturnSlot: From<ResourceId> + Clone {
    fn merge_predecessor(&mut self, other: Option<&Self>) -> bool;
}

impl ReturnSlot for Slot {
    // 缺键代表整条前驱路径上为空。Multiple 表示出现过不同 Init，加入空槽也不能恢复身份。
    fn merge_predecessor(&mut self, other: Option<&Self>) -> bool {
        use Slot::{Known, MaybeOwned, Multiple};
        let old = *self;
        *self = match (*self, other.copied()) {
            (left, Some(right)) if left == right => left,
            (Known(r) | MaybeOwned(r), None) => MaybeOwned(r),
            (Known(a), Some(MaybeOwned(b))) | (MaybeOwned(a), Some(Known(b))) if a == b => {
                MaybeOwned(a)
            }
            _ => Multiple,
        };
        *self != old
    }
}

pub(super) fn merge<S: ReturnSlot>(
    existing: &mut BTreeMap<LocalId, S>,
    other: &BTreeMap<LocalId, S>,
) -> bool {
    let mut changed = false;
    for (owner, slot) in existing.iter_mut() {
        changed |= slot.merge_predecessor(other.get(owner));
    }
    for (&owner, slot) in other {
        existing.entry(owner).or_insert_with(|| {
            changed = true;
            let mut added = slot.clone();
            added.merge_predecessor(None);
            added
        });
    }
    changed
}

/// 验证每个 Return 的所有可达路径都具有同一份清理动作。
pub fn uniform_returns(checked: &Checked) -> Result<BTreeMap<BlockId, Vec<Action>>, Failure> {
    summarize(
        checked.graph().input(),
        checked.graph().order(),
        |_, _, _, _| {},
        |owner, slot| match slot {
            Slot::Known(resource) => Ok(Action { owner, resource }),
            _ => Err(Failure::Unsupported("return cleanup depends on the path")),
        },
    )
}

/// 汇总所有前驱，只在持有路径均指向同一个 Init 时给出条件清理。
pub fn conditional_returns(
    checked: &Checked,
) -> Result<BTreeMap<BlockId, Vec<GuardedAction>>, Failure> {
    summarize(
        checked.graph().input(),
        checked.graph().order(),
        |_, _, _, _| {},
        |owner, slot| match slot {
            Slot::Known(resource) => Ok(GuardedAction::Always(Action { owner, resource })),
            Slot::MaybeOwned(resource) => Ok(GuardedAction::IfOwned(Action { owner, resource })),
            Slot::Multiple => Err(Failure::Unsupported(
                "return has multiple resource identities for an owner",
            )),
        },
    )
}

// 两种遍历共享清理点和逆声明序。返回块没有后继，可以直接移走槽表。
// 摘要追踪全部移动槽，标志计划再按类型区分词法析构与立即释放。
pub(super) fn summarize_block<S: ReturnSlot, T>(
    input: &Input,
    id: BlockId,
    owners: &mut BTreeMap<LocalId, S>,
    at_drop: impl FnMut((BlockId, usize), Disposition, LocalId, S),
    at_return: impl Fn(LocalId, S) -> Result<T, Failure>,
) -> Result<Option<Vec<T>>, Failure> {
    summarize_block_tracked(input, id, owners, |_| true, at_drop, at_return)
}

pub(super) fn summarize_block_tracked<S: ReturnSlot, T>(
    input: &Input,
    id: BlockId,
    owners: &mut BTreeMap<LocalId, S>,
    tracked: impl Fn(LocalId) -> bool,
    mut at_drop: impl FnMut((BlockId, usize), Disposition, LocalId, S),
    at_return: impl Fn(LocalId, S) -> Result<T, Failure>,
) -> Result<Option<Vec<T>>, Failure> {
    replay_events(
        input,
        id,
        owners,
        tracked,
        S::from,
        |index, kind, owner, slot| {
            if matches!(kind, Disposition::Overwrite | Disposition::StorageDead) {
                at_drop((id, index), kind, owner, slot);
            }
        },
    )?;
    if !matches!(input.blocks[id].edge, Edge::Return) {
        return Ok(None);
    }
    let actions = std::mem::take(owners)
        .into_iter()
        .rev()
        .map(|(owner, slot)| at_return(owner, slot))
        .collect::<Result<_, _>>()?;
    Ok(Some(actions))
}

// 遍历中就检查每个出口，保留各查询原有的错误次序。
pub(super) fn summarize<S: ReturnSlot, T>(
    input: &Input,
    order: &[BlockId],
    mut at_drop: impl FnMut((BlockId, usize), Disposition, LocalId, S),
    at_return: impl Fn(LocalId, S) -> Result<T, Failure>,
) -> Result<BTreeMap<BlockId, Vec<T>>, Failure> {
    let mut incoming = vec![None; input.blocks.len()];
    incoming[input.entry] = Some(BTreeMap::<LocalId, S>::new());
    let mut returns = BTreeMap::new();
    for &id in order {
        let mut owners = incoming[id].take().expect("可达块在拓扑遍历时已有前驱状态");
        let block = &input.blocks[id];
        check_effects(input, block)?;
        if let Some(actions) = summarize_block(input, id, &mut owners, &mut at_drop, &at_return)? {
            returns.insert(id, actions);
        } else {
            // 只有后面还有分支要使用当前状态时才复制，直线后继直接接管整张表。
            let mut successors = block.edge.successors().peekable();
            while let Some(target) = successors.next() {
                match &mut incoming[target] {
                    Some(prior) => {
                        merge(prior, &owners);
                    }
                    empty @ None if successors.peek().is_some() => *empty = Some(owners.clone()),
                    empty @ None => {
                        *empty = Some(owners);
                        break;
                    }
                }
            }
        }
    }
    Ok(returns)
}

#[cfg(kani)]
#[path = "uniform_kani.rs"]
mod uniform_kani;
