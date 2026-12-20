//! 供离线内核和同轮源码重放共同使用。只核对固定样例的词法清理。
use lang_frontend_kernel::{
    Failure,
    cleanup::{
        FlagWrite, FlowFlagPlan, OwnerResources,
        trace::{
            Disposition::{Move, Overwrite, Own, Return, StorageDead},
            Event, Replay,
        },
    },
    input::{BlockId, Edge, Input, Mode, Op, TypeClass},
};
use std::collections::{BTreeMap, BTreeSet};

/// 从入口独立展开边。样例最多两次回边，同一块在路径中至多出现三次。
/// 单条重放不能发现整条路径被删除，也不能排除混入另一轮合法的轨迹。
/// 仅用于界内返回路径能覆盖所有静态清理点、来源和占用状态的固定样例。
pub(crate) fn verify_bounded_returns(
    input: &Input,
    plan: &FlowFlagPlan,
    traces: &BTreeMap<Vec<BlockId>, Vec<Event>>,
) -> Result<(), Failure> {
    let replay = Replay::new(input)?;
    if input
        .locals
        .iter()
        .any(|slot| input.types[slot.ty] == TypeClass::PureMoveOnly)
    {
        return Err(Failure::Unsupported("only lexical cleanup is compared"));
    }
    if plan.immediate != Default::default() {
        return Err(Failure::Invalid("extra immediate release"));
    }
    let mut pending = vec![vec![input.entry]];
    let mut seen = 0;
    while let Some(path) = pending.pop() {
        let block = &input.blocks[*path.last().unwrap()];
        if matches!(block.edge, Edge::Return) {
            let events = traces
                .get(&path)
                .ok_or(Failure::Invalid("missing return path"))?;
            replay.verify(&path, events)?;
            if !matches_events(input, plan, &path, events) {
                return Err(Failure::Invalid(
                    "cleanup flags differ from resource events",
                ));
            }
            seen += 1;
            continue;
        }
        for next in block.edge.successors() {
            if path.iter().filter(|&&id| id == next).count() < 3 {
                let mut branch = path.clone();
                branch.push(next);
                pending.push(branch);
            }
        }
    }
    if seen == 0 {
        return Err(Failure::Unsupported("no bounded return path"));
    }
    if seen != traces.len() {
        return Err(Failure::Invalid("unexpected return path"));
    }
    if !matches_summary(input, plan, traces) {
        return Err(Failure::Invalid("unwitnessed cleanup plan entry"));
    }
    Ok(())
}

// 正向执行跳过了守卫为假的动作和未访问的位置。反向按已核验的事件逐项核销计划，
// 同一静态位置的多轮执行分别计数，但它们可以共享构造点。
fn matches_summary(
    input: &Input,
    plan: &FlowFlagPlan,
    traces: &BTreeMap<Vec<BlockId>, Vec<Event>>,
) -> bool {
    let mut visits = BTreeMap::new();
    let mut exits = BTreeSet::new();
    let mut drops = BTreeMap::new();
    for (path, events) in traces {
        for &block in path {
            *visits.entry(block).or_insert(0usize) += 1;
        }
        exits.insert(*path.last().unwrap());
        for event in events {
            if matches!(event.disposition, Move | Own { .. }) {
                continue;
            }
            let key = (path[event.step], event.statement, event.owner);
            let (count, origins) = drops.entry(key).or_insert((0usize, BTreeSet::new()));
            *count += 1;
            origins.insert(event.instance.site);
        }
    }
    // 仅由轨迹决定哪些槽需要标志。清理计划不能提供自己的写入预期。
    let flags: BTreeSet<_> = drops
        .iter()
        .filter_map(|(&(block, _, owner), (count, _))| (*count < visits[&block]).then_some(owner))
        .collect();
    let mut check = |block, statement, slot: &OwnerResources| {
        let Some((count, origins)) = drops.remove(&(block, statement, slot.owner)) else {
            return false;
        };
        (count == visits[&block]) == slot.always_owned && origins == slot.origins
    };
    for (&id, slots) in &plan.returns {
        if !exits.remove(&id)
            || !slots
                .iter()
                .all(|slot| check(id, input.blocks[id].statements.len(), slot))
        {
            return false;
        }
    }
    for (&(id, index), slot) in plan.overwrites.iter().chain(&plan.storage_ends) {
        if !check(id, index, slot) {
            return false;
        }
    }
    // 本批仅有新建、替换、存储开闭和整根交付。逐语句核销，不能让后一次写入掩盖前一次。
    let mut writes: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for &id in visits.keys() {
        for (statement, step) in input.blocks[id].statements.iter().enumerate() {
            let (owner, owned) = match &step.op {
                Op::Init(i) | Op::ReplaceFresh(i) => (*i, true),
                Op::StorageDead(i) | Op::Move(i) => (*i, false),
                Op::StorageLive(_) => continue,
                Op::CallUnit {
                    callee, arguments, ..
                } if arguments.len() == 1 && input.callees[*callee][0].mode == Mode::Own => {
                    (arguments[0].local, false)
                }
                _ => return false,
            };
            if flags.contains(&owner) {
                writes.entry(id).or_default().push(FlagWrite {
                    statement,
                    owner,
                    owned,
                });
            }
        }
    }
    drops.is_empty() && exits.is_empty() && flags == plan.flags && writes == plan.writes
}

// 只解释计划中的守卫和写入。具体实例由 trace 跟踪，计划的静态来源必须包含它。
pub(crate) fn matches_events(
    input: &Input,
    plan: &FlowFlagPlan,
    path: &[BlockId],
    events: &[Event],
) -> bool {
    let mut expected = events
        .iter()
        .filter(|e| !matches!(e.disposition, Move | Own { .. }));
    let mut flags: BTreeMap<_, _> = plan.flags.iter().map(|&owner| (owner, false)).collect();
    let mut check = |step, statement, kind, slot: &OwnerResources, flags: &BTreeMap<_, bool>| {
        if !slot.always_owned {
            match flags.get(&slot.owner) {
                Some(false) => return true,
                Some(true) => (),
                None => return false,
            }
        }
        expected.next().is_some_and(|e| {
            (e.step, e.statement, e.disposition, e.owner) == (step, statement, kind, slot.owner)
                && slot.origins.contains(&e.instance.site)
        })
    };
    for (step, &id) in path.iter().enumerate() {
        let mut writes = plan.writes.get(&id).into_iter().flatten().peekable();
        let end = input.blocks[id].statements.len();
        for statement in 0..end {
            for (kind, actions) in [
                (Overwrite, &plan.overwrites),
                (StorageDead, &plan.storage_ends),
            ] {
                if let Some(slot) = actions.get(&(id, statement))
                    && !check(step, statement, kind, slot, &flags)
                {
                    return false;
                }
            }
            // 先按旧标志处理当前动作，再按给定顺序提交本语句的写入。回边不重置。
            while let Some(write) = writes.next_if(|w| w.statement == statement) {
                let Some(flag) = flags.get_mut(&write.owner) else {
                    return false;
                };
                *flag = write.owned;
            }
        }
        if writes.next().is_some() {
            return false;
        }
        if step + 1 == path.len() {
            let Some(slots) = plan.returns.get(&id) else {
                return false;
            };
            if !slots
                .iter()
                .all(|slot| check(step, end, Return, slot, &flags))
            {
                return false;
            }
        }
    }
    expected.next().is_none()
}
