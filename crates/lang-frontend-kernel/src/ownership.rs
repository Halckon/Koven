//! 整值所有权分析。无环入口交付返回清理资格，工作列表入口检查存储寿命与值可用性。
use self::slots::{Availability, Slots, merge_slots, set_slot};
use crate::Failure;
use crate::graph::Validated;
use crate::input::{
    Argument, Block, BlockId, Edge, Input, LocalId, Op, Root, Span, Statement, TypeClass,
};
use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};

pub(crate) mod borrows;
mod loan;
mod slots;

mod linear;
mod loop_order;
mod prior_move;
pub use linear::{
    LinearRejection, flow_diagnostics, flow_diagnostics_with_quiet, linear_binding_diagnostics,
    linear_diagnostics, linear_flow_binding_diagnostics, linear_flow_diagnostics,
};
pub use prior_move::{common_prior_move, unique_prior_move};

/// 已通过整值所有权检查的输入，只能由 [`analyze`] 构造。
#[derive(Debug)]
pub struct Checked {
    graph: Validated,
}

impl Checked {
    /// 检查所依据的已校验输入。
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
            Op::StorageDead(id)
            | Op::Init(id)
            | Op::ReplaceFresh(id)
            | Op::Move(id)
            | Op::MoveCapture(id) => open(*id),
            Op::ThreadCapture { local, .. } => open(*local),
            Op::Transfer { from, to } | Op::BindOwn { from, to } => open(*from) && open(*to),
            Op::ReplaceFrom { source, to } => open(source.local) && open(*to),
            Op::CallUnit { arguments, .. } => arguments.iter().all(|arg| open(arg.local)),
            Op::CallSharedFieldOwn { arguments, .. } => arguments.iter().all(|arg| open(arg.local)),
            Op::BorrowOpen { source, .. }
            | Op::BorrowRebind { source, .. }
            | Op::Write(source)
            | Op::MoveComponent { place: source, .. }
            | Op::Escape(source) => open(source.local),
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

/// 投影先求值右侧，再提交整根替换。跨块时汇合块可能比右值的某个分支先被访问，
/// 暂存已登记的目标冲突，等可达块检查结束再决定是否采纳。
struct EvaluationOrder {
    first: Option<Rejection>,
    replacements: Vec<(Span, Span, Option<Rejection>)>,
}

impl EvaluationOrder {
    fn new(input: &Input, replacements: &[(Span, Span)]) -> Self {
        Self {
            first: None,
            replacements: replacements
                .iter()
                .filter(|(name, rhs)| {
                    name.end <= rhs.start && rhs.start < rhs.end && rhs.end <= input.source_len
                })
                .map(|&(name, rhs)| (name, rhs, None))
                .collect(),
        }
    }

    fn report(&mut self, block: &Block, index: usize, error: Rejection) {
        if error.2 == "LOAN_CONFLICT"
            && matches!(block.statements[index].op, Op::ReplaceFresh(_))
            && let Some((_, _, target)) = self
                .replacements
                .iter_mut()
                .find(|(name, ..)| *name == error.0)
        {
            keep_first(target)(index, error);
        } else {
            keep_first(&mut self.first)(index, error);
        }
    }

