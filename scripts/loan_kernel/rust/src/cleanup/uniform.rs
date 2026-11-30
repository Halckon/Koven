//! 在无环图上按返回块汇总所有可达路径的资源义务。
use std::collections::BTreeMap;

use super::{Action, ResourceId, check_effects, replay_block};
use crate::Failure;
use crate::input::{BlockId, Edge, LocalId};
use crate::ownership::Checked;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Known(ResourceId),
    Varies,
}

impl From<ResourceId> for Slot {
    fn from(id: ResourceId) -> Self {
        Self::Known(id)
    }
}

// 键缺失表示所有已合入的路径上此槽均为空。占用情况或资源身份不同，均产生分歧。
fn merge(existing: &mut BTreeMap<LocalId, Slot>, other: &BTreeMap<LocalId, Slot>) {
    for (owner, slot) in existing.iter_mut() {
        if other.get(owner) != Some(slot) {
            *slot = Slot::Varies;
        }
    }
    for &owner in other.keys() {
        existing.entry(owner).or_insert(Slot::Varies);
    }
}

/// 验证每个 Return 的所有可达路径都具有同一份清理动作。
/// 不同 Return 可各有其动作。任一出口仍有分歧或遇到不透明调用时，整次查询返回范围外。
pub fn uniform_returns(checked: &Checked) -> Result<BTreeMap<BlockId, Vec<Action>>, Failure> {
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
            let mut actions = Vec::with_capacity(owners.len());
            for (owner, slot) in owners.into_iter().rev() {
                let Slot::Known(resource) = slot else {
                    return Err(Failure::Unsupported("return cleanup depends on the path"));
                };
                actions.push(Action { owner, resource });
            }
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
