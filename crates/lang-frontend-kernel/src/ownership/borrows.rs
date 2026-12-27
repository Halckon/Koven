//! 跨语句借用（借用局部，共享或独占）。终止点由宿主放置，内核只校验开闭序列并检查冲突。
//!
//! 持有表与可用性表同构：每个借用局部为 Present（持有）、Empty（未持有）或 Maybe，合流取上界。
//! 借用局部借整根或字段链。存在持有或可能持有、且与之重叠的借用局部时，排他访问（整根的
//! 移动、替换、Own 或 Inout 实参与关闭存储，Inout 字段实参与字段写入）报告 `LOAN_CONFLICT`，主区间
//! 是冲突访问，label 是 BorrowOpen 的来源区间。整根与任一字段重叠，字段链按声明路径比较前缀。
//! 下标分离仅在调用内有效；对照跨语句持有时，元素访问按其容器根判定重叠。
//!
//! 独占持有（闭包捕获提案 L0）只借本函数局部的整根（Guide 07：mutating closure 只写本函数的局部
//! `var`）：持有期间与之重叠的共享读取（Shared 实参、Copyable 与字段的复制、Copyable 局部的移交与
//! 替换来源、共享借用局部的开启）同样冲突；开启独占持有本身是排他访问，并要求根可写（同 Inout 实参，
//! 不可写先于不可用）。
use super::slots::{Availability, Slots, set_slot};
use super::{FlowEvent, FlowState};
use crate::Failure;
use crate::input::{
    Argument, BorrowId, BorrowKind, FieldPlace, Input, LocalId, Op, Root, Span, Statement,
};

/// 每个借用局部的根、所借字段的声明区间（`None` 为整根）、BorrowOpen 区间与持有种类，按编号排列。
pub(super) type Roots = std::rc::Rc<[Hold]>;

/// 借用局部所借的 place、开启区间与持有种类。
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct Hold {
    local: LocalId,
    field: Option<Span>,
    tail: Box<[Span]>,
    open: Span,
    kind: BorrowKind,
}

/// 一次访问：被访问的根、字段声明区间（`None` 为整根）与访问区间。
type Access = (LocalId, Option<Span>, Span);

/// 输入是否含借用局部操作。只有 `check_flow` 支持它们，其余分析入口报告范围外。
pub(crate) fn has_borrow_ops(input: &Input) -> bool {
    input.blocks.iter().flat_map(|b| &b.statements).any(|s| {
        matches!(
            s.op,
            Op::BorrowOpen { .. } | Op::BorrowRebind { .. } | Op::BorrowUse(_) | Op::BorrowClose(_)
        )
    })
}