    fn finish(mut self) -> Option<Rejection> {
        // 内层替换先登记。只有本次右值中的拒绝能阻止检查目标，保留原始拒绝及持有来源。
        for (_, rhs, target) in self.replacements {
            if !self
                .first
                .is_some_and(|(at, ..)| rhs.start <= at.start && at.end <= rhs.end)
            {
                self.first = self.first.into_iter().chain(target).min();
            }
        }
        self.first
    }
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
    LinearBindings,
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
    // 本块中已报告拒绝的语句（见下方右值与捕获形成规则）。
    let rejected = RefCell::new(Vec::new());
    for (index, stmt) in block.statements.iter().enumerate() {
        let mut emit = |event| {
            if matches!(event, Rejected(_)) {
                rejected.borrow_mut().push(index);
            }
            observe(index, event)
        };
        if checking {
            state.check_storage(&stmt.op)?;
            borrows::check_sequence(&stmt.op, &state.held)?;
        }
        // 元素赋值未重访根时，在写入点借由根名提前检查前置可用性；重访根时由宿主前置读取，此处留给写入点按目标区间复核。
        if let Op::Write(place) = stmt.op
            && place.element.is_some()
            && let Some(name) = place.name
            && state.values[place.local] != Availability::Present
        {
            emit(Rejected((name, place.local, "LOAN_UNAVAILABLE", None)));
            continue;
        }
        // 同块中下标或右值求值已拒绝，前端不再检查目标可写性及借用冲突；右值跨块（`if` 表达式）时不追溯。
        // 同理，若实参内已有捕获形成失败，则不再按更靠前的整个实参区间报跨线程交付错误。
        if matches!(stmt.op, Op::Write(_) | Op::ThreadCapture { .. })
            && rejected.borrow().iter().any(|&earlier| {
                let inner = block.statements[earlier].span;
                stmt.span.start <= inner.start && inner.end <= stmt.span.end
            })
        {
            continue;
        }
        if let Op::Write(place) = stmt.op
            && let Some(code) = loan::write_error(&input.locals[place.local], &place)
        {
            emit(Rejected((place.span, place.local, code, None)));
            continue;
        }
        // 与持有中借用冲突的访问被拒绝且视为未发生，不派生后续的不可用诊断；
        // 作用域结束是结构事实，存储照常关闭；冲突的借用局部开启（独占持有遇上已有持有，或共享
        // 持有遇上独占持有）同样照常建立持有，宿主放置的使用与关闭才与之匹配。
        // 调用中的持有冲突交给 check_call 逐实参检查。
        if borrows::conflicts(input, state, stmt, &mut emit)
            && !matches!(stmt.op, Op::StorageDead(_) | Op::BorrowOpen { .. })
        {
            continue;
        }
        // 分量移出在冲突之后先要求根可用，再按分量与根的种类拒绝；被拒绝的移出视为未发生。
        if let Op::MoveComponent { place, element, .. } = stmt.op {
            let unavailable = state.values[place.local] != Availability::Present;
            let code = if unavailable {
                "MOVE_UNAVAILABLE"
            } else if element {
                "MOVE_ELEMENT"
            } else if input.locals[place.local].root != Root::Owned {
                "MOVE_BORROWED"
            } else {
                "MOVE_COMPONENT"
            };
            let at = if element && unavailable {
                place.name.unwrap_or(place.span)
            } else {
                place.span
            };
            emit(Rejected((at, place.local, code, None)));
            continue;
        }
        // 逃逸先要求整个局部可用，再拒绝；被拒绝的交付视为未发生（Guide 07 L0137）。
        if let Op::Escape(place) = stmt.op {
            let code = if state.values[place.local] != Availability::Present {
                "MOVE_UNAVAILABLE"
            } else {
                "CLOSURE_ESCAPE"
            };
            emit(Rejected((place.span, place.local, code, None)));
            continue;
        }
        // Inout 与 Borrow 形参槽不拥有可移出的值（前端 L0133）；被拒绝的移出视为未发生。
        // Copyable 值的复制不是移出（K4）。
        if let Some((local, at, code)) = borrowed_move_source(input, stmt) {
            emit(Rejected((at, local, code, None)));
            // 与其余交付一致，失败归因到来源，Own 形参槽与初始化目标槽按交付成功继续，不在另一侧派生空槽错误。
            if let Op::BindOwn { to, .. } | Op::Transfer { to, .. } = stmt.op {
                emit(Forget(to));
                set_slot(&mut state.values, to, Availability::Present);
            }
            continue;
        }
        let slots = &mut state.values;
        if checking
            && let Op::Init(to) | Op::Transfer { to, .. } | Op::BindOwn { to, .. } = stmt.op
            && slots[to] != Availability::Empty
        {
            return Err(Failure::Invalid("目标局部可能仍持有资源"));
        }
        if let Op::Move(from)
        | Op::MoveCapture(from)
        | Op::Transfer { from, .. }
        | Op::BindOwn { from, .. } = stmt.op
        {
            if slots[from] == Availability::Present {
                if !copyable(input, from) {
                    emit(Moved(from, stmt.span));
                }
            } else {
                emit(Rejected((stmt.span, from, "MOVE_UNAVAILABLE", None)));
            }
        }
        // 字段借用和整值交付在同根上按实参顺序检查，先交付会使后续借用读到空槽。
        let mut call = |state: &mut FlowState,
                        callee: usize,
                        arguments: &[Argument],
                        reserved_receiver: bool| {
            loan::check_call(
                input,
                callee,
                arguments,
                reserved_receiver,
                state,
                matches!(pass, FlowPass::Linear | FlowPass::LinearBindings),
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
            Op::CallUnit {
                callee,
                arguments,
                reserved_receiver,
            } => call(state, *callee, arguments, *reserved_receiver),
            Op::CallSharedFieldOwn {
                callee, arguments, ..
            } => call(state, *callee, arguments, false),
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
                    if !copyable(input, source.local) {
                        emit(Moved(source.local, source.span));
                    }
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
                    if !copyable(input, source.local) {
                        set_slot(slots, source.local, Availability::Empty);
                    }
                }
            }
            Op::Move(from) | Op::MoveCapture(from) => {
                if !copyable(input, *from) {
                    set_slot(slots, *from, Availability::Empty);
                }
            }
            Op::Transfer { from, to } | Op::BindOwn { from, to } => {
                // 正常进入或返回都以交付成功为前提。失败归因到源操作数，避免在另一侧派生空槽错误。
                // 局部声明的多错恢复允许后文继续使用新名字。仅诊断走这条路径，
                // 原转移失败仍保留在报告中，既有目标的 ReplaceFrom 不适用。
                let value = if matches!(stmt.op, Op::BindOwn { .. })
                    || (pass == FlowPass::LinearBindings && !copyable(input, *from))
                {
                    Availability::Present
                } else {
                    slots[*from]
                };
                if value == Availability::Present {
                    emit(Forget(*to));
                }
                set_slot(slots, *to, value);
                if !copyable(input, *from) {
                    set_slot(slots, *from, Availability::Empty);
                }
            }
            // 已在上方判定并跳过。
            Op::MoveComponent { .. } | Op::Escape(_) => {}
            Op::ThreadCapture {
                local,
                transferable,
            } => {
                if !transferable {
                    emit(Rejected((stmt.span, *local, "NON_TRANSFERABLE", None)));
                }
            }
            Op::Write(place) => {
                if slots[place.local] != Availability::Present {
                    emit(Rejected((
                        place.span,
                        place.local,
                        "LOAN_UNAVAILABLE",
                        None,
                    )));
                }
            }
            Op::BorrowOpen { .. }
            | Op::BorrowRebind { .. }
            | Op::BorrowUse(_)
            | Op::BorrowClose(_) => {
                borrows::transfer(
                    input,
                    &stmt.op,
                    slots,
                    &state.roots,
                    &mut state.held,
                    &mut emit,
                );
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
    recovered_verdict(input, |_, to| Some(to), &[])
}

fn recovered_verdict(
    input: &Input,
    successor: impl Fn(BlockId, BlockId) -> Option<BlockId>,
    replacements: &[(Span, Span)],
) -> Result<(), Failure> {
    let mut order = EvaluationOrder::new(input, replacements);
    let back = if order.replacements.is_empty() {
        Vec::new()
    } else {
        crate::graph::back_edges(input)
    };
    let mut original = None;
    inspect_recovery(input, successor, &back, |id, index, diagnostic, initial| {
        if !back.is_empty() {
            keep_first(&mut original)(index, diagnostic);
        }
        if initial {
            order.report(&input.blocks[id], index, diagnostic);
        }
    })?;
    // 只有原首错确为首轮已见的替换冲突时，才允许同轮右值拒绝取代它。
    if let Some(prior) = original
        && !order
            .replacements
            .iter()
            .any(|(.., target)| *target == Some(prior))
    {
        return verdict(original);
    }
    verdict(order.finish())
}

fn inspect_recovery(
    input: &Input,
    successor: impl Fn(BlockId, BlockId) -> Option<BlockId>,
    back: &[(BlockId, BlockId)],
    mut report: impl FnMut(BlockId, usize, Rejection, bool),
) -> Result<(), Failure> {
    // 每个不同的 (块, 入口状态) 按槽数计费，限制错误恢复在分支和回边上的存储开销。
    const MAX_RECOVERY_SLOTS: usize = 4096;
    let max_states = MAX_RECOVERY_SLOTS / input.locals.len().max(1);
    let mut seen = HashSet::new();
    let mut pending = VecDeque::from([(input.entry, FlowState::entry(input))]);
    // 同一状态若也能不经回边到达，先把它计入首轮。两批共用去重表和槽预算。
    let mut deferred = VecDeque::new();
    let mut initial = true;
    while let Some((id, mut state)) = pending.pop_front().or_else(|| {
        initial = false;
        deferred.pop_front()
    }) {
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
            Some(&mut |index, diagnostic| report(id, index, diagnostic, initial)),
        )?;
        for to in block.edge.successors().filter_map(|to| successor(id, to)) {
            if initial && back.contains(&(id, to)) {
                deferred.push_back((to, state.clone()));
            } else {
                pending.push_back((to, state.clone()));
            }
        }
    }
    Ok(())
}

/// 对无环的已校验输入做整值所有权检查，通过时返回 [`Checked`]。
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
/// 借用局部（BorrowOpen/Use/Close）与 Copyable 局部（K4）只由此入口检查。
pub fn check_flow(input: Input) -> Result<(), Failure> {
    validate_locals(&input, true)?;
    check_validated_flow(&input)
}

/// 移动来源和清理计划按整根交付追踪实例，不接受分量移出实参。
pub(crate) fn validate_flow_input(input: &Input) -> Result<(), Failure> {
    validate_move_only_flow(input, false)
}

fn validate_move_only_flow(input: &Input, allow_component_moves: bool) -> Result<(), Failure> {
    validate_locals(input, false)?;
    if borrows::has_borrow_ops(input) {
        return Err(Failure::Unsupported("借用局部只由 check_flow 检查"));
    }
    if has_writes_or_checks(input) {
        return Err(Failure::Unsupported(
            "写入、分量移出、逃逸与跨线程捕获只由 check_flow 检查",
        ));
    }
    validate_own_arguments(input, allow_component_moves)?;
    if has_reserved_receivers(input) {
        return Err(Failure::Unsupported("两阶段 receiver 只由 check_flow 检查"));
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
fn borrowed_move_source(input: &Input, stmt: &Statement) -> Option<(LocalId, Span, &'static str)> {
    let (local, at, code) = match &stmt.op {
        Op::MoveCapture(from) => (*from, stmt.span, "ILLEGAL_OWNED_CAPTURE"),
        Op::Move(from) | Op::Transfer { from, .. } | Op::BindOwn { from, .. } => {
            (*from, stmt.span, "MOVE_BORROWED")
        }
        Op::ReplaceFrom { source, .. } => (source.local, source.span, "MOVE_BORROWED"),
        _ => return None,
    };
    (input.locals[local].root != Root::Owned && !copyable(input, local))
        .then_some((local, at, code))
}

/// 写入、分量移出、逃逸、move 捕获与跨线程捕获检查只由 `check_flow` 支持，其余分析入口报告范围外。
pub(crate) fn has_writes_or_checks(input: &Input) -> bool {
    input.blocks.iter().flat_map(|b| &b.statements).any(|s| {
        matches!(
            s.op,
            Op::Write(_)
                | Op::MoveComponent { .. }
                | Op::Escape(_)
                | Op::MoveCapture(_)
                | Op::ThreadCapture { .. }
        )
    })
}

/// 整值查询不能将字段复制或失败的分量移出当作 Own 根交付。逐条诊断能区分分量移出。
pub(crate) fn validate_own_arguments(
    input: &Input,
    allow_component_moves: bool,
) -> Result<(), Failure> {
    for stmt in input.blocks.iter().flat_map(|block| &block.statements) {
        let Op::CallUnit {
            callee, arguments, ..
        } = &stmt.op
        else {
            continue;
        };
        for (parameter, argument) in input.callees[*callee].iter().zip(arguments) {
            if parameter.mode != crate::input::Mode::Own {
                continue;
            }
            if argument.field.is_some() && input.types[parameter.ty] == TypeClass::Copyable {
                return Err(Failure::Unsupported("字段复制只由 check_flow 检查"));
            }
            if !allow_component_moves && (argument.field.is_some() || argument.element.is_some()) {
                return Err(Failure::Unsupported("整值分析不支持分量移出实参"));
            }
        }
    }
    Ok(())
}

/// 是否含两阶段 receiver 调用（Guide 10）；与字段复制相同，只由 `check_flow` 接纳。
pub(crate) fn has_reserved_receivers(input: &Input) -> bool {
    input.blocks.iter().flat_map(|b| &b.statements).any(|s| {
        matches!(
            s.op,
            Op::CallUnit {
                reserved_receiver: true,
                ..
            }
        )
    })
}

/// Copyable 局部（K4）：Own 实参与各类移交来源是复制，不清空来源槽。
pub(super) fn copyable(input: &Input, local: LocalId) -> bool {
    input.types[input.locals[local].ty] == TypeClass::Copyable
}

/// `copyable` 只对 `check_flow` 为真：其余入口不表达复制。
pub(crate) fn validate_locals(input: &Input, copyable: bool) -> Result<(), Failure> {
    crate::graph::validate_structure(input)?;
    if input
        .locals
        .iter()
        .any(|local| match input.types[local.ty] {
            TypeClass::PureMoveOnly | TypeClass::LexicalResource => false,
            TypeClass::Copyable => !copyable,
            _ => true,
        })
    {
        return Err(Failure::Unsupported("flow requires move-only locals"));
    }
    Ok(())
}

pub(crate) fn check_validated_flow(input: &Input) -> Result<(), Failure> {
    let mut first = None;
    let needs_witness = inspect_flow(input, |_, block, state| {
        transfer_block(input, block, state, Some(&mut keep_first(&mut first)))
    })?;
    checked_verdict(input, first, needs_witness)
}

/// 按前端在循环中的报告次序选择拒绝位置（SPEC-0978）：首轮（忽略
/// 回边）有拒绝时取其中区间最前者；否则拒绝只来自回边，报在被拒绝的值于循环体内的移出处。
/// `check_flow` 仍按区间取首错，由离线 oracle 对照。需要联合路径见证时，具体状态也遵循
/// 下述循环出口规则，未指定静音循环时沿用 `check_flow` 的结果。
///
/// `quiet` 是条件或循环体另有拒绝的循环头（如返回来源或 lambda 体错误）：前端不做这些循环
/// 的回边检查（SPEC-0996）。为空时判定与 `check_flow` 相同。
///
/// `bodies` 是（循环头，循环体入口）对：循环头到循环体入口之间的块是循环条件（SPEC-1006）。首轮中
/// 循环之后的代码见一轮循环体中的移出，回边状态经整个条件送往循环出口；没有登记的循环只经循环头
/// 一块。已登记的静音循环只把首轮体末状态送至正常出口（如有），不重算条件。
/// 检查状态属于本次查询，多个查询可共享输入图。
pub fn check_flow_in_loop_order(
    input: &Input,
    quiet: &[BlockId],
    bodies: &[(BlockId, BlockId)],
) -> Result<(), Failure> {
    check_flow_in_loop_order_with_round(input, quiet, bodies).0
}

/// 同 [`check_flow_in_loop_order`]，另报告所选拒绝是否来自前端视角的首轮（循环体按循环前状态检查
/// 的一轮；没有循环时总是首轮）。只经回边造成的拒绝与需要见证的判定为 false（SPEC-1012）。
pub fn check_flow_in_loop_order_with_round(
    input: &Input,
    quiet: &[BlockId],
    bodies: &[(BlockId, BlockId)],
) -> (Result<(), Failure>, bool) {
    check_flow_in_evaluation_order(input, quiet, bodies, &[])
}

/// 同 [`check_flow_in_loop_order_with_round`]。另接收投影按求值完成次序登记的
/// `ReplaceFresh` 目标名称与右值区间。右值有拒绝时只忽略本次目标冲突，未登记时沿用原次序。
pub fn check_flow_in_evaluation_order(
    input: &Input,
    quiet: &[BlockId],
    bodies: &[(BlockId, BlockId)],
    replacements: &[(Span, Span)],
) -> (Result<(), Failure>, bool) {
    if let Err(failure) = validate_locals(input, true) {
        return (Err(failure), false);
    }
    let mut order = EvaluationOrder::new(input, replacements);
    // 静音外层循环时，正常检查的内层循环仍可能需要原不动点的移出见证。
    let mut witnesses = Vec::new();
    let needs_witness = match inspect_flow(input, |id, block, state| {
        transfer_block(
            input,
            block,
            state,
            Some(&mut |index, error| {
                order.report(block, index, error);
                if !quiet.is_empty() && matches!(error.2, "MOVE_UNAVAILABLE" | "LOAN_UNAVAILABLE") {
                    witnesses.push((id, error));
                }
            }),
        )
    }) {
        Ok(needs_witness) => needs_witness,
        Err(failure) => return (Err(failure), false),
    };
    if needs_witness {
        let next = loop_order::recovery_successor(input, quiet, bodies);
        return (recovered_verdict(input, next, replacements), false);
    }
    match loop_order::reorder(
        input,
        order.finish(),
        quiet,
        bodies,
        &witnesses,
        replacements,
    ) {
        Ok((rejection, first_round)) => (verdict(rejection), first_round),
        Err(failure) => (Err(failure), false),
    }
}

// 收敛后才检查，每个可达块只报告一次，重复区间的不同失败操作仍分别报告。
fn inspect_flow(
    input: &Input,
    mut inspect: impl FnMut(BlockId, &Block, &mut FlowState) -> Result<bool, Failure>,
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
            needs_witness |= inspect(id, &input.blocks[id], &mut state)?;
        }
    }
    Ok(needs_witness)
}

#[cfg(test)]
mod tests;
