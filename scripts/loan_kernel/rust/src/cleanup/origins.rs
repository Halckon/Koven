//! 汇总每个返回槽可能持有的初始化点，并区分全路径持有和部分路径持有。
use std::collections::{BTreeMap, BTreeSet};

use super::ResourceId;
use super::uniform::{ReturnSlot, summarize};
use crate::Failure;
use crate::input::{BlockId, LocalId};
use crate::ownership::Checked;

/// 在返回或覆盖前，一个槽的占用情况和所有可能的初始化点。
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
    fn merge_predecessor(&mut self, other: Option<&Self>) {
        if let Some(other) = other {
            self.always_owned &= other.always_owned;
            self.sites.extend(other.sites.iter().copied());
        } else {
            self.always_owned = false;
        }
    }
}

/// 逐出口按 owner 逆声明序列出在至少一条路径到达该出口时仍持有资源的槽。各槽的来源独立汇总；
/// 要确定具体路径的持有者与资源组合，使用 `plan_path`。
pub fn return_resources(
    checked: &Checked,
) -> Result<BTreeMap<BlockId, Vec<OwnerResources>>, Failure> {
    resources_with_overwrites(checked, |_, _, _| {})
}

pub(super) fn resources_with_overwrites(
    checked: &Checked,
    mut at_overwrite: impl FnMut(BlockId, usize, OwnerResources),
) -> Result<BTreeMap<BlockId, Vec<OwnerResources>>, Failure> {
    let resources = |owner, slot: Origins| OwnerResources {
        owner,
        always_owned: slot.always_owned,
        origins: slot.sites,
    };
    summarize(
        checked,
        |block, index, owner, slot| at_overwrite(block, index, resources(owner, slot)),
        |owner, slot| Ok(resources(owner, slot)),
    )
}
