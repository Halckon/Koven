//! 跨语句借用（借用局部，共享或独占）。终止点由宿主放置，内核只校验开闭序列并检查冲突。
//!
//! 持有表与可用性表同构：每个借用局部为 Present（持有）、Empty（未持有）或 Maybe，合流取上界。
//! 借用局部借整根或根的一级字段。存在持有或可能持有、且与之重叠的借用局部时，排他访问（整根的
//! 移动、替换、Own 或 Inout 实参与关闭存储，Inout 字段实参与字段写入）报告 `LOAN_CONFLICT`，主区间
//! 是冲突访问，label 是 BorrowOpen 的区间。整根与任一字段重叠，同一字段（按声明区间）与自身重叠。
//! 下标分离仅在调用内有效；对照跨语句持有时，元素访问按其容器根判定重叠。
//!
//! 独占持有（闭包捕获提案 L0）只借本函数局部的整根（Guide 07：mutating closure 只写本函数的局部
//! `var`）：持有期间与之重叠的共享读取（Shared 实参、Copyable 与字段的复制、Copyable 局部的移交与
//! 替换来源、共享借用局部的开启）同样冲突；开启独占持有本身是排他访问，并要求根可写（同 Inout 实参，
//! 不可写先于不可用）。
use super::slots::{Availability, Slots, set_slot};
use super::{FlowEvent, FlowState};
use crate::Failure;
use crate::input::{Argument, BorrowId, Input, LocalId, Mode, Op, Root, Span, Statement};

/// 每个借用局部的根、所借字段的声明区间（`None` 为整根）、BorrowOpen 区间与是否独占，按编号排列。
pub(super) type Roots = std::rc::Rc<[Hold]>;

/// 借用局部所借的 place、开启区间与是否独占。
pub(crate) type Hold = (LocalId, Option<Span>, Span, bool);

/// 一次访问：被访问的根、字段声明区间（`None` 为整根）与访问区间。
type Access = (LocalId, Option<Span>, Span);

/// 输入是否含借用局部操作。只有 `check_flow` 支持它们，其余分析入口报告范围外。
pub(crate) fn has_borrow_ops(input: &Input) -> bool {
    input.blocks.iter().flat_map(|b| &b.statements).any(|s| {
        matches!(
            s.op,
            Op::BorrowOpen { .. } | Op::BorrowUse(_) | Op::BorrowClose(_)
        )
    })
}

