//! 供离线内核和同轮源码重放共同使用。只核对固定样例的词法清理。
use lang_frontend_kernel::{
    Failure,
    cleanup::{
        FlowFlagPlan, OwnerResources,
        trace::{
            Disposition::{Move, Overwrite, Own, Return, StorageDead},
            Event, Replay,
        },
    },
    input::{BlockId, Edge, Input, TypeClass},
};
use std::collections::BTreeMap;

/// 从入口独立展开边。样例最多两次回边，同一块在路径中至多出现三次。
/// 单条重放不能发现整条路径被删除，也不能排除混入另一轮合法的轨迹。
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
    Ok(())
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