/// 校验借用局部操作的结构并给出根表：编号稠密、每个编号恰有一处 BorrowOpen、根为已声明局部、
/// 来源区间位于语句区间内，Use/Close 只引用已开启的编号。
pub(crate) fn roots(input: &Input) -> Result<Vec<Hold>, Failure> {
    let mut opened: Vec<Option<Hold>> = Vec::new();
    let mut referenced = 0;
    let mut rebound = Vec::new();
    // 稠密编号各有一处开启，合法编号必小于语句总数；先界定，再做加法与分配。
    let statements = input
        .blocks
        .iter()
        .map(|b| b.statements.len())
        .sum::<usize>();
    for statement in input.blocks.iter().flat_map(|b| &b.statements) {
        if let Op::BorrowOpen { borrow, .. }
        | Op::BorrowRebind { borrow, .. }
        | Op::BorrowUse(borrow)
        | Op::BorrowClose(borrow) = statement.op
            && borrow >= statements
        {
            return Err(Failure::Invalid("借用局部编号越界"));
        }
        match statement.op {
            Op::BorrowOpen {
                borrow,
                ref tail,
                source:
                    Argument {
                        local,
                        span,
                        field,
                        name,
                        ..
                    },
                kind,
            } => {
                if kind == BorrowKind::Exclusive
                    && (field.is_some()
                        || input
                            .locals
                            .get(local)
                            .is_some_and(|root| root.root != Root::Owned))
                {
                    return Err(Failure::Invalid("独占借用局部只借本函数局部的整根"));
                }
                if kind == BorrowKind::Reserved && field.is_some() {
                    return Err(Failure::Invalid("两阶段接收者只能预留整根"));
                }
                if local >= input.locals.len()
                    || span.start < statement.span.start
                    || span.start >= span.end
                    || span.end > statement.span.end
                {
                    return Err(Failure::Invalid("借用局部的来源无效"));
                }
                let origin = match name {
                    Some(origin) => {
                        if origin.start < statement.span.start
                            || origin.start >= origin.end
                            || origin.end > statement.span.end
                        {
                            return Err(Failure::Invalid("借用局部的冲突来源区间无效"));
                        }
                        origin
                    }
                    None => statement.span,
                };
                if borrow >= opened.len() {
                    opened.resize(borrow + 1, None);
                }
                let place = field.map(|place| place.field.span);
                if opened[borrow]
                    .replace(Hold {
                        local,
                        field: place,
                        tail: tail.iter().map(|p| p.field.span).collect(),
                        open: origin,
                        kind,
                    })
                    .is_some()
                {
                    return Err(Failure::Invalid("借用局部须恰有一处开启"));
                }
            }
            Op::BorrowRebind { borrow, source } => {
                if source.local >= input.locals.len()
                    || source.field.is_some()
                    || source.element.is_some()
                    || source.receiver
                    || source.span.start < statement.span.start
                    || source.span.start >= source.span.end
                    || source.span.end > statement.span.end
                {
                    return Err(Failure::Invalid("游标换绑的来源须折算到整根"));
                }
                rebound.push(borrow);
                referenced = referenced.max(borrow + 1);
            }
            Op::BorrowUse(borrow) | Op::BorrowClose(borrow) => {
                referenced = referenced.max(borrow + 1);
            }
            _ => {}
        }
    }
    if referenced > opened.len() {
        return Err(Failure::Invalid("借用局部须恰有一处开启"));
    }
    let holds = opened
        .into_iter()
        .map(|root| root.ok_or(Failure::Invalid("借用局部须恰有一处开启")))
        .collect::<Result<Vec<_>, _>>()?;
    // 按字段持有的游标换绑到同根的另一字段会失去保护，所以游标只以整根共享开启。
    if rebound
        .iter()
        .any(|&id| holds[id].field.is_some() || holds[id].kind != BorrowKind::Shared)
    {
        return Err(Failure::Invalid("可换绑的游标须以整根共享开启"));
    }
    Ok(holds)
}

/// 报告语句对持有中借用局部的根所做的冲突访问（排他访问对任一持有，共享读取对独占持有），返回是否
/// 有冲突。调用由 `loan::check_call` 逐实参查询持有，不能在此跳过整次调用。
pub(super) fn conflicts(
    input: &Input,
    state: &FlowState,
    stmt: &Statement,
    emit: &mut impl FnMut(FlowEvent),
) -> bool {
    if state.roots.is_empty() {
        return false;
    }
    // 先交付 RHS，再独占赋值目标。即使是同槽赋值，RHS 移出失败仍定位在右侧。
    // 不可用与借用根无权移出的诊断由 visit_block 的正常移交路径给出。
    if let Op::ReplaceFrom { source, .. } = stmt.op {
        let local = source.local;
        let copy = super::copyable(input, local);
        let (open, priority) = holder(state, local, None, &[], copy);
        if state.values[local] != Availability::Present
            || !copy && !priority && input.locals[local].root != Root::Owned
        {
            return false;
        }
        if let Some(open) = open {
            emit(FlowEvent::Rejected((
                source.span,
                local,
                "LOAN_CONFLICT",
                Some(open),
            )));
            return true;
        }
    }
    let mut conflicted = false;
    let exclusive = exclusive_accesses(input, &stmt.op, stmt.span);
    let shared = shared_accesses(input, &stmt.op, stmt.span);
    let accesses = exclusive.into_iter().map(|access| (access, false));
    for ((local, place, span), only_exclusive) in
        accesses.chain(shared.into_iter().map(|access| (access, true)))
    {
        let tail = match &stmt.op {
            Op::MoveComponent { tail, .. } => tail.as_ref(),
            _ => &[],
        };
        if let (Some(open), priority) = holder(state, local, place, tail, only_exclusive) {
            // 与 check_call 一致，借用根上的字段先报无权移出。预留接收者和迭代来源仍先查冲突。
            if !priority
                && matches!(stmt.op, Op::MoveComponent { element: false, .. })
                && input.locals[local].root != Root::Owned
            {
                continue;
            }
            conflicted = true;
            emit(FlowEvent::Rejected((
                span,
                local,
                "LOAN_CONFLICT",
                Some(open),
            )));
        }
    }
    conflicted
}

