//! 跨语句 shared 借用（借用局部）。终止点由宿主放置，内核只校验开闭序列并检查冲突。
//!
//! 持有表与可用性表同构：每个借用局部为 Present（持有）、Empty（未持有）或 Maybe，合流取上界。
//! 借用局部借整根或根的一级字段。存在持有或可能持有、且与之重叠的借用局部时，排他访问（整根的
//! 移动、替换、Own 或 Inout 实参与关闭存储，Inout 字段实参与字段写入）报告 `LOAN_CONFLICT`，主区间
//! 是冲突访问，label 是 BorrowOpen 的区间。整根与任一字段重叠，同一字段（按声明区间）与自身重叠。
use super::slots::{Availability, Slots, set_slot};
use super::{FlowEvent, FlowState};
use crate::Failure;
use crate::input::{Argument, BorrowId, Input, LocalId, Mode, Op, Span, Statement};

/// 每个借用局部的根、所借字段的声明区间（`None` 为整根）与 BorrowOpen 区间，按编号排列。
pub(super) type Roots = std::rc::Rc<[Hold]>;

/// 借用局部所借的 place 与开启区间。
pub(crate) type Hold = (LocalId, Option<Span>, Span);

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
                source: Argument {
                    local, span, field, ..
                },
            } => {
                if local >= input.locals.len()
                    || span.start < statement.span.start
                    || span.start >= span.end
                    || span.end > statement.span.end
                {
                    return Err(Failure::Invalid("借用局部的来源无效"));
                }
                if borrow >= opened.len() {
                    opened.resize(borrow + 1, None);
                }
                let place = field.map(|place| place.field.span);
                if opened[borrow]
                    .replace((local, place, statement.span))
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

/// 报告语句对持有中借用局部的根所做的排他访问，返回是否有冲突。无借用局部的输入不做额外工作。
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
    for (local, place, span) in exclusive_accesses(input, &stmt.op, stmt.span) {
        if let Some(open) = holder(&state.roots, &state.held, local, place) {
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

/// 开启要求来源可用（否则沿用 `LOAN_UNAVAILABLE`）并置为持有；读取不改变状态；关闭解除持有。
pub(super) fn transfer(
    op: &Op,
    values: &Slots,
    held: &mut Slots,
    emit: &mut impl FnMut(FlowEvent),
) {
    match *op {
        Op::BorrowOpen { borrow, source } => {
            if values[source.local] != Availability::Present {
                let rejection = (source.span, source.local, "LOAN_UNAVAILABLE", None);
                emit(FlowEvent::Rejected(rejection));
            }
            set_slot(held, borrow, Availability::Present);
        }
        Op::BorrowClose(borrow) => set_slot(held, borrow, Availability::Empty),
        _ => {}
    }
}

/// 与持有中的借用局部冲突的访问：被访问的根、字段声明区间（`None` 为整根）与访问区间。共享读取
/// 不在其中。
fn exclusive_accesses(input: &Input, op: &Op, at: Span) -> Vec<Hold> {
    let whole = |local: LocalId, span: Span| (local, None, span);
    // Copyable 局部（K4）与字段的复制是共享读取，不在其中。
    let copy = |local: LocalId| super::copyable(input, local);
    let call = |callee: usize, arguments: &[Argument]| {
        input.callees[callee]
            .iter()
            .zip(arguments)
            .filter(|(parameter, argument)| {
                parameter.mode == Mode::Inout
                    || parameter.mode == Mode::Own
                        && argument.field.is_none()
                        && !copy(argument.local)
            })
            .map(|(_, argument)| {
                let place = argument.field.map(|place| place.field.span);
                (argument.local, place, argument.span)
            })
            .collect()
    };
    match op {
        Op::Move(local) if copy(*local) => Vec::new(),
        Op::Transfer { from, .. } | Op::BindOwn { from, .. } if copy(*from) => Vec::new(),
        Op::Move(local) | Op::ReplaceFresh(local) | Op::StorageDead(local) => {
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
        Op::Write(place) => vec![(
            place.local,
            place.field.map(|place| place.field.span),
            place.span,
        )],
        Op::CallSharedFieldOwn {
            callee, arguments, ..
        } => call(*callee, arguments),
        Op::StorageLive(_)
        | Op::Init(_)
        | Op::BorrowOpen { .. }
        | Op::BorrowUse(_)
        | Op::BorrowClose(_) => Vec::new(),
    }
}

/// 与根 `local` 上的 `place`（`None` 为整根）重叠、持有或可能持有的借用局部中，开启区间最早的一个。
fn holder(
    roots: &Roots,
    held: &[Availability],
    local: LocalId,
    place: Option<Span>,
) -> Option<Span> {
    roots
        .iter()
        .zip(held)
        .filter(|((root, field, _), state)| {
            *root == local
                && **state != Availability::Empty
                && (place.is_none() || field.is_none() || *field == place)
        })
        .map(|((_, _, open), _)| *open)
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
