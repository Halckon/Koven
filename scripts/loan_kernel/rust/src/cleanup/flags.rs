//! 无环 CFG 正常返回时，按当前槽的占用标志选择析构动作。
use std::collections::{BTreeMap, BTreeSet};

use super::{OwnerResources, origins::resources_with_overwrites};
use crate::Failure;
use crate::input::{BlockId, LocalId, Mode, Op};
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

/// 从已检查的根作用域 DAG 生成离线标志计划。每个槽的来源集合保留在出口摘要中。
pub fn return_flags(checked: &Checked) -> Result<ReturnFlagPlan, Failure> {
    let mut overwrites = BTreeMap::new();
    let returns = resources_with_overwrites(checked, |block, index, old| {
        overwrites.insert((block, index), old);
    })?;
    let flags = returns
        .values()
        .flatten()
        .chain(overwrites.values())
        .filter(|slot| !slot.always_owned)
        .map(|slot| slot.owner)
        .collect();
    let mut plan = ReturnFlagPlan {
        returns,
        overwrites,
        flags,
        writes: BTreeMap::new(),
    };
    if plan.flags.is_empty() {
        return Ok(plan);
    }

    let graph = checked.graph();
    let input = graph.input();
    for &block in graph.order() {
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
                Op::Transfer { from, to } | Op::BindOwn { from, to } => {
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
