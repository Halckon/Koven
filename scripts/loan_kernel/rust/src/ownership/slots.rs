//! 存储和值各用一张槽表。只在事实改变时分离共享快照。
use crate::input::LocalId;
use std::rc::Rc;

/// 存储或其值在所有到达路径上均不存在、均存在，或仅部分路径存在。
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Availability {
    Empty,
    Present,
    Maybe,
}

pub(super) type Slots = Rc<Vec<Availability>>;

pub(super) fn set_slot(slots: &mut Slots, local: LocalId, value: Availability) {
    if slots[local] != value {
        Rc::make_mut(slots)[local] = value;
    }
}

pub(super) fn merge_slots(prior: &mut Slots, next: &Slots) -> bool {
    if Rc::ptr_eq(prior, next) {
        return false;
    }
    let mut changed = false;
    for (index, &new) in next.iter().enumerate() {
        if prior[index] != new && prior[index] != Availability::Maybe {
            Rc::make_mut(prior)[index] = Availability::Maybe;
            changed = true;
        }
    }
    changed
}
