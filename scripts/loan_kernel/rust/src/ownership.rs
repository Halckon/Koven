//! 整值所有权分析。无环入口交付返回清理资格，工作列表入口检查存储寿命与值可用性。
use self::slots::{Availability, Slots, merge_slots, set_slot};
use crate::Failure;
use crate::graph::Validated;
use crate::input::{Argument, Block, BlockId, Edge, Input, LocalId, Op, Root, Span, Statement};
use std::collections::{HashSet, VecDeque};

pub(crate) mod borrows;
mod loan;
mod slots;

mod linear;
mod prior_move;
pub use linear::{LinearRejection, linear_diagnostics};
pub use prior_move::{common_prior_move, unique_prior_move};

#[derive(Debug)]
pub struct Checked {
    graph: Validated,
}

impl Checked {
    pub fn graph(&self) -> &Validated {
        &self.graph
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct FlowState {
    // 两种入口事实分别共享，写入其中一种时保留另一种的快照。
    values: Slots,
    storage: Slots,
    /// 借用局部的持有表，按编号排列；根表在整次分析中不变。
    held: Slots,
    roots: borrows::Roots,
}

impl FlowState {
    fn entry(input: &Input) -> Self {
        Self {
            values: vec![Availability::Empty; input.locals.len()].into(),
            storage: input
                .locals
                .iter()
                .map(|local| {
                    if local.scoped {
                        Availability::Empty
                    } else {
                        Availability::Present
                    }
                })
                .collect::<Vec<_>>()
                .into(),
            held: Vec::new().into(),
            roots: Vec::new().into(),
        }
        .with_borrows(input)
    }

    // 结构校验已确认根表有效；无借用操作的输入得到空表。
    fn with_borrows(mut self, input: &Input) -> Self {
        let roots = borrows::roots(input).unwrap_or_default();
        self.held = vec![Availability::Empty; roots.len()].into();
        self.roots = roots.into();
        self
    }

    fn check_storage(&self, op: &Op) -> Result<(), Failure> {
        let open = |id: LocalId| self.storage[id] == Availability::Present;
        let valid = match op {
            Op::StorageLive(id) => self.storage[*id] == Availability::Empty,
            Op::StorageDead(id) | Op::Init(id) | Op::ReplaceFresh(id) | Op::Move(id) => open(*id),
            Op::Transfer { from, to } | Op::BindOwn { from, to } => open(*from) && open(*to),
            Op::ReplaceFrom { source, to } => open(source.local) && open(*to),
            Op::CallUnit { arguments, .. } => arguments.iter().all(|arg| open(arg.local)),
            Op::CallSharedFieldOwn { arguments, .. } => arguments.iter().all(|arg| open(arg.local)),
            Op::BorrowOpen { source, .. } => open(source.local),
            Op::BorrowUse(_) | Op::BorrowClose(_) => true,
        };
        if !valid {
            return Err(Failure::Invalid("局部的存储开闭状态不允许此操作"));
        }
        Ok(())
    }
}

type Rejection = (Span, LocalId, &'static str, Option<Span>);

// 只有成功交付才能解释后续的空槽。恢复造成的清空不产生移动来源。
enum FlowEvent {
    Rejected(Rejection),
    Moved(LocalId, Span),
    Forget(LocalId),
}

fn keep_first(first: &mut Option<Rejection>) -> impl FnMut(usize, Rejection) + '_ {
    |_, diagnostic| *first = Some(first.map_or(diagnostic, |previous| previous.min(diagnostic)))
}

fn verdict(first: Option<Rejection>) -> Result<(), Failure> {
    match first {
        Some((span, local, code, conflict)) => Err(Failure::Reject {
            code,
            local,
            span,
            conflict,
        }),
        None => Ok(()),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FlowPass {
    Propagate,
    Check,
    Linear,
}

// None 仅用于计算状态。返回是否遇到需要联合路径见证的赋值，只在入口状态收敛后采纳。
fn transfer_block(
    input: &Input,
    block: &Block,
    state: &mut FlowState,
    mut report: Option<&mut dyn FnMut(usize, Rejection)>,
) -> Result<bool, Failure> {
    let pass = if report.is_some() {
        FlowPass::Check
    } else {
        FlowPass::Propagate
    };
    visit_block(input, block, state, pass, |index, event| {
        if let FlowEvent::Rejected(error) = event
            && let Some(report) = report.as_deref_mut()
        {
            report(index, error);
        }
    })
}

fn visit_block(
    input: &Input,
    block: &Block,
    state: &mut FlowState,
    pass: FlowPass,
    mut observe: impl FnMut(usize, FlowEvent),
) -> Result<bool, Failure> {
    use FlowEvent::{Forget, Moved, Rejected};
    let checking = pass != FlowPass::Propagate;

    let mut needs_witness = false;
    for (index, stmt) in block.statements.iter().enumerate() {
        let mut emit = |event| observe(index, event);
        if checking {
            state.check_storage(&stmt.op)?;
            borrows::check_sequence(&stmt.op, &state.held)?;
        }
        // 与持有中借用冲突的访问被拒绝且视为未发生，不派生后续的不可用诊断；
        // 作用域结束是结构事实，存储照常关闭。前端只跳过冲突的那个操作数，这里跳过
        // 整条语句：同一调用中其余 own 实参的移动随之丢失，结论与首个诊断不变，
        // 只是后续诊断可能比前端少。
        if borrows::conflicts(input, state, stmt, &mut emit)
            && !matches!(stmt.op, Op::StorageDead(_))
        {
            continue;
        }
        // Inout 与 Borrow 形参槽不拥有可移出的值（前端 L0133）；被拒绝的移出视为未发生。
        if let Some((local, at)) = borrowed_move_source(input, stmt) {
            emit(Rejected((at, local, "MOVE_BORROWED", None)));
            continue;
        }
        let slots = &mut state.values;
        if checking
            && let Op::Init(to) | Op::Transfer { to, .. } | Op::BindOwn { to, .. } = stmt.op
            && slots[to] != Availability::Empty
        {
            return Err(Failure::Invalid("目标局部可能仍持有资源"));
        }
        if let Op::Move(from) | Op::Transfer { from, .. } | Op::BindOwn { from, .. } = stmt.op {
            if slots[from] == Availability::Present {
                emit(Moved(from, stmt.span));
            } else {
                emit(Rejected((stmt.span, from, "MOVE_UNAVAILABLE", None)));
            }
        }
        // 字段借用和整值交付在同根上按实参顺序检查，先交付会使后续借用读到空槽。
        let mut call = |callee: usize, arguments: &[Argument]| {
            loan::check_call(
                &input.callees[callee],
                arguments,
                &input.locals,
                slots,
                pass == FlowPass::Linear,
                &mut emit,
            );
        };
        match &stmt.op {
            Op::StorageLive(id) => {
                set_slot(&mut state.storage, *id, Availability::Present);
                emit(Forget(*id));
                set_slot(slots, *id, Availability::Empty);
            }
            Op::StorageDead(id) => {
                set_slot(&mut state.storage, *id, Availability::Empty);
                emit(Forget(*id));
                set_slot(slots, *id, Availability::Empty);
            }
            Op::CallUnit { callee, arguments } => call(*callee, arguments),
            Op::CallSharedFieldOwn {
                callee, arguments, ..
            } => call(*callee, arguments),
            Op::Init(to) | Op::ReplaceFresh(to) => {
                emit(Forget(*to));
                set_slot(slots, *to, Availability::Present);
            }
            Op::ReplaceFrom { source, to } => {
                let rhs = slots[source.local];
                if rhs != Availability::Present {
                    emit(Rejected((
                        source.span,
                        source.local,
                        "MOVE_UNAVAILABLE",
                        None,
                    )));
                } else if source.local != *to {
                    emit(Moved(source.local, source.span));
                    emit(Forget(*to));
                }
                if source.local != *to {
                    // 两槽都为 Maybe 时，逐槽合流不能证明存在两槽同时为空的路径。
                    needs_witness |=
                        rhs == Availability::Maybe && slots[*to] == Availability::Maybe;
                    // RHS 不可用的路径保留旧目标；成功路径移交原实例。
                    if rhs == Availability::Present || slots[*to] == Availability::Empty {
                        set_slot(slots, *to, rhs);
                    }
                    set_slot(slots, source.local, Availability::Empty);
                }
            }
            Op::Move(from) => set_slot(slots, *from, Availability::Empty),
            Op::Transfer { from, to } | Op::BindOwn { from, to } => {
                // 正常进入或返回都以交付成功为前提。失败归因到源操作数，避免在另一侧派生空槽错误。
                let value = if matches!(stmt.op, Op::BindOwn { .. }) {
                    Availability::Present
                } else {
                    slots[*from]
                };
                if value == Availability::Present {
                    emit(Forget(*to));
                }
                set_slot(slots, *to, value);
                set_slot(slots, *from, Availability::Empty);
            }
            Op::BorrowOpen { .. } | Op::BorrowUse(_) | Op::BorrowClose(_) => {
                borrows::transfer(&stmt.op, slots, &mut state.held, &mut emit);
            }
        }
    }
    if checking
        && matches!(block.edge, Edge::Return)
        && state.held.iter().any(|held| *held != Availability::Empty)
    {
        return Err(Failure::Invalid("Return 可能遗留未关闭的借用局部"));
    }
    if checking
        && matches!(block.edge, Edge::Return)
        && input
            .locals
            .iter()
            .zip(state.storage.iter())
            .any(|(local, storage)| local.scoped && *storage != Availability::Empty)
    {
        return Err(Failure::Invalid("Return 可能遗留未关闭的显式寿命槽"));
    }
    Ok(needs_witness)
}

// 首次到达与全空状态不同。同一入口的存储和值各自至多从确定状态增长到 Maybe。
fn merge(incoming: &mut Option<FlowState>, outgoing: &FlowState) -> bool {
    let Some(previous) = incoming else {
        *incoming = Some(outgoing.clone());
        return true;
    };
    let values_changed = merge_slots(&mut previous.values, &outgoing.values);
    let storage_changed = merge_slots(&mut previous.storage, &outgoing.storage);
    let held_changed = merge_slots(&mut previous.held, &outgoing.held);
    values_changed || storage_changed || held_changed
}

// 占用的存在性对赋值保持精确：目标在某条路径持有等价于源或旧目标在某条路径持有。
// 因此 Init/Transfer 的非空目标仍足以直接报告 Invalid。只有“可能为空”需要联合路径见证。
fn checked_verdict(
    input: &Input,
    first: Option<Rejection>,
    needs_witness: bool,
) -> Result<(), Failure> {
    if !needs_witness {
        return verdict(first);
    }
    let mut first = None;
    let mut by_source = keep_first(&mut first);
    inspect_recovery(input, move |_, index, diagnostic| {
        by_source(index, diagnostic)
    })?;
    verdict(first)
}

fn inspect_recovery(
    input: &Input,
    mut report: impl FnMut(BlockId, usize, Rejection),
) -> Result<(), Failure> {
    // 每个不同的 (块, 入口状态) 按槽数计费，限制错误恢复在分支和回边上的存储开销。
    const MAX_RECOVERY_SLOTS: usize = 4096;
    let max_states = MAX_RECOVERY_SLOTS / input.locals.len().max(1);
    let mut seen = HashSet::new();
    let mut pending = VecDeque::from([(input.entry, FlowState::entry(input))]);
    while let Some((id, mut state)) = pending.pop_front() {
        if !seen.insert((id, state.clone())) {
            continue;
        }
        if seen.len() > max_states {
            return Err(Failure::Unsupported(
                "赋值诊断超出具体入口状态的 4096 槽预算",
            ));
        }
        let block = &input.blocks[id];
        transfer_block(
            input,
            block,
            &mut state,
            Some(&mut |index, diagnostic| report(id, index, diagnostic)),
        )?;
        for successor in block.edge.successors() {
            pending.push_back((successor, state.clone()));
        }
    }
    Ok(())
}

pub fn analyze(graph: Validated) -> Result<Checked, Failure> {
    check_dag(graph.input(), graph.order())?;
    Ok(Checked { graph })
}

// 调用者已验证结构与可达拓扑序。
pub(crate) fn check_dag(input: &Input, order: &[BlockId]) -> Result<(), Failure> {
    let mut incoming = vec![None; input.blocks.len()];
    incoming[input.entry] = Some(FlowState::entry(input));
    let mut first = None;
    let mut needs_witness = false;
    for &id in order {
        let mut state = incoming[id].take().expect("可达块在拓扑遍历时已有入口状态");
        let block = &input.blocks[id];
        needs_witness |=
            transfer_block(input, block, &mut state, Some(&mut keep_first(&mut first)))?;
        for successor in block.edge.successors() {
            merge(&mut incoming[successor], &state);
        }
    }
    checked_verdict(input, first, needs_witness)
}

/// 检查 PureMoveOnly 和词法资源的存储与整值可用性，支持回边。
/// 借用局部（BorrowOpen/Use/Close）只由此入口检查。
pub fn check_flow(input: Input) -> Result<(), Failure> {
    validate_flow_locals(&input)?;
    check_validated_flow(&input)
}

/// 其余基于流的分析（逐条诊断、移动来源、清理计划）不表达借用局部。
pub(crate) fn validate_flow_input(input: &Input) -> Result<(), Failure> {
    validate_flow_locals(input)?;
    if borrows::has_borrow_ops(input) {
        return Err(Failure::Unsupported("借用局部只由 check_flow 检查"));
    }
    if input.locals.iter().any(|local| local.root != Root::Owned) {
        return Err(Failure::Unsupported(
            "Inout 与 Borrow 形参根只由 check_flow 检查",
        ));
    }
    Ok(())
}

/// 语句级移出（调用实参另由 `loan::check_call` 判定）的来源若是 Exclusive 或 Shared 根，返回该根与
/// 诊断区间。
fn borrowed_move_source(input: &Input, stmt: &Statement) -> Option<(LocalId, Span)> {
    let (local, at) = match &stmt.op {
        Op::Move(from) | Op::Transfer { from, .. } | Op::BindOwn { from, .. } => (*from, stmt.span),
        Op::ReplaceFrom { source, .. } => (source.local, source.span),
        _ => return None,
    };
    (input.locals[local].root != Root::Owned).then_some((local, at))
}

fn validate_flow_locals(input: &Input) -> Result<(), Failure> {
    crate::graph::validate_structure(input)?;
    // Exclusive 根可整值替换，Shared 根不可；两者都绑定调用者的 place，从入口开放。
    if input.locals.iter().any(|local| match local.root {
        Root::Owned => false,
        Root::Exclusive => !local.mutable || local.scoped,
        Root::Shared => local.mutable || local.scoped,
    }) {
        return Err(Failure::Invalid("根能力与可变性或寿命不符"));
    }
    if input.locals.iter().any(|local| {
        !matches!(
            input.types[local.ty],
            crate::input::TypeClass::PureMoveOnly | crate::input::TypeClass::LexicalResource
        )
    }) {
        return Err(Failure::Unsupported("flow requires move-only locals"));
    }
    Ok(())
}

pub(crate) fn check_validated_flow(input: &Input) -> Result<(), Failure> {
    let mut first = None;
    let needs_witness = inspect_flow(input, |block, state| {
        transfer_block(input, block, state, Some(&mut keep_first(&mut first)))
    })?;
    checked_verdict(input, first, needs_witness)
}

// 收敛后才检查，每个可达块只报告一次，重复区间的不同失败操作仍分别报告。
fn inspect_flow(
    input: &Input,
    mut inspect: impl FnMut(&Block, &mut FlowState) -> Result<bool, Failure>,
) -> Result<bool, Failure> {
    let incoming = crate::graph::flow_entries(
        input,
        FlowState::entry(input),
        |id, state| transfer_block(input, &input.blocks[id], state, None).map(|_| ()),
        merge,
    )?;

    let mut needs_witness = false;
    for (id, state) in incoming.into_iter().enumerate() {
        if let Some(mut state) = state {
            needs_witness |= inspect(&input.blocks[id], &mut state)?;
        }
    }
    Ok(needs_witness)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::validate;
    use crate::input::{
        Argument, Block, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement, TypeClass,
    };
    use std::rc::Rc;

    fn span(start: usize) -> Span {
        Span {
            start,
            end: start + 1,
        }
    }

    fn block(ops: &[(Op, usize)], edge: Edge) -> Block {
        Block {
            statements: ops
                .iter()
                .map(|(op, pos)| Statement {
                    op: op.clone(),
                    span: match op {
                        Op::CallUnit { arguments, .. } => Span {
                            start: *pos,
                            end: arguments.last().map_or(*pos + 1, |arg| arg.span.end + 1),
                        },
                        _ => span(*pos),
                    },
                })
                .collect(),
            edge,
            span: span(0),
        }
    }

    fn check(blocks: Vec<Block>) -> Result<Checked, Failure> {
        check_calls(blocks, &[], false)
    }

    fn call(callee: usize, args: &[(usize, usize)]) -> Op {
        Op::CallUnit {
            callee,
            arguments: args
                .iter()
                .map(|&(local, pos)| Argument {
                    local,
                    span: span(pos),
                })
                .collect(),
        }
    }

    fn check_calls(
        blocks: Vec<Block>,
        signatures: &[&[Mode]],
        mutable: bool,
    ) -> Result<Checked, Failure> {
        let graph = validate(Input {
            source_len: 100,
            types: vec![TypeClass::LexicalResource],
            locals: vec![
                Local {
                    ty: 0,
                    scoped: false,
                    root: Root::Owned,
                    mutable
                };
                2
            ],
            callees: signatures
                .iter()
                .map(|modes| {
                    modes
                        .iter()
                        .map(|&mode| Parameter { ty: 0, mode })
                        .collect()
                })
                .collect(),
            entry: 0,
            blocks,
        })?;
        analyze(graph)
    }

    // 根槽 0 默认开放，显式寿命槽 1 即便没有任何标记也从关闭状态进入。
    fn scoped_input(blocks: Vec<Block>) -> Input {
        Input {
            source_len: 100,
            types: vec![TypeClass::LexicalResource],
            locals: vec![
                Local {
                    ty: 0,
                    mutable: true,
                    scoped: false,
                    root: Root::Owned,
                },
                Local {
                    ty: 0,
                    mutable: true,
                    scoped: true,
                    root: Root::Owned,
                },
            ],
            callees: vec![vec![
                Parameter {
                    ty: 0,
                    mode: Mode::Shared
                };
                2
            ]],
            entry: 0,
            blocks,
        }
    }

    #[test]
    fn pure_move_only_values_have_no_trace_events_or_return_plan_eligibility() {
        let mut input = scoped_input(vec![block(&[(Op::Init(0), 1)], Edge::Return)]);
        input.types.push(TypeClass::PureMoveOnly);
        input.locals[0].ty = 1;
        assert_eq!(check_flow(input.clone()), Ok(()));
        assert!(matches!(
            validate(input.clone()),
            Err(Failure::Unsupported(_))
        ));
        use crate::cleanup::trace;
        assert_eq!(trace::replay(&input, &[0]), Ok(vec![]));
        assert_eq!(trace::all_returns(&input), Ok([(vec![0], vec![])].into()));
        for class in [TypeClass::Copyable, TypeClass::Unknown, TypeClass::Error] {
            input.types[1] = class;
            assert!(matches!(
                trace::replay(&input, &[0]),
                Err(Failure::Unsupported(_))
            ));
            assert!(matches!(
                trace::all_returns(&input),
                Err(Failure::Unsupported(_))
            ));
            assert!(matches!(
                check_flow(input.clone()),
                Err(Failure::Unsupported(_))
            ));
        }
        input.blocks.push(block(&[(Op::Move(9), 5)], Edge::Return));
        assert!(matches!(check_flow(input), Err(Failure::Invalid(_))));
    }

    #[test]
    fn joins_share_unchanged_facts_and_detach_only_when_the_lattice_grows() {
        let input = scoped_input(vec![]);
        let empty = FlowState::entry(&input);
        let mut joined = None;
        assert!(merge(&mut joined, &empty));
        assert!(Rc::ptr_eq(&joined.as_ref().unwrap().values, &empty.values));
        let mut full = empty.clone();
        set_slot(&mut full.values, 0, Availability::Present);
        assert!(merge(&mut joined, &full));
        let stable = joined.as_ref().unwrap().clone();
        assert!(stable.values[0] == Availability::Maybe);
        assert!(empty.values[0] == Availability::Empty);
        assert!(Rc::ptr_eq(&stable.storage, &empty.storage));
        // 已吸收的分支再次进入队列时，保留原先共享的收敛结果。
        assert!(!merge(&mut joined, &empty));
        assert!(Rc::ptr_eq(&stable.values, &joined.unwrap().values));
    }

    #[test]
    fn a_join_must_merge_storage_even_when_the_value_changed() {
        let closed = FlowState::entry(&scoped_input(vec![]));
        let mut initialized = closed.clone();
        set_slot(&mut initialized.storage, 1, Availability::Present);
        set_slot(&mut initialized.values, 1, Availability::Present);

        // 一臂开启并初始化局部，另一臂未进入该作用域。两种事实都必须合流。
        let mut joined = Some(closed);
        assert!(merge(&mut joined, &initialized));
        let joined = joined.unwrap();
        assert!(joined.values[1] == Availability::Maybe);
        assert!(joined.storage[1] == Availability::Maybe);
    }

    #[test]
    fn closed_storage_prohibits_each_operand_even_without_a_lifetime_marker() {
        for access in [
            Op::Init(1),
            Op::Move(1),
            Op::Transfer { from: 1, to: 0 },
            Op::Transfer { from: 0, to: 1 },
            call(0, &[(0, 31), (1, 32)]),
        ] {
            let ops = [(access, 30)];
            let cfg = scoped_input(vec![block(&ops, Edge::Return)]);
            assert!(
                matches!(check_flow(cfg), Err(Failure::Invalid(_))),
                "{ops:?}"
            );
        }
    }

    #[test]
    fn open_and_closed_empty_storage_at_a_join_does_not_authorize_access_or_return() {
        for ops in [
            vec![(Op::Init(1), 40), (Op::StorageDead(1), 41)],
            vec![(Op::StorageLive(1), 40), (Op::StorageDead(1), 41)],
            vec![(Op::StorageDead(1), 40)],
            vec![],
        ] {
            let cfg = scoped_input(vec![
                block(&[], Edge::Branch(1, 2)),
                block(&[(Op::StorageLive(1), 10)], Edge::Goto(3)),
                block(&[], Edge::Goto(3)),
                block(&ops, Edge::Return),
            ]);
            assert!(
                matches!(check_flow(cfg), Err(Failure::Invalid(_))),
                "{ops:?}"
            );
        }
    }

    #[test]
    fn closing_an_open_maybe_initialized_slot_allows_each_loop_iteration_to_reopen_it() {
        let cfg = scoped_input(vec![
            block(&[], Edge::Branch(1, 4)),
            block(&[(Op::StorageLive(1), 10)], Edge::Branch(2, 3)),
            block(&[(Op::Init(1), 20)], Edge::Goto(3)),
            block(&[(Op::StorageDead(1), 30)], Edge::Goto(0)),
            block(&[], Edge::Return),
        ]);
        assert_eq!(check_flow(cfg), Ok(()));

        // 首轮开启合法；该回边绕过关闭操作，第二轮会重复开启。
        let missing_close = scoped_input(vec![
            block(&[], Edge::Branch(1, 2)),
            block(&[(Op::StorageLive(1), 10)], Edge::Goto(1)),
            block(&[], Edge::Return),
        ]);
        assert!(matches!(
            check_flow(missing_close),
            Err(Failure::Invalid(_))
        ));
    }

    #[test]
    fn only_reachable_storage_markers_exceed_return_only_cleanup_profile() {
        let life = [(Op::StorageLive(1), 10), (Op::StorageDead(1), 11)];
        let cfg = scoped_input(vec![block(&life, Edge::Return)]);
        assert!(matches!(
            validate(cfg).and_then(analyze),
            Err(Failure::Unsupported(_))
        ));

        let unreachable = scoped_input(vec![block(&[], Edge::Return), block(&life, Edge::Return)]);
        assert!(validate(unreachable).and_then(analyze).is_ok());
        // 非法引用和对根槽的边界操作在不可达块也属于输入结构错误。
        for id in [0, 2] {
            for marker in [Op::StorageLive(id), Op::StorageDead(id)] {
                let cfg = scoped_input(vec![
                    block(&life, Edge::Return),
                    block(&[(marker, 20)], Edge::Return),
                ]);
                assert!(matches!(check_flow(cfg.clone()), Err(Failure::Invalid(_))));
                assert!(matches!(
                    validate(cfg).and_then(analyze),
                    Err(Failure::Invalid(_))
                ));
            }
        }
    }

    #[test]
    fn simultaneous_borrows_allow_repeated_shared_and_independent_inout_then_release() {
        use Mode::{Inout, Own, Shared};
        let ops = [
            (Op::Init(0), 1),
            (Op::Init(1), 2),
            (call(0, &[(0, 15), (1, 16), (0, 17)]), 10),
            (call(1, &[(0, 25)]), 20),
            (call(2, &[(0, 35), (1, 36)]), 30),
            (Op::Init(0), 40),
            (Op::Init(1), 41),
        ];
        check_calls(
            vec![block(&ops, Edge::Return)],
            &[&[Shared, Inout, Shared], &[Inout], &[Own, Own]],
            true,
        )
        .unwrap();
    }

    #[test]
    fn conflicts_point_at_argument_and_earliest_overlapping_loan() {
        use Mode::{Inout, Own, Shared};
        for (modes, args, conflict) in [
            (
                vec![Shared, Shared, Inout],
                vec![(0, 11), (0, 12), (0, 19)],
                11,
            ),
            (vec![Shared, Own], vec![(0, 11), (0, 19)], 11),
            (vec![Inout, Own], vec![(0, 11), (0, 19)], 11),
            (vec![Inout, Shared], vec![(0, 11), (0, 19)], 11),
            (vec![Inout, Inout], vec![(0, 11), (0, 19)], 11),
        ] {
            let ops = [(Op::Init(0), 1), (call(0, &args), 10)];
            assert_eq!(
                check_calls(vec![block(&ops, Edge::Return)], &[&modes], true).unwrap_err(),
                Failure::Reject {
                    code: "LOAN_CONFLICT",
                    local: 0,
                    span: span(19),
                    conflict: Some(span(conflict))
                }
            );
        }
    }

    #[test]
    fn move_in_one_arm_reaches_every_argument_mode_after_join() {
        use Mode::{Inout, Own, Shared};
        for (mode, code) in [
            (Inout, "LOAN_UNAVAILABLE"),
            (Shared, "LOAN_UNAVAILABLE"),
            (Own, "MOVE_UNAVAILABLE"),
        ] {
            let blocks = vec![
                block(&[(Op::Init(1), 1)], Edge::Branch(1, 2)),
                block(&[(call(0, &[(1, 11)]), 10)], Edge::Goto(3)),
                block(&[], Edge::Goto(3)),
                block(&[(call(1, &[(1, 31)]), 30)], Edge::Return),
            ];
            assert_eq!(
                check_calls(blocks, &[&[Own], &[mode]], true).unwrap_err(),
                Failure::Reject {
                    code,
                    local: 1,
                    span: span(31),
                    conflict: None
                }
            );
        }
    }

    #[test]
    fn immutable_inout_has_priority_and_diagnostics_use_argument_positions() {
        use Mode::{Inout, Own, Shared};
        let ops = [(Op::Move(0), 50), (call(0, &[(1, 21)]), 20)];
        assert_eq!(
            check_calls(vec![block(&ops, Edge::Return)], &[&[Inout]], false).unwrap_err(),
            Failure::Reject {
                code: "LOAN_IMMUTABLE",
                local: 1,
                span: span(21),
                conflict: None
            }
        );
        let ops = [(Op::Init(0), 1), (call(0, &[(0, 11), (0, 15)]), 10)];
        assert_eq!(
            check_calls(vec![block(&ops, Edge::Return)], &[&[Own, Shared]], true).unwrap_err(),
            Failure::Reject {
                code: "LOAN_UNAVAILABLE",
                local: 0,
                span: span(15),
                conflict: None
            }
        );
    }

    #[test]
    fn different_initializers_on_both_arms_allow_a_transfer_after_the_join() {
        let checked = check(vec![
            block(&[], Edge::Branch(1, 2)),
            block(&[(Op::Init(0), 10)], Edge::Goto(3)),
            block(&[(Op::Init(0), 20)], Edge::Goto(3)),
            block(&[(Op::Transfer { from: 0, to: 1 }, 30)], Edge::Goto(4)),
            block(&[(Op::Move(1), 40), (Op::Init(0), 41)], Edge::Return),
        ])
        .unwrap();
        assert_eq!(checked.graph().input().blocks.len(), 5);
    }

    #[test]
    fn consuming_on_one_arm_rejects_both_kinds_of_read_at_the_join() {
        for read in [Op::Move(0), Op::Transfer { from: 0, to: 1 }] {
            let result = check(vec![
                block(&[(Op::Init(0), 1)], Edge::Branch(2, 1)),
                block(&[(Op::Move(0), 10)], Edge::Goto(3)),
                block(&[], Edge::Goto(3)),
                block(&[(read, 39)], Edge::Return),
            ]);
            assert_eq!(
                result.unwrap_err(),
                Failure::Reject {
                    code: "MOVE_UNAVAILABLE",
                    local: 0,
                    span: span(39),
                    conflict: None,
                }
            );
        }
    }

    #[test]
    fn either_arm_holding_the_destination_forbids_writing_at_the_join() {
        for write in [Op::Init(1), Op::Transfer { from: 0, to: 1 }] {
            let result = check(vec![
                block(&[(Op::Init(0), 1)], Edge::Branch(1, 2)),
                block(&[], Edge::Goto(3)),
                block(&[(Op::Init(1), 20)], Edge::Goto(3)),
                block(&[(write, 39)], Edge::Return),
            ]);
            assert!(matches!(result, Err(Failure::Invalid(_))));
        }
    }

    #[test]
    fn transfer_recovery_from_an_empty_source_leaves_destination_empty() {
        let ops = [(Op::Transfer { from: 0, to: 1 }, 1), (Op::Init(1), 3)];
        assert_eq!(
            check(vec![block(&ops, Edge::Return)]).unwrap_err(),
            Failure::Reject {
                code: "MOVE_UNAVAILABLE",
                local: 0,
                span: span(1),
                conflict: None
            }
        );
    }

    #[test]
    fn transfer_recovery_from_a_maybe_source_preserves_both_path_outcomes() {
        let after_transfer = |op| {
            vec![
                block(&[], Edge::Branch(1, 2)),
                block(&[(Op::Init(0), 5)], Edge::Goto(3)),
                block(&[], Edge::Goto(3)),
                block(&[(Op::Transfer { from: 0, to: 1 }, 40)], Edge::Goto(4)),
                block(&[(op, 20)], Edge::Return),
            ]
        };
        // 后执行的 Move 源码位置在前，用首诊断验证目标并非必定可用。
        assert_eq!(
            check(after_transfer(Op::Move(1))).unwrap_err(),
            Failure::Reject {
                code: "MOVE_UNAVAILABLE",
                local: 1,
                span: span(20),
                conflict: None
            }
        );
        assert!(matches!(
            check(after_transfer(Op::Init(1))),
            Err(Failure::Invalid(_))
        ));
    }

    #[test]
    fn first_rejection_uses_source_order_and_invalid_graphs_take_precedence() {
        for edge in [Edge::Branch(1, 2), Edge::Branch(2, 1)] {
            let branches = |right: &[(Op, usize)]| {
                vec![
                    block(&[], edge),
                    block(&[(Op::Move(0), 50)], Edge::Return),
                    block(right, Edge::Return),
                ]
            };
            assert_eq!(
                check(branches(&[(Op::Move(1), 10)])).unwrap_err(),
                Failure::Reject {
                    code: "MOVE_UNAVAILABLE",
                    local: 1,
                    span: span(10),
                    conflict: None,
                }
            );
            assert!(matches!(
                check(branches(&[(Op::Init(0), 60), (Op::Init(0), 61)])),
                Err(Failure::Invalid(_))
            ));
        }
    }

    #[test]
    fn entry_slots_and_transferred_sources_are_unavailable() {
        for ops in [
            vec![(Op::Move(1), 60)],
            vec![
                (Op::Init(1), 10),
                (Op::Transfer { from: 1, to: 0 }, 20),
                (Op::Move(1), 60),
            ],
        ] {
            assert_eq!(
                check(vec![block(&ops, Edge::Return)]).unwrap_err(),
                Failure::Reject {
                    code: "MOVE_UNAVAILABLE",
                    local: 1,
                    span: span(60),
                    conflict: None,
                }
            );
        }
    }

    /// T2 有界穷举实测：在所有生成的带回边 4 块 2 槽（含显式存储寿命）CFG 上，
    /// 直接计量 `graph::flow_entries` 实际触发的块转移次数 `transfers`，
    /// 断言严格满足 `transfers <= reachable_blocks * (1 + 2 * S)`。
    #[test]
    fn t2_worklist_transfer_count_respects_b_times_1_plus_2s_bound() {
        let body_ops: Vec<Vec<(Op, usize)>> = vec![
            vec![],
            vec![(Op::Init(0), 10)],
            vec![(Op::Move(0), 10)],
            vec![(Op::ReplaceFresh(0), 10)],
            vec![(Op::StorageLive(1), 10)],
            vec![(Op::StorageLive(1), 10), (Op::Init(1), 12)],
            vec![(Op::StorageDead(1), 10)],
            vec![
                (Op::StorageLive(1), 10),
                (Op::Init(1), 12),
                (Op::StorageDead(1), 14),
            ],
        ];

        let mut tested = 0usize;
        let mut max_transfers = 0usize;
        for h_op in &[vec![], vec![(Op::Init(0), 1)]] {
            for b1 in &body_ops {
                for b2 in &body_ops {
                    let input = scoped_input(vec![
                        block(h_op, Edge::Branch(1, 2)),
                        block(b1, Edge::Branch(0, 3)),
                        block(b2, Edge::Branch(1, 3)),
                        block(&[], Edge::Return),
                    ]);
                    if validate_flow_input(&input).is_err() {
                        continue;
                    }
                    let mut transfers = 0usize;
                    let incoming = crate::graph::flow_entries(
                        &input,
                        FlowState::entry(&input),
                        |id, state| {
                            transfers += 1;
                            transfer_block(&input, &input.blocks[id], state, None).map(|_| ())
                        },
                        merge,
                    )
                    .expect("flow_entries succeeds on structurally valid CFG");
                    let reachable_blocks = incoming.iter().filter(|s| s.is_some()).count();
                    let bound = reachable_blocks * (1 + 2 * input.locals.len());
                    assert!(
                        transfers <= bound,
                        "T2 bound violated: transfers={transfers} > B*(1+2S)={bound} (B={reachable_blocks}, S={})",
                        input.locals.len()
                    );
                    // Post-convergence fixed-point soundness: one more pass across every reachable
                    // edge must not grow any successor entry state.
                    for (id, entry_state) in incoming.iter().enumerate() {
                        let Some(mut out) = entry_state.clone() else {
                            continue;
                        };
                        transfer_block(&input, &input.blocks[id], &mut out, None)
                            .expect("post-convergence transfer succeeds");
                        for succ in input.blocks[id].edge.successors() {
                            let mut succ_state = incoming[succ].clone();
                            assert!(
                                !merge(&mut succ_state, &out),
                                "T2 fixed-point violated on edge {id} -> {succ}: flow_entries stopped early"
                            );
                        }
                    }
                    max_transfers = max_transfers.max(transfers);
                    tested += 1;
                }
            }
        }
        assert_eq!(tested, 2 * body_ops.len() * body_ops.len());
        assert!(
            max_transfers > 4,
            "expected multi-pass worklist convergence, got max_transfers={max_transfers}"
        );
    }
}
