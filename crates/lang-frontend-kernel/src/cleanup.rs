//! 具名资源在正常返回路径上的清理义务。
use std::collections::BTreeMap;

use crate::Failure;
use crate::input::{Argument, Block, BlockId, Edge, Input, LocalId, Mode, Op};
use crate::ownership::Checked;

/// 一个资源实例的静态构造点，即产生它的 Init 或 ReplaceFresh 语句。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ResourceId {
    /// 构造语句所在的块。
    pub block: BlockId,
    /// 产生新实例的 Init 或 ReplaceFresh 在块内的位置。
    pub init_index: usize,
}

/// 返回处的一项析构动作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Action {
    /// 持有资源的局部槽。
    pub owner: LocalId,
    /// 被析构的资源实例。
    pub resource: ResourceId,
}

/// 每条可达的完整返回路径都占一项，记录 Return 处的析构动作，允许为空。
/// 语句处的覆盖析构由 trace::replay 记录。
pub type Plan = BTreeMap<Vec<BlockId>, Vec<Action>>;

#[cfg(kani)]
mod c03_kani;
mod flags;
mod origins;
pub mod trace;
mod uniform;
pub use flags::{
    FlagWrite, FlowFlagPlan, FlowFlagPlan as DagFlagPlan, ImmediateReleases, ReturnFlagPlan,
    checked_flow_flags, dag_flags, flow_flags, return_flags,
};
pub use origins::{OwnerResources, return_resources};
pub use uniform::{GuardedAction, conditional_returns, uniform_returns};

type Owners = BTreeMap<LocalId, ResourceId>;

// 显式寿命查询必须同时验证存储开闭和所有权，再按同一拓扑序处理清理。
// 纯移动槽与词法槽一样检查可用性和存储开闭，其释放由标志计划单独列出。
fn checked_order(input: &Input) -> Result<Vec<BlockId>, Failure> {
    crate::ownership::validate_flow_input(input)?;
    let order = crate::graph::validated_dag_order(input)?;
    crate::ownership::check_dag(input, &order)?;
    Ok(order)
}

// 对每个可达块，按到达它的不同路径数计费，包含入口和 Return 块。
// 因此单链也按长度收费，串联菱形在枚举或构造部分计划之前就会超限。
const MAX_PATH_PREFIXES: usize = 4096;

fn charge_block_prefixes(
    id: BlockId,
    edge: Edge,
    paths: &mut [usize],
    budget: usize,
) -> Result<usize, Failure> {
    let count = paths[id];
    let remaining = budget.checked_sub(count).ok_or(Failure::Unsupported(
        "cleanup exceeds the 4096 reachable path-prefix budget",
    ))?;
    // 每个前驱均已扣费，汇入单块的总数不会超过原始预算。
    match edge {
        Edge::Return => {}
        Edge::Goto(target) => paths[target] += count,
        Edge::Branch(left, right) => {
            paths[left] += count;
            if right != left {
                paths[right] += count;
            }
        }
    }
    Ok(remaining)
}

fn check_profile(input: &Input, order: &[BlockId]) -> Result<(), Failure> {
    let mut paths = vec![0; input.blocks.len()];
    paths[input.entry] = 1;
    let mut budget = MAX_PATH_PREFIXES;
    for &id in order {
        budget = charge_block_prefixes(id, input.blocks[id].edge, &mut paths, budget)?;
        check_effects(input, &input.blocks[id])?;
    }
    Ok(())
}

fn check_effects(input: &Input, block: &Block) -> Result<(), Failure> {
    for stmt in &block.statements {
        if let Op::CallUnit { callee, .. } = &stmt.op
            && input.callees[*callee].iter().any(|p| p.mode == Mode::Inout)
        {
            return Err(Failure::Unsupported("opaque inout may replace a resource"));
        }
    }
    Ok(())
}

