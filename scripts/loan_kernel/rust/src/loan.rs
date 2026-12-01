//! 同步 Unit 调用按实参源序取得权限。活跃借用只存在于该调用内。
use std::collections::BTreeMap;

use crate::input::{Argument, Local, LocalId, Mode, Parameter, Span};
use crate::ownership::{Availability, Slots, set_slot};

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
    reject: &mut impl FnMut(&'static str, LocalId, Span, Option<Span>),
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

        if mode == Mode::Inout && !locals[local].mutable {
            reject("LOAN_IMMUTABLE", local, span, None);
        } else if slots[local] != Availability::Present {
            let code = if mode == Mode::Own {
                "MOVE_UNAVAILABLE"
            } else {
                "LOAN_UNAVAILABLE"
            };
            reject(code, local, span, None);
        } else if let Some(prior) = conflict {
            reject("LOAN_CONFLICT", local, span, Some(prior));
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
