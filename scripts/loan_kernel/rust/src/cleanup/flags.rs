//! 无环 CFG 正常返回时，按当前槽的占用标志选择析构动作。
use std::collections::{BTreeMap, BTreeSet};

use super::{OwnerResources, origins::resources_with_drops, trace::Disposition};
use crate::Failure;
use crate::input::{BlockId, Input, LocalId, Mode, Op};
use crate::ownership::Checked;

/// 在指定块的第 `statement` 条语句正常完成后写入；同一语句的写入按列表顺序应用。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlagWrite {
    pub statement: usize,
    pub owner: LocalId,
    pub owned: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ReturnFlagPlan {
    /// 各出口按逆声明序排列。无条件槽直接析构，条件槽只在自身标志为真时析构当前值一次。
    pub returns: BTreeMap<BlockId, Vec<OwnerResources>>,
    /// 覆盖赋值提交前的旧值析构，按块和原始语句位置索引。确定为空的槽没有动作。
    pub overwrites: BTreeMap<(BlockId, usize), OwnerResources>,
    /// 至少一个出口或覆盖点需要查询的槽。函数入口处这些标志均为 false。
    pub flags: BTreeSet<LocalId>,
    /// 按基本块索引，只包含实际需要写标志的块。
    pub writes: BTreeMap<BlockId, Vec<FlagWrite>>,
}

/// 无环图的清理点。语句处先按旧标志决定是否清理，再应用该语句的标志写入。
#[derive(Debug, PartialEq, Eq)]
pub struct DagFlagPlan {
    /// 每个返回块的出口动作，按槽的逆声明序排列。
    pub returns: BTreeMap<BlockId, Vec<OwnerResources>>,
    /// 以 (块, 语句位置) 标识覆盖前仍可能持值的目标。
    pub overwrites: BTreeMap<(BlockId, usize), OwnerResources>,
    /// 以同样的位置标识离域时仍可能持值的槽。移空的槽没有动作。
    pub storage_ends: BTreeMap<(BlockId, usize), OwnerResources>,
    /// 至少一个清理点需要判断占用的槽，入口标志均为 false。
    pub flags: BTreeSet<LocalId>,
    pub writes: BTreeMap<BlockId, Vec<FlagWrite>>,
}

/// 验证无环资源图并按程序点汇总，包括显式词法槽。不同槽的来源独立合流。
pub fn dag_flags(input: &Input) -> Result<DagFlagPlan, Failure> {
    let order = super::checked_order(input)?;
    build_flags(input, &order)
}

/// 从已检查的根作用域 DAG 生成离线标志计划。每个槽的来源集合保留在出口摘要中。
pub fn return_flags(checked: &Checked) -> Result<ReturnFlagPlan, Failure> {
    let plan = build_flags(checked.graph().input(), checked.graph().order())?;
    Ok(ReturnFlagPlan {
        returns: plan.returns,
        overwrites: plan.overwrites,
        flags: plan.flags,
        writes: plan.writes,
    })
}

fn build_flags(input: &Input, order: &[BlockId]) -> Result<DagFlagPlan, Failure> {
    let mut overwrites = BTreeMap::new();
    let mut storage_ends = BTreeMap::new();
    let returns = resources_with_drops(input, order, |site, kind, old| {
        if kind == Disposition::StorageDead {
            storage_ends.insert(site, old);
        } else {
            overwrites.insert(site, old);
        }
    })?;
    let flags = returns
        .values()
        .flatten()
        .chain(overwrites.values())
        .chain(storage_ends.values())
        .filter(|slot| !slot.always_owned)
        .map(|slot| slot.owner)
        .collect();
    let mut plan = DagFlagPlan {
        returns,
        overwrites,
        storage_ends,
        flags,
        writes: BTreeMap::new(),
    };
    if plan.flags.is_empty() {
        return Ok(plan);
    }

    for &block in order {
        for (statement, stmt) in input.blocks[block].statements.iter().enumerate() {
            let mut write = |owner, owned| {
                if plan.flags.contains(&owner) {
                    plan.writes.entry(block).or_default().push(FlagWrite {
                        statement,
                        owner,
                        owned,
                    });
                }
            };
            match &stmt.op {
                Op::Init(owner) | Op::ReplaceFresh(owner) => write(*owner, true),
                Op::Move(owner) | Op::StorageDead(owner) => write(*owner, false),
                Op::ReplaceFrom { source, to } => {
                    if source.local != *to {
                        write(source.local, false);
                        write(*to, true);
                    }
                }
                Op::Transfer { from, to } => {
                    write(*from, false);
                    write(*to, true);
                }
                Op::CallSharedFieldOwn { .. } => {
                    return Err(Failure::Unsupported(
                        "cleanup does not model projected calls",
                    ));
                }
                Op::CallUnit { callee, arguments } => {
                    for (param, arg) in input.callees[*callee].iter().zip(arguments) {
                        if param.mode == Mode::Own {
                            write(arg.local, false);
                        }
                    }
                }
                Op::StorageLive(_) => {}
            }
        }
    }
    Ok(plan)
}