// 两种同步调用都按已校验的形参模式交付整值；字段复制与分量实参不交付整根。先编号再筛选，保留原始实参位置。
fn owned_arguments<'a>(
    input: &'a Input,
    callee: usize,
    arguments: &'a [Argument],
) -> impl Iterator<Item = (usize, LocalId)> + 'a {
    input.callees[callee]
        .iter()
        .zip(arguments)
        .enumerate()
        .filter(|(_, (param, arg))| {
            param.mode == Mode::Own && arg.field.is_none() && arg.element.is_none()
        })
        .map(|(index, (_, arg))| (index, arg.local))
}

// 同一组资源操作既能传递具体身份，也能传递合流处尚未消除的分歧。
fn replay_block<T: From<ResourceId>>(
    input: &Input,
    id: BlockId,
    owners: &mut BTreeMap<LocalId, T>,
) -> Result<(), Failure> {
    replay_events(input, id, owners, |_| true, T::from, |_, _, _, _| {})
}

// 回调保留交付或析构的语句、动作、持有槽及该次资源身份。
fn replay_events<T>(
    input: &Input,
    id: BlockId,
    owners: &mut BTreeMap<LocalId, T>,
    tracked: impl Fn(LocalId) -> bool,
    mut init: impl FnMut(ResourceId) -> T,
    mut emit: impl FnMut(usize, trace::Disposition, LocalId, T),
) -> Result<(), Failure> {
    // 整图已检查所有槽。移交和赋值两端同型，未追踪的槽无需建立或携带资源实例。
    let block = &input.blocks[id];
    for (init_index, stmt) in block.statements.iter().enumerate() {
        let mut call = |callee, arguments: &[Argument]| -> Result<(), Failure> {
            for (argument, owner) in owned_arguments(input, callee, arguments) {
                if !tracked(owner) {
                    continue;
                }
                let resource = owners
                    .remove(&owner)
                    .ok_or(Failure::Invalid("checked own argument has no resource"))?;
                emit(
                    init_index,
                    trace::Disposition::Own { argument },
                    owner,
                    resource,
                );
            }
            Ok(())
        };
        match &stmt.op {
            // 存储开闭已经过整图验证。关闭空槽（包括移交后的槽）没有析构义务。
            Op::StorageLive(_) => {}
            Op::StorageDead(local) => {
                if let Some(resource) = owners.remove(local) {
                    emit(
                        init_index,
                        trace::Disposition::StorageDead,
                        *local,
                        resource,
                    );
                }
            }
            Op::Init(local) | Op::ReplaceFresh(local) => {
                if !tracked(*local) {
                    continue;
                }
                let fresh = init(ResourceId {
                    block: id,
                    init_index,
                });
                if matches!(stmt.op, Op::ReplaceFresh(_))
                    && let Some(old) = owners.remove(local)
                {
                    emit(init_index, trace::Disposition::Overwrite, *local, old);
                }
                owners.insert(*local, fresh);
            }
            Op::Move(local) | Op::MoveCapture(local) => {
                if !tracked(*local) {
                    continue;
                }
                let resource = owners
                    .remove(local)
                    .ok_or(Failure::Invalid("checked move has no source resource"))?;
                emit(init_index, trace::Disposition::Move, *local, resource);
            }
            Op::ReplaceFrom { source, to } => {
                let rhs = if tracked(source.local) {
                    Some(owners.remove(&source.local).ok_or(Failure::Invalid(
                        "checked assignment has no source resource",
                    ))?)
                } else {
                    None
                };
                if !tracked(*to) {
                    if let Some(resource) = rhs {
                        emit(init_index, trace::Disposition::Move, source.local, resource);
                    }
                    continue;
                }
                let rhs = rhs.unwrap_or_else(|| {
                    init(ResourceId {
                        block: id,
                        init_index,
                    })
                });
                // 先取出 RHS，确保同槽赋值不会析构待写回的实例。
                if let Some(old) = owners.remove(to) {
                    emit(init_index, trace::Disposition::Overwrite, *to, old);
                }
                owners.insert(*to, rhs);
            }
            Op::Transfer { from, to } | Op::BindOwn { from, to } => {
                let resource = if tracked(*from) {
                    Some(
                        owners
                            .remove(from)
                            .ok_or(Failure::Invalid("checked transfer has no source resource"))?,
                    )
                } else {
                    None
                };
                if !tracked(*to) {
                    continue;
                }
                let resource = resource.unwrap_or_else(|| {
                    init(ResourceId {
                        block: id,
                        init_index,
                    })
                });
                owners.insert(*to, resource);
            }
            Op::CallUnit {
                callee, arguments, ..
            } => call(*callee, arguments)?,
            Op::CallSharedFieldOwn {
                callee, arguments, ..
            } => call(*callee, arguments)?,
            // 入口已按范围外拒绝借用局部、写入、分量移出与闭包交付检查。
            Op::BorrowOpen { .. }
            | Op::BorrowRebind { .. }
            | Op::BorrowUse(_)
            | Op::BorrowClose(_)
            | Op::Write(_)
            | Op::MoveComponent { .. }
            | Op::Escape(_)
            | Op::ThreadCapture { .. } => {}
        }
    }
    Ok(())
}

