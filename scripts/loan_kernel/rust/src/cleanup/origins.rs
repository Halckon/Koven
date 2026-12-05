//! 汇总每个返回槽可能持有的初始化点，并区分全路径持有和部分路径持有。
use std::collections::{BTreeMap, BTreeSet};

use super::trace::Disposition;
use super::uniform::{ReturnSlot, merge, summarize, summarize_block};
use super::{ResourceId, check_effects, replay_block};
use crate::Failure;
use crate::input::{BlockId, Input, LocalId};
use crate::ownership::Checked;

/// 在到达某个清理点的路径中，一个槽的占用情况和所有可能的初始化点。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnerResources {
    pub owner: LocalId,
    pub always_owned: bool,
    pub origins: BTreeSet<ResourceId>,
}

#[derive(Clone)]
struct Origins {
    always_owned: bool,
    sites: BTreeSet<ResourceId>,
}

impl From<ResourceId> for Origins {
    fn from(site: ResourceId) -> Self {
        Self {
            always_owned: true,
            sites: BTreeSet::from([site]),
        }
    }
}

impl ReturnSlot for Origins {
    fn merge_predecessor(&mut self, other: Option<&Self>) -> bool {
        let before = (self.always_owned, self.sites.len());
        if let Some(other) = other {
            self.always_owned &= other.always_owned;
            self.sites.extend(other.sites.iter().copied());
        } else {
            self.always_owned = false;
        }
        // 来源只会增加，持有条件只会从必然变为可能。
        before != (self.always_owned, self.sites.len())
    }
}

fn resources(owner: LocalId, slot: Origins) -> OwnerResources {
    OwnerResources {
        owner,
        always_owned: slot.always_owned,
        origins: slot.sites,
    }
}

/// 逐出口按 owner 逆声明序列出在至少一条路径到达该出口时仍持有资源的槽。各槽的来源独立汇总；
/// 要确定具体路径的持有者与资源组合，使用 `plan_path`。
pub fn return_resources(
    checked: &Checked,
) -> Result<BTreeMap<BlockId, Vec<OwnerResources>>, Failure> {
    resources_with_drops(
        checked.graph().input(),
        checked.graph().order(),
        |_, _, _| {},
    )
}

pub(super) fn resources_with_drops(
    input: &Input,
    order: &[BlockId],
    mut at_drop: impl FnMut((BlockId, usize), Disposition, OwnerResources),
) -> Result<BTreeMap<BlockId, Vec<OwnerResources>>, Failure> {
    summarize(
        input,
        order,
        |site, kind, owner, slot| at_drop(site, kind, resources(owner, slot)),
        |owner, slot| Ok(resources(owner, slot)),
    )
}

/// 回边可能只改变占用条件。等所有入口收敛后，每个可达清理点只发射一次。
pub(super) fn flow_resources(
    input: &Input,
    reachable: &mut Vec<BlockId>,
    mut at_drop: impl FnMut((BlockId, usize), Disposition, OwnerResources),
) -> Result<BTreeMap<BlockId, Vec<OwnerResources>>, Failure> {
    let incoming = crate::graph::flow_entries(
        input,
        BTreeMap::<LocalId, Origins>::new(),
        |id, owners| {
            check_effects(input, &input.blocks[id])?;
            replay_block(input, id, owners)
        },
        |prior, owners| match prior {
            Some(existing) => merge(existing, owners),
            None => {
                *prior = Some(owners.clone());
                true
            }
        },
    )?;
    let mut returns = BTreeMap::new();
    for (id, entry) in incoming.into_iter().enumerate() {
        let Some(mut owners) = entry else { continue };
        reachable.push(id);
        if let Some(actions) = summarize_block(
            input,
            id,
            &mut owners,
            |site, kind, owner, slot| at_drop(site, kind, resources(owner, slot)),
            |owner, slot| Ok(resources(owner, slot)),
        )? {
            returns.insert(id, actions);
        }
    }
    Ok(returns)
}
