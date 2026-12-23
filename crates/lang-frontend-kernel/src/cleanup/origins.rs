//! 汇总每个返回槽可能持有的初始化点，并区分全路径持有和部分路径持有。
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use super::trace::Disposition;
use super::uniform::{ReturnSlot, merge, summarize, summarize_block, summarize_block_tracked};
use super::{ResourceId, check_effects, replay_block, replay_events};
use crate::Failure;
use crate::input::{BlockId, Input, LocalId};
use crate::ownership::Checked;

/// 在到达某个清理点的路径中，一个槽的占用情况和所有可能的初始化点。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnerResources {
    /// 被汇总的局部槽。
    pub owner: LocalId,
    /// 到达该点的所有路径上槽是否都持有值。
    pub always_owned: bool,
    /// 槽可能持有的实例的构造点集合。
    pub origins: BTreeSet<ResourceId>,
}

#[derive(Clone)]
struct Origins {
    always_owned: bool,
    sites: Sites,
}

// 单来源直接随槽复制。只有合流产生多个构造点时才分配并共享集合。
#[derive(Clone)]
enum Sites {
    One(ResourceId),
    Many(Rc<BTreeSet<ResourceId>>),
}

impl Sites {
    fn insert(&mut self, site: ResourceId) -> bool {
        match self {
            Self::One(old) if *old == site => false,
            Self::One(old) => {
                *self = Self::Many(Rc::new(BTreeSet::from([*old, site])));
                true
            }
            Self::Many(sites) if sites.contains(&site) => false,
            Self::Many(sites) => Rc::make_mut(sites).insert(site),
        }
    }

    fn merge(&mut self, other: &Self) -> bool {
        let sites = match other {
            Self::One(site) => return self.insert(*site),
            Self::Many(sites) => sites,
        };
        // 迟到的前驱可能已经包含当前全部来源。直接共享它，避免沿直线逐块重建同一并集。
        match self {
            Self::One(site) => {
                let old = *site;
                *self = other.clone();
                self.insert(old);
            }
            Self::Many(old) => {
                if Rc::ptr_eq(old, sites) || sites.is_subset(old) {
                    return false;
                }
                if old.is_subset(sites) {
                    *old = Rc::clone(sites);
                } else {
                    Rc::make_mut(old).extend(sites.iter().copied());
                }
            }
        }
        true
    }
}

impl From<ResourceId> for Origins {
    fn from(site: ResourceId) -> Self {
        Self {
            always_owned: true,
            sites: Sites::One(site),
        }
    }
}

impl ReturnSlot for Origins {
    fn merge_predecessor(&mut self, other: Option<&Self>) -> bool {
        let before = self.always_owned;
        self.always_owned &= other.is_some_and(|slot| slot.always_owned);
        let added = other.is_some_and(|slot| self.sites.merge(&slot.sites));
        added || before != self.always_owned
    }
}

fn resources(owner: LocalId, slot: Origins) -> OwnerResources {
    OwnerResources {
        owner,
        always_owned: slot.always_owned,
        origins: match slot.sites {
            Sites::One(site) => BTreeSet::from([site]),
            Sites::Many(sites) => Rc::unwrap_or_clone(sites),
        },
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

/// 面向已通过 `check_flow` 的宽切片清理汇总：仅追踪 `tracked` 判定的自有移动专属槽，
/// 不因不透明 `inout` 调用（如两阶段 receiver）中断槽占用汇总。
pub(super) fn flow_resources_checked(
    input: &Input,
    tracked: impl Fn(LocalId) -> bool + Copy,
    reachable: &mut Vec<BlockId>,
    mut at_drop: impl FnMut((BlockId, usize), Disposition, OwnerResources),
) -> Result<BTreeMap<BlockId, Vec<OwnerResources>>, Failure> {
    let incoming = crate::graph::flow_entries(
        input,
        BTreeMap::<LocalId, Origins>::new(),
        |id, owners| replay_events(input, id, owners, tracked, Origins::from, |_, _, _, _| {}),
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
        if let Some(actions) = summarize_block_tracked(
            input,
            id,
            &mut owners,
            tracked,
            |site, kind, owner, slot| at_drop(site, kind, resources(owner, slot)),
            |owner, slot| Ok(resources(owner, slot)),
        )? {
            returns.insert(id, actions);
        }
    }
    Ok(returns)
}

#[cfg(test)]
mod tests;