/// 逐路径重放已检查的操作。在分支处分离持有状态，单后继直接沿用当前路径和状态。
fn visit_returns<S: Clone>(
    input: &Input,
    order: &[BlockId],
    entry: S,
    mut visit_block: impl FnMut(usize, BlockId, &mut S) -> Result<(), Failure>,
    mut at_return: impl FnMut(Vec<BlockId>, S) -> Result<(), Failure>,
) -> Result<(), Failure> {
    check_profile(input, order)?;
    let mut pending = vec![(input.entry, Vec::new(), entry)];
    while let Some((mut id, mut path, mut state)) = pending.pop() {
        loop {
            visit_block(path.len(), id, &mut state)?;
            path.push(id);
            let mut successors = input.blocks[id].edge.successors();
            let Some(next) = successors.next() else {
                at_return(path, state)?;
                break;
            };
            if let Some(other) = successors.next() {
                pending.push((other, path.clone(), state.clone()));
            }
            id = next;
        }
    }
    Ok(())
}

fn visit_return_owners(
    checked: &Checked,
    at_return: impl FnMut(Vec<BlockId>, Owners) -> Result<(), Failure>,
) -> Result<(), Failure> {
    let graph = checked.graph();
    visit_returns(
        graph.input(),
        graph.order(),
        Owners::new(),
        |_, id, owners| replay_block(graph.input(), id, owners),
        at_return,
    )
}

fn return_actions(owners: &Owners) -> Vec<Action> {
    owners
        .iter()
        .rev()
        .map(|(&owner, &resource)| Action { owner, resource })
        .collect()
}

fn validate_path(input: &Input, path: &[BlockId]) -> Result<(), Failure> {
    let mut current = input.entry;
    if path.first() != Some(&current) {
        return Err(Failure::Invalid("path must start at the entry"));
    }
    // 先验证整条路径。整图结构校验保证后继存在，只有通过边检查后才使用其索引。
    for &next in &path[1..] {
        if !input.blocks[current].edge.successors().any(|id| id == next) {
            return Err(Failure::Invalid("path does not follow a CFG edge"));
        }
        current = next;
    }
    if !matches!(input.blocks[current].edge, Edge::Return) {
        return Err(Failure::Invalid("path must end at a return"));
    }

    Ok(())
}

/// 返回指定完整路径在 Return 处的析构动作。沿途的覆盖析构可通过 trace::replay 查询。
/// 全图预算及其他分支的调用效果由 plan/verify 检查。
pub fn plan_path(checked: &Checked, path: &[BlockId]) -> Result<Vec<Action>, Failure> {
    let input = checked.graph().input();
    validate_path(input, path)?;
    let mut owners = Owners::new();
    for &id in path {
        check_effects(input, &input.blocks[id])?;
        replay_block(input, id, &mut owners)?;
    }
    Ok(return_actions(&owners))
}

/// 为每条可达正常返回路径收集出口析构动作。
pub fn plan(checked: &Checked) -> Result<Plan, Failure> {
    let mut plan = Plan::new();
    visit_return_owners(checked, |path, owners| {
        plan.insert(path, return_actions(&owners));
        Ok(())
    })?;
    Ok(plan)
}