/// 开启要求来源可用（否则沿用 `LOAN_UNAVAILABLE`），独占开启还要求根可写（否则 `LOAN_IMMUTABLE`），
/// 并置为持有；换绑要求来源可用且与开启时同根（否则 `BORROW_ROOT`），持有不变；读取不改变状态；
/// 关闭解除持有。
pub(super) fn transfer(
    input: &Input,
    op: &Op,
    values: &Slots,
    roots: &[Hold],
    held: &mut Slots,
    emit: &mut impl FnMut(FlowEvent),
) {
    match *op {
        Op::BorrowOpen {
            borrow,
            source,
            kind,
            ..
        } => {
            // 与 Inout 实参相同，不可写先于不可用。
            if kind == BorrowKind::Exclusive
                && let Some(code) = super::loan::write_error(&input.locals[source.local], &source)
            {
                let rejection = (source.span, source.local, code, None);
                emit(FlowEvent::Rejected(rejection));
            } else if values[source.local] != Availability::Present {
                let rejection = (source.span, source.local, "LOAN_UNAVAILABLE", None);
                emit(FlowEvent::Rejected(rejection));
            }
            set_slot(held, borrow, Availability::Present);
        }
        Op::BorrowRebind { borrow, source } => {
            // 右侧先求值，来源不可用先于不同根。
            let rejection = if values[source.local] != Availability::Present {
                Some(("LOAN_UNAVAILABLE", None))
            } else if source.local != roots[borrow].local {
                Some(("BORROW_ROOT", Some(roots[borrow].open)))
            } else {
                None
            };
            if let Some((code, label)) = rejection {
                emit(FlowEvent::Rejected((
                    source.span,
                    source.local,
                    code,
                    label,
                )));
            }
        }
        Op::BorrowClose(borrow) => set_slot(held, borrow, Availability::Empty),
        _ => {}
    }
}

/// 与任一持有中的借用局部冲突的排他访问。共享读取不在其中。
fn exclusive_accesses(input: &Input, op: &Op, at: Span) -> Vec<Access> {
    let whole = |local: LocalId, span: Span| (local, None, span);
    // Copyable 局部（K4）与字段的复制是共享读取，不在其中。
    let copy = |local: LocalId| super::copyable(input, local);
    match op {
        // 借用根不能交给 move 闭包。先由 borrowed_move_source 报 L0138，不申请排他访问。
        Op::MoveCapture(local) if input.locals[*local].root != Root::Owned => Vec::new(),
        Op::Move(local) | Op::MoveCapture(local) if copy(*local) => Vec::new(),
        Op::Transfer { from, .. } | Op::BindOwn { from, .. } if copy(*from) => Vec::new(),
        Op::Move(local)
        | Op::MoveCapture(local)
        | Op::ReplaceFresh(local)
        | Op::StorageDead(local) => {
            vec![whole(*local, at)]
        }
        Op::Transfer { from, .. } | Op::BindOwn { from, .. } => vec![whole(*from, at)],
        Op::ReplaceFrom { source, to } => {
            let mut accesses = vec![whole(*to, source.name.unwrap_or(at))];
            if source.local != *to && !copy(source.local) {
                accesses.push(whole(source.local, source.span));
            }
            accesses
        }
        // 逃逸与跨线程捕获能力检查不访问 place。
        Op::Escape(_) | Op::ThreadCapture { .. } => Vec::new(),
        Op::Write(place) | Op::MoveComponent { place, .. } => vec![(
            place.local,
            place.field.map(|place| place.field.span),
            place.span,
        )],
        Op::BorrowOpen {
            source,
            kind: BorrowKind::Exclusive,
            ..
        } => vec![whole(source.local, source.span)],
        Op::CallUnit { .. }
        | Op::CallSharedFieldOwn { .. }
        | Op::StorageLive(_)
        | Op::Init(_)
        | Op::BorrowOpen { .. }
        | Op::BorrowRebind { .. }
        | Op::BorrowUse(_)
        | Op::BorrowClose(_) => Vec::new(),
    }
}

