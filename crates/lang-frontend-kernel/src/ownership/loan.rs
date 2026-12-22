//! 同步 Unit 调用按实参源序取得权限。逐项检查已有持有与本次调用的活跃借用。
use std::collections::BTreeMap;

use super::slots::{Availability, set_slot};
use super::{FlowEvent, FlowState, borrows};
use crate::input::{
    Argument, ElementIndex, FieldAccess, Input, Local, LocalId, Mode, Root, Span, TypeClass,
};

#[derive(Default)]
struct ActiveLoans {
    first_shared: Option<Span>,
    first_inout: Option<Span>,
    /// 两阶段 receiver（Reserved）：只与激活时仍存活的实参借用和移出冲突，不与复制冲突。
    reserved: Option<Span>,
}

/// 同一调用内的访问身份。整根与同根任意投影重叠，字段与元素之间也没有分离证据。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    Whole,
    Field(Span),
    Element(ElementIndex),
}

impl Place {
    fn overlaps(self, other: Self) -> bool {
        use ElementIndex::Known;
        match (self, other) {
            (Self::Field(a), Self::Field(b)) => a == b,
            (Self::Element(Known(a)), Self::Element(Known(b))) => a == b,
            _ => true,
        }
    }
}

/// 写入和借用共用前端的静态可写规则。元素、普通 class 的 receiver 和可变 payload 字段
/// 都不替换根，但仍要求根可独占。只有原本可写的访问因捕获受限时才报 L0135。
pub(super) fn write_error(root: &Local, argument: &Argument) -> Option<&'static str> {
    let outer_writable = if argument.element.is_some() {
        true
    } else {
        match argument.field.map(|place| place.access) {
            None if argument.receiver => true,
            None | Some(FieldAccess::Inline) => root.mutable,
            Some(FieldAccess::Payload) => true,
            Some(FieldAccess::ReadOnly) => false,
        }
    };
    if !outer_writable || root.root == Root::Shared {
        Some("LOAN_IMMUTABLE")
    } else if root.root == Root::Captured {
        Some("IMMUTABLE_CAPTURE")
    } else {
        None
    }
}

/// 参数个数、类型身份和源码次序已经过结构校验。
pub(super) fn check_call(
    input: &Input,
    callee: usize,
    arguments: &[Argument],
    reserved_receiver: bool,
    state: &mut FlowState,
    linear: bool,
    emit: &mut impl FnMut(FlowEvent),
) {
    let (parameters, locals, types) = (&input.callees[callee], &input.locals, &input.types);
    let mut active: BTreeMap<(LocalId, Place), ActiveLoans> = BTreeMap::new();
    for (index, (parameter, argument)) in parameters.iter().zip(arguments).enumerate() {
        let mode = parameter.mode;
        let Argument {
            local,
            span,
            field,
            element,
            name,
            ..
        } = *argument;
        let place = match (field, element) {
            (Some(place), _) => Place::Field(place.field.span),
            (None, Some(index)) => Place::Element(index),
            (None, None) => Place::Whole,
        };
        // Copyable 局部（K4）或 Copyable 字段交给 Own 形参是复制：瞬时读取，只与已生效的独占借用
        // 冲突，不进入活跃借用表，不清空槽。字段实参的形参类型是字段类型。
        let copy = mode == Mode::Own && types[parameter.ty] == TypeClass::Copyable;
        // 先于本次调用的持有保留原开启区间。跨语句的元素重叠仍按整根判定。
        let (held, priority) = borrows::holder(
            state,
            local,
            field.map(|place| place.field.span),
            &[],
            mode == Mode::Shared || copy,
        );
        let overlapping = active
            .range((local, Place::Whole)..)
            .take_while(|((root, _), _)| *root == local)
            .filter(|((_, other), _)| place.overlaps(*other))
            .map(|(_, loans)| loans);
        let conflict = overlapping
            .flat_map(|loans| match mode {
                Mode::Shared => [None, loans.first_inout, loans.reserved],
                Mode::Own if copy => [None, loans.first_inout, None],
                Mode::Own | Mode::Inout => [loans.first_shared, loans.first_inout, loans.reserved],
            })
            .flatten()
            .min();

        // 逐条查询先求值实参，再检查独占权限。图查询保留原来的首错优先级。
        let available = state.values[local] == Availability::Present;
        // 整根与其字段都受借用根移出限制（L0133）。元素移出不受该限制。
        let move_element = mode == Mode::Own && element.is_some();
        let move_field = mode == Mode::Own && !copy && field.is_some();
        let borrowed =
            mode == Mode::Own && !copy && !move_element && locals[local].root != Root::Owned;
        // 外层的预留接收者和迭代来源，以及本次调用已经预留的接收者，都先检查移出冲突。
        let reserved = reserved_receiver
            && active
                .get(&(local, Place::Whole))
                .is_some_and(|loans| loans.reserved.is_some());
        // 带 `&` 的实参：前端先在名称处判定可用（L0131），之后才判不可变（SPEC-0976）。可能移出同样
        // 提前（SPEC-1003）：投影按循环次序检查，首轮忽略回边，首轮的可能移出只来自分支合流；首轮
        // 根仍可用的实参已在首轮报不可变，回边带来的可能移出不会越过它。
        let marked_unavailable = name.is_some() && !available;
        let rejection = if borrowed && !priority && !reserved {
            Some(("MOVE_BORROWED", None))
        } else if mode == Mode::Inout
            && (!linear || available)
            && !marked_unavailable
            && let Some(code) = write_error(&locals[local], argument)
        {
            Some((code, None))
        } else if !available {
            let code = if mode == Mode::Own {
                "MOVE_UNAVAILABLE"
            } else {
                "LOAN_UNAVAILABLE"
            };
            Some((code, None))
        } else if let Some(prior) = held.or(conflict) {
            Some(("LOAN_CONFLICT", Some(prior)))
        } else if move_field {
            Some(("MOVE_COMPONENT", None))
        } else {
            move_element.then_some(("MOVE_ELEMENT", None))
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
            // 持有冲突仅跳过当前实参。借用根、字段和元素也不能移出。其余失败沿用图的恢复转移，
            // 单块逐条诊断只应用成功实参。
            if linear || borrowed || move_element || move_field || held.is_some() {
                continue;
            }
        } else if mode == Mode::Own && !copy {
            emit(FlowEvent::Moved(local, span));
        }

        let loans = active.entry((local, place)).or_default();
        match mode {
            Mode::Own if copy => {}
            Mode::Own => set_slot(&mut state.values, local, Availability::Empty),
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

#[cfg(kani)]
#[path = "loan_kani.rs"]
mod loan_kani;
