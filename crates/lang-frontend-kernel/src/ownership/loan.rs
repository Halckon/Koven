//! 同步 Unit 调用按实参源序取得权限。活跃借用只存在于该调用内。
use std::collections::BTreeMap;

use super::FlowEvent;
use super::slots::{Availability, Slots, set_slot};
use crate::input::{
    Argument, FieldAccess, FieldPlace, Input, Local, LocalId, Mode, Root, Span, TypeClass,
};

#[derive(Default)]
struct ActiveLoans {
    first_shared: Option<Span>,
    first_inout: Option<Span>,
    /// 两阶段 receiver（Reserved）：只与激活时仍存活的实参借用和移出冲突，不与复制冲突。
    reserved: Option<Span>,
}

/// Inout 实参所落 place 的静态可写性（前端 `is_mutable_place` 与 `is_mutable_receiver_place`）：整根
/// 看根是否可变，普通 class handle 的 receiver 只要求根能力不是 `Shared`；`var` 字段按所属类型区分，
/// 普通 class 只要求根能力不是 `Shared`，其余类型要求根可变；`val` 字段不可写。
pub(super) fn writable(root: &Local, field: Option<FieldPlace>, receiver: bool) -> bool {
    let non_writable_root = matches!(root.root, Root::Shared | Root::Captured);
    match field.map(|place| place.access) {
        None if receiver => !non_writable_root,
        None | Some(FieldAccess::Inline) => root.replaceable(),
        Some(FieldAccess::Payload) => !non_writable_root,
        Some(FieldAccess::ReadOnly) => false,
    }
}

/// 不可写根的拒绝码：仅当外层 place 本身可写、只是因闭包共享捕获不可写时才报
/// `IMMUTABLE_CAPTURE`（前端 L0135）；外层 place 自身不可变（`val` / `own` 参数 / `val` 字段）
/// 仍报 `LOAN_IMMUTABLE`（前端 L0134）。
pub(super) fn immutable_code(
    root: &Local,
    field: Option<FieldPlace>,
    receiver: bool,
) -> &'static str {
    if root.root != Root::Captured {
        return "LOAN_IMMUTABLE";
    }
    let outer_writable = match field.map(|place| place.access) {
        None if receiver => true,
        None | Some(FieldAccess::Inline) => root.mutable,
        Some(FieldAccess::Payload) => true,
        Some(FieldAccess::ReadOnly) => false,
    };
    if outer_writable {
        "IMMUTABLE_CAPTURE"
    } else {
        "LOAN_IMMUTABLE"
    }
}

/// 参数个数、类型身份和源码次序已经过结构校验。
pub(super) fn check_call(
    input: &Input,
    callee: usize,
    arguments: &[Argument],
    reserved_receiver: bool,
    slots: &mut Slots,
    linear: bool,
    emit: &mut impl FnMut(FlowEvent),
) {
    let (parameters, locals, types) = (&input.callees[callee], &input.locals, &input.types);
    // 按 (根, 字段声明区间) 记录；整根（`None`）与同根任一字段重叠，同一字段与自身重叠。
    let mut active: BTreeMap<(LocalId, Option<Span>), ActiveLoans> = BTreeMap::new();
    for (index, (parameter, argument)) in parameters.iter().zip(arguments).enumerate() {
        let mode = parameter.mode;
        let Argument {
            local,
            span,
            field,
            receiver,
            name,
        } = *argument;
        let place = field.map(|place| place.field.span);
        // Copyable 局部（K4）或 Copyable 字段交给 Own 形参是复制：瞬时读取，只与已生效的独占借用
        // 冲突，不进入活跃借用表，不清空槽，也不是从借用根移出。带字段的 Own 实参只能是复制。
        let copy = mode == Mode::Own
            && (field.is_some() || types[locals[local].ty] == TypeClass::Copyable);
        let overlapping = active
            .range(
                (local, None)
                    ..=(
                        local,
                        Some(Span {
                            start: usize::MAX,
                            end: usize::MAX,
                        }),
                    ),
            )
            .filter(|((_, other), _)| place.is_none() || other.is_none() || *other == place)
            .map(|(_, loans)| loans);
        let conflict = overlapping
            .flat_map(|loans| match mode {
                Mode::Shared => [None, loans.first_inout, loans.reserved],
                Mode::Own if copy => [None, loans.first_inout, None],
                Mode::Own | Mode::Inout => [loans.first_shared, loans.first_inout, loans.reserved],
            })
            .flatten()
            .min();
        let loans = active.entry((local, place)).or_default();

        // 逐条查询先求值实参，再检查独占权限。图查询保留原来的首错优先级。
        let available = slots[local] == Availability::Present;
        let immutable = mode == Mode::Inout && !writable(&locals[local], field, receiver);
        // Inout 与 Borrow 形参槽不拥有可移出的值（前端 L0133），先于可用性判定。
        let borrowed = mode == Mode::Own && !copy && locals[local].root != Root::Owned;
        // 带 `&` 的实参：前端先在名称处判定可用（L0131），之后才判不可变（SPEC-0976）。可能移出同样
        // 提前（SPEC-1003）：投影按循环次序检查，首轮忽略回边，首轮的可能移出只来自分支合流；首轮
        // 根仍可用的实参已在首轮报不可变，回边带来的可能移出不会越过它。
        let marked_unavailable = name.is_some() && !available;
        let rejection = if borrowed {
            Some(("MOVE_BORROWED", None))
        } else if immutable && (!linear || available) && !marked_unavailable {
            let element = index == 0 && argument.element_target_root().is_some();
            Some((
                immutable_code(&locals[local], field, receiver || element),
                None,
            ))
        } else if !available {
            let code = if mode == Mode::Own {
                "MOVE_UNAVAILABLE"
            } else {
                "LOAN_UNAVAILABLE"
            };
            Some((code, None))
        } else {
            conflict.map(|prior| ("LOAN_CONFLICT", Some(prior)))
        };
        if let Some((code, prior)) = rejection {
            // 不可用报在名称处，其余（不可变、冲突、借用根移出）报在 `span`。
            let unavailable = matches!(code, "MOVE_UNAVAILABLE" | "LOAN_UNAVAILABLE");
            let at = if unavailable {
                name.unwrap_or(span)
            } else {
                span
            };
            emit(FlowEvent::Rejected((at, local, code, prior)));
            // 单块逐条诊断只应用成功实参。图传播和首错检查必须共用原有转移；
            // 被拒绝的借用根移出不曾发生，两种模式都不转移。
            if linear || borrowed {
                continue;
            }
        } else if mode == Mode::Own && !copy {
            emit(FlowEvent::Moved(local, span));
        }

        match mode {
            Mode::Own if copy => {}
            Mode::Own => set_slot(slots, local, Availability::Empty),
            Mode::Shared => {
                loans.first_shared.get_or_insert(span);
            }
            Mode::Inout if reserved_receiver && index == 0 => loans.reserved = Some(span),
            Mode::Inout => {
                loans.first_inout.get_or_insert(span);
            }
        }
    }
}