/// 只与独占持有冲突的共享读取。替换来源在 conflicts 中先于目标检查。
fn shared_accesses(input: &Input, op: &Op, at: Span) -> Vec<Access> {
    let copy = |local: LocalId| super::copyable(input, local);
    match op {
        Op::Move(local) | Op::MoveCapture(local) if copy(*local) => vec![(*local, None, at)],
        Op::Transfer { from, .. } | Op::BindOwn { from, .. } if copy(*from) => {
            vec![(*from, None, at)]
        }
        Op::BorrowOpen {
            source,
            kind: BorrowKind::Shared | BorrowKind::Reserved | BorrowKind::IterationSource,
            ..
        } => vec![(
            source.local,
            source.field.map(|place| place.field.span),
            // 整根的隐藏保留无单独的冲突来源。开始保留与已有独占持有冲突时，
            // 标在完整实参上。transfer 仍以 source.span 在根名处检查可用性。
            if source.field.is_none() && source.name.is_none() {
                at
            } else {
                source.span
            },
        )],
        Op::BorrowRebind { source, .. } => vec![(source.local, None, source.span)],
        _ => Vec::new(),
    }
}

/// 在重叠持有中分别查找最早的冲突来源和是否须优先检查移出冲突。
/// 预留接收者或迭代来源能改变错误优先级，标签仍指向最早的持有。`only_exclusive` 只看独占持有。
pub(super) fn holder(
    state: &FlowState,
    local: LocalId,
    place: Option<Span>,
    tail: &[FieldPlace],
    only_exclusive: bool,
) -> (Option<Span>, bool) {
    let mut first: Option<Span> = None;
    let mut priority = false;
    for (loan, &held) in state.roots.iter().zip(state.held.iter()) {
        if loan.local == local
            && (loan.kind == BorrowKind::Exclusive || !only_exclusive)
            && held != Availability::Empty
            && (place.is_none() || loan.field.is_none() || loan.field == place)
            // 两边中较短的路径耗尽时仍是前缀。只有首个不同的声明才能分离访问。
            && loan.tail.iter().zip(tail).all(|(left, right)| *left == right.field.span)
        {
            first = Some(first.map_or(loan.open, |prior| prior.min(loan.open)));
            priority |= matches!(
                loan.kind,
                BorrowKind::Reserved | BorrowKind::IterationSource
            );
        }
    }
    (first, priority)
}

/// 开闭序列的宿主错误：重复开启、在未持有时换绑、读取或关闭。
pub(super) fn check_sequence(op: &Op, held: &[Availability]) -> Result<(), Failure> {
    let state = |borrow: BorrowId| held[borrow];
    let valid = match *op {
        Op::BorrowOpen { borrow, .. } => state(borrow) == Availability::Empty,
        Op::BorrowRebind { borrow, .. } | Op::BorrowUse(borrow) | Op::BorrowClose(borrow) => {
            state(borrow) == Availability::Present
        }
        _ => true,
    };
    if !valid {
        return Err(Failure::Invalid("借用局部的开闭序列无效"));
    }
    Ok(())
}

#[cfg(kani)]
#[path = "borrows_kani.rs"]
mod borrows_kani;