/// 从 Checked 重建每个出口的 owner 表，验证各条路径的出口动作。
pub fn verify(checked: &Checked, candidate: &Plan) -> Result<(), Failure> {
    let mut verified_paths = 0;
    visit_return_owners(checked, |path, owners| {
        let actions = candidate
            .get(&path)
            .ok_or(Failure::Invalid("missing return path"))?;
        if actions.len() != owners.len() {
            return Err(Failure::Invalid("incorrect cleanup count on return path"));
        }
        let mut previous = None;
        for action in actions {
            if owners.get(&action.owner) != Some(&action.resource) {
                return Err(Failure::Invalid("incorrect resource or owner at return"));
            }
            // 严格递减排除重复 owner；动作数等于存活槽数保证覆盖所有资源。
            if previous.is_some_and(|owner| owner <= action.owner) {
                return Err(Failure::Invalid(
                    "cleanup must follow reverse declaration order",
                ));
            }
            previous = Some(action.owner);
        }
        verified_paths += 1;
        Ok(())
    })?;
    if candidate.len() != verified_paths {
        return Err(Failure::Invalid("candidate has an unknown return path"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::validate;
    use crate::input::{
        Argument, Block, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement, TypeClass,
    };
    use crate::ownership::analyze;

    const SITE: Span = Span { start: 1, end: 2 };

    fn block(ops: Vec<Op>, edge: Edge) -> Block {
        Block {
            statements: ops
                .into_iter()
                .map(|op| Statement { op, span: SITE })
                .collect(),
            edge,
            span: SITE,
        }
    }

    fn checked(blocks: Vec<Block>) -> Checked {
        let input = Input {
            source_len: 2,
            types: vec![TypeClass::LexicalResource],
            locals: vec![
                Local {
                    ty: 0,
                    scoped: false,
                    root: Root::Owned,
                    mutable: true
                };
                3
            ],
            callees: [Mode::Shared, Mode::Own, Mode::Inout]
                .map(|mode| vec![Parameter { ty: 0, mode }])
                .into(),
            entry: 0,
            blocks,
        };
        analyze(validate(input).unwrap()).unwrap()
    }

    fn action(owner: usize, block: usize, init_index: usize) -> Action {
        Action {
            owner,
            resource: ResourceId { block, init_index },
        }
    }

    fn call(callee: usize, local: usize) -> Op {
        Op::CallUnit {
            callee,
            reserved_receiver: false,
            arguments: vec![Argument {
                local,
                span: SITE,
                field: None,
                element: None,
                receiver: false,
                name: None,
            }],
        }
    }

    #[test]
    fn different_initializers_survive_the_join_and_transfer_with_distinct_identities() {
        let graph = checked(vec![
            block(vec![], Edge::Branch(1, 2)),
            block(vec![Op::Init(0)], Edge::Goto(3)),
            block(vec![Op::Init(0)], Edge::Goto(3)),
            block(vec![Op::Transfer { from: 0, to: 2 }], Edge::Return),
        ]);
        let left = vec![0, 1, 3];
        let right = vec![0, 2, 3];
        let mut expected = Plan::from([
            (left.clone(), vec![action(2, 1, 0)]),
            (right.clone(), vec![action(2, 2, 0)]),
        ]);
        assert_eq!(plan(&graph).unwrap(), expected);
        assert_eq!(verify(&graph, &expected), Ok(()));
        expected.insert(right, expected[&left].clone());
        assert!(matches!(
            verify(&graph, &expected),
            Err(Failure::Invalid(_))
        ));
    }

    #[test]
    fn a_conditional_move_requires_both_an_empty_and_a_nonempty_path_at_the_same_return() {
        let graph = checked(vec![
            block(vec![Op::Init(0)], Edge::Branch(2, 1)),
            block(vec![Op::Move(0)], Edge::Goto(3)),
            block(vec![], Edge::Goto(3)),
            block(vec![], Edge::Return),
        ]);
        let moved = vec![0, 1, 3];
        let kept = vec![0, 2, 3];
        let expected = Plan::from([
            (moved.clone(), vec![]),
            (kept.clone(), vec![action(0, 0, 0)]),
        ]);
        assert_eq!(plan(&graph).unwrap(), expected);
        assert_eq!(verify(&graph, &expected), Ok(()));
        let mut missing = expected.clone();
        missing.remove(&moved);
        let mut extra = expected.clone();
        extra.insert(vec![0, 3], vec![]);
        let mut swapped = expected;
        swapped.insert(moved, vec![action(0, 0, 0)]);
        swapped.insert(kept, vec![]);
        for bad in [missing, extra, swapped] {
            assert!(matches!(verify(&graph, &bad), Err(Failure::Invalid(_))));
        }
    }

    #[test]
    fn current_owners_determine_reverse_order_and_each_drops_exactly_its_resource() {
        let graph = checked(vec![block(
            vec![Op::Init(0), Op::Init(1), Op::Transfer { from: 0, to: 2 }],
            Edge::Return,
        )]);
        let later = action(2, 0, 0);
        let earlier = action(1, 0, 1);
        let candidate = |actions| Plan::from([(vec![0], actions)]);
        let expected = candidate(vec![later, earlier]);
        assert_eq!(plan(&graph).unwrap(), expected);
        assert_eq!(verify(&graph, &expected), Ok(()));
        for bad in [
            vec![earlier, later],
            vec![later],
            vec![later, later],
            vec![later, earlier, earlier],
            vec![later, action(0, 0, 1)],
            vec![action(2, 0, 1), action(1, 0, 0)],
        ] {
            assert!(matches!(
                verify(&graph, &candidate(bad)),
                Err(Failure::Invalid(_))
            ));
        }
    }

    #[test]
    fn cleanup_cost_is_bounded_even_for_ownership_accepted_diamonds() {
        let mut blocks = vec![];
        for _ in 0..16 {
            let id = blocks.len();
            blocks.push(block(vec![], Edge::Branch(id + 1, id + 2)));
            blocks.push(block(vec![], Edge::Goto(id + 3)));
            blocks.push(block(vec![], Edge::Goto(id + 3)));
        }
        blocks.push(block(vec![], Edge::Return));
        let graph = checked(blocks);
        assert!(matches!(plan(&graph), Err(Failure::Unsupported(_))));
        assert!(matches!(
            verify(&graph, &Plan::new()),
            Err(Failure::Unsupported(_))
        ));
    }

    #[test]
    fn a_straight_chain_charges_once_per_visited_block_including_its_return() {
        let chain = |len: usize| {
            let mut blocks = (1..len)
                .map(|next| block(vec![], Edge::Goto(next)))
                .collect::<Vec<_>>();
            blocks.push(block(vec![], Edge::Return));
            checked(blocks)
        };
        let graph = chain(MAX_PATH_PREFIXES);
        let expected = Plan::from([((0..MAX_PATH_PREFIXES).collect(), vec![])]);
        assert_eq!(plan(&graph).unwrap(), expected);
        assert_eq!(verify(&graph, &expected), Ok(()));
        assert!(matches!(
            plan(&chain(MAX_PATH_PREFIXES + 1)),
            Err(Failure::Unsupported(_))
        ));
    }

    #[test]
    fn reachable_opaque_inout_has_unknown_identity_while_shared_and_own_are_exact() {
        let graph = checked(vec![
            block(
                vec![Op::Init(1), Op::Init(0), call(0, 1), call(1, 0)],
                Edge::Return,
            ),
            block(vec![Op::Init(2), call(2, 2)], Edge::Return),
        ]);
        let expected = Plan::from([(vec![0], vec![action(1, 0, 0)])]);
        assert_eq!(plan(&graph).unwrap(), expected);
        assert_eq!(verify(&graph, &expected), Ok(()));
        let graph = checked(vec![
            block(vec![Op::Init(0)], Edge::Branch(1, 2)),
            block(vec![], Edge::Return),
            block(vec![call(2, 0)], Edge::Return),
        ]);
        assert!(matches!(plan(&graph), Err(Failure::Unsupported(_))));
        assert!(matches!(
            verify(&graph, &Plan::new()),
            Err(Failure::Unsupported(_))
        ));
    }
}

#[cfg(kani)]
#[path = "cleanup_kani.rs"]
mod kani_proofs;
