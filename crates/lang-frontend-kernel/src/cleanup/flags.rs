//! 按当前槽的占用标志选择析构动作。
use std::collections::{BTreeMap, BTreeSet};

use super::{
    OwnerResources,
    origins::{flow_resources, flow_resources_checked, resources_with_drops},
    trace::Disposition,
};
use crate::Failure;
use crate::input::{Argument, BlockId, Input, LocalId, Op, Root, TypeClass};
use crate::ownership::Checked;

/// 在指定块的第 `statement` 条语句正常完成后写入；同一语句的写入按列表顺序应用。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlagWrite {
    /// 块内语句位置，写入在该语句正常完成后发生。
    pub statement: usize,
    /// 被写标志的局部槽。
    pub owner: LocalId,
    /// 写入值：`true` 表示该槽此后持有值，`false` 表示已空。
    pub owned: bool,
}

/// 返回路径的标志计划：出口与覆盖点按槽的占用标志选择析构动作。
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

/// 语句处先按旧标志决定是否清理，再应用该语句的标志写入。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct FlowFlagPlan {
    /// 每个返回块的出口动作，按槽的逆声明序排列。
    pub returns: BTreeMap<BlockId, Vec<OwnerResources>>,
    /// 以 (块, 语句位置) 标识覆盖前仍可能持值的目标。
    pub overwrites: BTreeMap<(BlockId, usize), OwnerResources>,
    /// 以同样的位置标识离域时仍可能持值的槽。移空的槽没有动作。
    pub storage_ends: BTreeMap<(BlockId, usize), OwnerResources>,
    /// 至少一个清理点需要判断占用的槽。每次调用仅在首次进入时初始化为 false，回边沿用标志。
    pub flags: BTreeSet<LocalId>,
    /// 按基本块索引，只包含实际需要写标志的块。
    pub writes: BTreeMap<BlockId, Vec<FlagWrite>>,
    /// 纯移动槽的释放。它们不进入上面的词法动作，但与词法槽共用占用标志。
    pub immediate: ImmediateReleases,
}

/// 纯移动槽在与词法动作相同的位置立即释放。没有析构顺序要求，只有非空出口才列出。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ImmediateReleases {
    /// 各返回块的出口释放，只列出非空项。
    pub returns: BTreeMap<BlockId, Vec<OwnerResources>>,
    /// 覆盖前的旧值释放，按 (块, 语句位置) 索引。
    pub overwrites: BTreeMap<(BlockId, usize), OwnerResources>,
    /// 离域时的释放，按 (块, 语句位置) 索引。
    pub storage_ends: BTreeMap<(BlockId, usize), OwnerResources>,
}

/// 验证无环资源图并按程序点汇总，包括显式词法槽。不同槽的来源独立合流。
/// 纯移动槽同样检查，其释放另列在 `immediate`。
pub fn dag_flags(input: &Input) -> Result<FlowFlagPlan, Failure> {
    let order = super::checked_order(input)?;
    build_flags(input, &order)
}

/// 允许回边，来源表示静态构造位置。同一位置的不同动态实例由 trace 区分。
/// 纯移动槽同样检查，其释放另列在 `immediate`。
pub fn flow_flags(input: &Input) -> Result<FlowFlagPlan, Failure> {
    crate::ownership::validate_flow_input(input)?;
    crate::ownership::check_validated_flow(input)?;
    let mut reachable = Vec::new();
    let mut plan = FlowFlagPlan::default();
    plan.returns = flow_resources(input, &mut reachable, |site, kind, old| {
        plan.record(site, kind, old)
    })?;
    let mut plan = finish_flags(input, &reachable, plan)?;
    plan.split_immediate(input);
    Ok(plan)
}

/// 仅跟踪函数自有的移动专属槽（`Root::Owned` 且 `PureMoveOnly | LexicalResource`）。
/// `Copyable` 局部以及 `Shared`/`Exclusive` 形参根不由本函数在出口析构。
pub(super) fn is_owned_move_only(input: &Input, local: LocalId) -> bool {
    let spec = &input.locals[local];
    spec.root == Root::Owned
        && matches!(
            input.types[spec.ty],
            TypeClass::PureMoveOnly | TypeClass::LexicalResource
        )
}

