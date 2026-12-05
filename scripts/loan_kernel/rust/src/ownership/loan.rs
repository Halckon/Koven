//! 同步 Unit 调用按实参源序取得权限。活跃借用只存在于该调用内。
use std::collections::BTreeMap;

use super::FlowEvent;
use super::slots::{Availability, Slots, set_slot};
use crate::input::{Argument, Local, LocalId, Mode, Parameter, Span};

#[derive(Default)]
struct ActiveLoans {
    first_shared: Option<Span>,
    first_inout: Option<Span>,
}

/// 参数个数、类型身份和源码次序已经过结构校验。
pub(super) fn check_call(
    parameters: &[Parameter],
    arguments: &[Argument],
    locals: &[Local],
    slots: &mut Slots,
    linear: bool,
    emit: &mut impl FnMut(FlowEvent),
) {
    let mut active: BTreeMap<LocalId, ActiveLoans> = BTreeMap::new();
    for (parameter, argument) in parameters.iter().zip(arguments) {
        let mode = parameter.mode;
        let Argument { local, span } = *argument;
        let loans = active.entry(local).or_default();
        let conflict = match mode {
            Mode::Shared => loans.first_inout,
            Mode::Own | Mode::Inout => loans
                .first_shared
                .into_iter()
                .chain(loans.first_inout)
                .min(),
        };

        // 逐条查询先求值实参，再检查独占权限。图查询保留原来的首错优先级。
        let available = slots[local] == Availability::Present;
        let immutable = mode == Mode::Inout && !locals[local].mutable;
        let rejection = if immutable && (!linear || available) {
            Some(("LOAN_IMMUTABLE", None))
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
            emit(FlowEvent::Rejected((span, local, code, prior)));
            // 单块逐条诊断只应用成功实参。图传播和首错检查必须共用原有转移。
            if linear {
                continue;
            }
        } else if mode == Mode::Own {
            emit(FlowEvent::Moved(local, span));
        }

        match mode {
            Mode::Own => set_slot(slots, local, Availability::Empty),
            Mode::Shared => {
                loans.first_shared.get_or_insert(span);
            }
            Mode::Inout => {
                loans.first_inout.get_or_insert(span);
            }
        }
    }
}