/// 校验借用局部操作的结构并给出根表：编号稠密、每个编号恰有一处 BorrowOpen、根为已声明局部、
/// 来源区间位于语句区间内，Use/Close 只引用已开启的编号。
pub(crate) fn roots(input: &Input) -> Result<Vec<Hold>, Failure> {
    let mut opened: Vec<Option<Hold>> = Vec::new();
    let mut referenced = 0;
    // 稠密编号各有一处开启，合法编号必小于语句总数；先界定，再做加法与分配。
    let statements = input
        .blocks
        .iter()
        .map(|b| b.statements.len())
        .sum::<usize>();
    for statement in input.blocks.iter().flat_map(|b| &b.statements) {
        if let Op::BorrowOpen { borrow, .. } | Op::BorrowUse(borrow) | Op::BorrowClose(borrow) =
            statement.op
            && borrow >= statements
        {
            return Err(Failure::Invalid("借用局部编号越界"));
        }
        match statement.op {
            Op::BorrowOpen {
                borrow,
                source:
                    Argument {
                        local,
                        span,
                        field,
                        name,
                        ..
                    },
                exclusive,
            } => {
                if exclusive
                    && (field.is_some()
                        || input
                            .locals
                            .get(local)
                            .is_some_and(|root| root.root != Root::Owned))
                {
                    return Err(Failure::Invalid("独占借用局部只借本函数局部的整根"));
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
                    .replace((local, place, origin, exclusive))
                    .is_some()
                {
                    return Err(Failure::Invalid("借用局部须恰有一处开启"));
                }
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
    opened
        .into_iter()
        .map(|root| root.ok_or(Failure::Invalid("借用局部须恰有一处开启")))
        .collect()
}

/// 报告语句对持有中借用局部的根所做的冲突访问（排他访问对任一持有，共享读取对独占持有），返回是否
/// 有冲突。无借用局部的输入不做额外工作。
pub(super) fn conflicts(
    input: &Input,
    state: &FlowState,
    stmt: &Statement,
    emit: &mut impl FnMut(FlowEvent),
) -> bool {
    if state.roots.is_empty() {
        return false;
    }
    let mut conflicted = false;
    let exclusive = exclusive_accesses(input, &stmt.op, stmt.span);
    let shared = shared_accesses(input, &stmt.op, stmt.span);
    let accesses = exclusive.into_iter().map(|access| (access, false));
    for ((local, place, span), only_exclusive) in
        accesses.chain(shared.into_iter().map(|access| (access, true)))
    {
        if let Some(open) = holder(&state.roots, &state.held, local, place, only_exclusive) {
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
/// 并置为持有；读取不改变状态；关闭解除持有。
pub(super) fn transfer(
    input: &Input,
    op: &Op,
    values: &Slots,
    held: &mut Slots,
    emit: &mut impl FnMut(FlowEvent),
) {
    match *op {
        Op::BorrowOpen {
            borrow,
            source,
            exclusive,
        } => {
            // 与 Inout 实参相同，不可写先于不可用。
            if exclusive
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
        Op::BorrowClose(borrow) => set_slot(held, borrow, Availability::Empty),
        _ => {}
    }
}

/// 与任一持有中的借用局部冲突的排他访问。共享读取不在其中。
fn exclusive_accesses(input: &Input, op: &Op, at: Span) -> Vec<Access> {
    let whole = |local: LocalId, span: Span| (local, None, span);
    // Copyable 局部（K4）与字段的复制是共享读取，不在其中。
    let copy = |local: LocalId| super::copyable(input, local);
    let call = |callee: usize, arguments: &[Argument]| {
        input.callees[callee]
            .iter()
            .zip(arguments)
            .filter(|(parameter, argument)| match parameter.mode {
                // 不可写的实参无法取得独占权限，由 check_call 先报可写性或可用性错误。
                Mode::Inout => {
                    super::loan::write_error(&input.locals[argument.local], argument).is_none()
                }
                Mode::Own => argument.field.is_none() && !copy(argument.local),
                Mode::Shared => false,
            })
            .map(|(_, argument)| {
                let place = argument.field.map(|place| place.field.span);
                (argument.local, place, argument.span)
            })
            .collect()
    };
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
            let mut accesses = vec![whole(*to, at)];
            if source.local != *to && !copy(source.local) {
                accesses.push(whole(source.local, source.span));
            }
            accesses
        }
        Op::CallUnit {
            callee, arguments, ..
        } => call(*callee, arguments),
        // 逃逸只是检查点，不访问 place。
        Op::Escape(_) => Vec::new(),
        Op::Write(place) | Op::MoveComponent { place, .. } => vec![(
            place.local,
            place.field.map(|place| place.field.span),
            place.span,
        )],
        Op::CallSharedFieldOwn {
            callee, arguments, ..
        } => call(*callee, arguments),
        Op::BorrowOpen {
            source,
            exclusive: true,
            ..
        } => vec![whole(source.local, source.span)],
        Op::StorageLive(_)
        | Op::Init(_)
        | Op::BorrowOpen { .. }
        | Op::BorrowUse(_)
        | Op::BorrowClose(_) => Vec::new(),
    }
}

/// 只与独占持有冲突的共享读取：调用中不是排他访问的实参（Shared 实参、Copyable 与字段的复制）、
/// Copyable 局部的移交与复制来源，以及共享借用局部的开启。
fn shared_accesses(input: &Input, op: &Op, at: Span) -> Vec<Access> {
    let copy = |local: LocalId| super::copyable(input, local);
    let call = |callee: usize, arguments: &[Argument]| -> Vec<Access> {
        input.callees[callee]
            .iter()
            .zip(arguments)
            .filter(|(parameter, argument)| {
                !(parameter.mode == Mode::Inout
                    || parameter.mode == Mode::Own
                        && argument.field.is_none()
                        && !copy(argument.local))
            })
            .map(|(_, argument)| {
                let place = argument.field.map(|place| place.field.span);
                (argument.local, place, argument.span)
            })
            .collect()
    };
    match op {
        Op::Move(local) | Op::MoveCapture(local) if copy(*local) => vec![(*local, None, at)],
        Op::Transfer { from, .. } | Op::BindOwn { from, .. } if copy(*from) => {
            vec![(*from, None, at)]
        }
        Op::ReplaceFrom { source, to } if source.local != *to && copy(source.local) => {
            vec![(source.local, None, source.span)]
        }
        Op::CallUnit {
            callee, arguments, ..
        } => call(*callee, arguments),
        Op::CallSharedFieldOwn {
            callee, arguments, ..
        } => call(*callee, arguments),
        Op::BorrowOpen {
            source,
            exclusive: false,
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
        _ => Vec::new(),
    }
}

/// 与根 `local` 上的 `place`（`None` 为整根）重叠、持有或可能持有的借用局部中，开启区间最早的一个；
/// `only_exclusive` 时只看独占持有。
fn holder(
    roots: &Roots,
    held: &[Availability],
    local: LocalId,
    place: Option<Span>,
    only_exclusive: bool,
) -> Option<Span> {
    roots
        .iter()
        .zip(held)
        .filter(|((root, field, _, exclusive), state)| {
            *root == local
                && (*exclusive || !only_exclusive)
                && **state != Availability::Empty
                && (place.is_none() || field.is_none() || *field == place)
        })
        .map(|((_, _, open, _), _)| *open)
        .min()
}

/// 开闭序列的宿主错误：重复开启、在未持有时读取或关闭。
pub(super) fn check_sequence(op: &Op, held: &[Availability]) -> Result<(), Failure> {
    let state = |borrow: BorrowId| held[borrow];
    let valid = match *op {
        Op::BorrowOpen { borrow, .. } => state(borrow) == Availability::Empty,
        Op::BorrowUse(borrow) | Op::BorrowClose(borrow) => state(borrow) == Availability::Present,
        _ => true,
    };
    if !valid {
        return Err(Failure::Invalid("借用局部的开闭序列无效"));
    }
    Ok(())
}
