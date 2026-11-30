//! 在无环图上按返回块汇总所有可达路径的资源义务。
use std::collections::BTreeMap;

use super::{Action, ResourceId, check_effects, replay_block};
use crate::Failure;
use crate::input::{BlockId, Edge, LocalId};
use crate::ownership::Checked;

/// 按当前 owner 的占用情况判断是否执行；返回摘要不生成运行时标志或标志更新。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuardedAction {
    Always(Action),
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

impl Slot {
    // 缺键代表整条前驱路径上为空。Multiple 表示出现过不同 Init，加入空槽也不能恢复身份。
    fn join(self, other: Option<Self>) -> Self {
        use Slot::{Known, MaybeOwned, Multiple};
        match (self, other) {
            (left, Some(right)) if left == right => left,
            (Known(r) | MaybeOwned(r), None) => MaybeOwned(r),
            (Known(a), Some(MaybeOwned(b))) | (MaybeOwned(a), Some(Known(b))) if a == b => {
                MaybeOwned(a)
            }
            _ => Multiple,
        }
    }
}

fn merge(existing: &mut BTreeMap<LocalId, Slot>, other: &BTreeMap<LocalId, Slot>) {
    for (owner, slot) in existing.iter_mut() {
        *slot = slot.join(other.get(owner).copied());
    }
    for (&owner, &slot) in other {
        existing.entry(owner).or_insert_with(|| slot.join(None));
    }
}

/// 验证每个 Return 的所有可达路径都具有同一份清理动作。
pub fn uniform_returns(checked: &Checked) -> Result<BTreeMap<BlockId, Vec<Action>>, Failure> {
    summarize(checked, |owner, slot| match slot {
        Slot::Known(resource) => Ok(Action { owner, resource }),
        _ => Err(Failure::Unsupported("return cleanup depends on the path")),
    })
}

/// 汇总所有前驱，只在持有路径均指向同一个 Init 时给出条件清理。
pub fn conditional_returns(
    checked: &Checked,
) -> Result<BTreeMap<BlockId, Vec<GuardedAction>>, Failure> {
    summarize(checked, |owner, slot| match slot {
        Slot::Known(resource) => Ok(GuardedAction::Always(Action { owner, resource })),
        Slot::MaybeOwned(resource) => Ok(GuardedAction::IfOwned(Action { owner, resource })),
        Slot::Multiple => Err(Failure::Unsupported(
            "return has multiple resource identities for an owner",
        )),
    })
}

// 遍历中就检查每个出口，保留各查询原有的错误次序。
fn summarize<T>(
    checked: &Checked,
    at_return: impl Fn(LocalId, Slot) -> Result<T, Failure>,
) -> Result<BTreeMap<BlockId, Vec<T>>, Failure> {
    let graph = checked.graph();
    let input = graph.input();
    let mut incoming = vec![None; input.blocks.len()];
    incoming[input.entry] = Some(BTreeMap::<LocalId, Slot>::new());
    let mut returns = BTreeMap::new();
    for &id in graph.order() {
        let mut owners = incoming[id].take().expect("可达块在拓扑遍历时已有前驱状态");
        let block = &input.blocks[id];
        check_effects(input, block)?;
        replay_block(input, id, &mut owners)?;
        if matches!(block.edge, Edge::Return) {
            let actions = owners
                .into_iter()
                .rev()
                .map(|(owner, slot)| at_return(owner, slot))
                .collect::<Result<_, _>>()?;
            returns.insert(id, actions);
        } else {
            // 只有后面还有分支要使用当前状态时才复制，直线后继直接接管整张表。
            let mut successors = block.edge.successors().peekable();
            while let Some(target) = successors.next() {
                match &mut incoming[target] {
                    Some(prior) => merge(prior, &owners),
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