/// 面向完整 `check_flow` 输入集合的只读清理标志计划：接纳 `Copyable`、借用局部、
/// `Inout`/`Borrow` 形参根、两阶段 receiver、写入与字段复制，仅追踪本函数自有移动专属槽。
/// 原有 `dag_flags`/`flow_flags` 的窄切片契约保持不变。
pub fn checked_flow_flags(input: &Input) -> Result<FlowFlagPlan, Failure> {
    crate::ownership::validate_locals(input, true)?;
    crate::ownership::check_validated_flow(input)?;
    let mut reachable = Vec::new();
    let mut plan = FlowFlagPlan::default();
    plan.returns = flow_resources_checked(
        input,
        |local| is_owned_move_only(input, local),
        &mut reachable,
        |site, kind, old| plan.record(site, kind, old),
    )?;
    let mut plan = finish_flags(input, &reachable, plan)?;
    plan.split_immediate(input);
    Ok(plan)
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

impl FlowFlagPlan {
    // 标志按全部槽算出后，再把纯移动槽的动作移出词法列表。
    fn split_immediate(&mut self, input: &Input) {
        let pure = |owner: LocalId| input.types[input.locals[owner].ty] == TypeClass::PureMoveOnly;
        // 全词法图没有可移出的动作，跳过逐项重建。
        if !(0..input.locals.len()).any(pure) {
            return;
        }
        for (&block, slots) in &mut self.returns {
            let released: Vec<_> = slots.extract_if(.., |slot| pure(slot.owner)).collect();
            if !released.is_empty() {
                self.immediate.returns.insert(block, released);
            }
        }
        for (all, released) in [
            (&mut self.overwrites, &mut self.immediate.overwrites),
            (&mut self.storage_ends, &mut self.immediate.storage_ends),
        ] {
            released.extend(all.extract_if(.., |_, slot| pure(slot.owner)));
        }
    }

    fn record(&mut self, site: (BlockId, usize), kind: Disposition, old: OwnerResources) {
        if kind == Disposition::StorageDead {
            self.storage_ends.insert(site, old);
        } else {
            self.overwrites.insert(site, old);
        }
    }
}

fn build_flags(input: &Input, order: &[BlockId]) -> Result<FlowFlagPlan, Failure> {
    let mut plan = FlowFlagPlan::default();
    plan.returns =
        resources_with_drops(input, order, |site, kind, old| plan.record(site, kind, old))?;
    let mut plan = finish_flags(input, order, plan)?;
    plan.split_immediate(input);
    Ok(plan)
}

fn finish_flags(
    input: &Input,
    order: &[BlockId],
    mut plan: FlowFlagPlan,
) -> Result<FlowFlagPlan, Failure> {
    plan.flags = plan
        .returns
        .values()
        .flatten()
        .chain(plan.overwrites.values())
        .chain(plan.storage_ends.values())
        .filter(|slot| !slot.always_owned)
        .map(|slot| slot.owner)
        .collect();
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
            let mut call = |callee, arguments: &[Argument]| {
                for (_, owner) in super::owned_arguments(input, callee, arguments) {
                    write(owner, false);
                }
            };
            match &stmt.op {
                Op::Init(owner) | Op::ReplaceFresh(owner) => write(*owner, true),
                Op::Move(owner) | Op::MoveCapture(owner) | Op::StorageDead(owner) => {
                    write(*owner, false)
                }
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
                Op::CallUnit {
                    callee, arguments, ..
                } => call(*callee, arguments),
                Op::CallSharedFieldOwn {
                    callee, arguments, ..
                } => call(*callee, arguments),
                // 入口已按范围外拒绝借用局部、写入、分量移出与闭包交付检查。
                Op::StorageLive(_)
                | Op::BorrowOpen { .. }
                | Op::BorrowRebind { .. }
                | Op::BorrowUse(_)
                | Op::BorrowClose(_)
                | Op::Write(_)
                | Op::MoveComponent { .. }
                | Op::Escape(_)
                | Op::ThreadCapture { .. } => {}
            }
        }
    }
    Ok(plan)
}
