//! Kani bounded verification harnesses for `ownership::slots` semilattice laws
//! and `merge_slots` monotonicity / `changed`-flag exactness (ADR-0050 Phase A).
use super::{Availability, Slots, merge_slots};

fn any_availability() -> Availability {
    let tag: u8 = kani::any();
    kani::assume(tag < 3);
    match tag {
        0 => Availability::Empty,
        1 => Availability::Present,
        _ => Availability::Maybe,
    }
}

fn le(a: Availability, b: Availability) -> bool {
    a == b || b == Availability::Maybe
}

#[kani::proof]
fn merge_single_slot_semilattice_and_changed_exactness() {
    let a = any_availability();
    let b = any_availability();

    let mut lhs: Slots = vec![a].into();
    let rhs: Slots = vec![b].into();
    let changed = merge_slots(&mut lhs, &rhs);
    let ab = lhs[0];

    // Idempotence, upper bound, and exactness of `changed`.
    assert!(le(a, ab));
    assert!(le(b, ab));
    assert_eq!(changed, ab != a);
    if a == b {
        assert_eq!(ab, a);
        assert!(!changed);
    }

    // Commutativity.
    let mut rev: Slots = vec![b].into();
    let rhs_a: Slots = vec![a].into();
    let _ = merge_slots(&mut rev, &rhs_a);
    assert_eq!(ab, rev[0]);
}

#[kani::proof]
fn merge_two_slots_is_associative_and_monotone() {
    let a0 = any_availability();
    let a1 = any_availability();
    let b0 = any_availability();
    let b1 = any_availability();
    let c0 = any_availability();
    let c1 = any_availability();

    let mut ab: Slots = vec![a0, a1].into();
    let sb: Slots = vec![b0, b1].into();
    let sc: Slots = vec![c0, c1].into();
    let _ = merge_slots(&mut ab, &sb);
    let _ = merge_slots(&mut ab, &sc);

    let mut bc: Slots = vec![b0, b1].into();
    let _ = merge_slots(&mut bc, &sc);
    let mut a_bc: Slots = vec![a0, a1].into();
    let _ = merge_slots(&mut a_bc, &bc);

    assert_eq!(ab[0], a_bc[0]);
    assert_eq!(ab[1], a_bc[1]);
    assert!(le(a0, ab[0]) && le(b0, ab[0]) && le(c0, ab[0]));
    assert!(le(a1, ab[1]) && le(b1, ab[1]) && le(c1, ab[1]));
}

#[kani::proof]
fn merge_slots_shared_rc_is_noop() {
    let a0 = any_availability();
    let a1 = any_availability();
    let mut lhs: Slots = vec![a0, a1].into();
    let same = std::rc::Rc::clone(&lhs);
    let changed = merge_slots(&mut lhs, &same);
    assert!(!changed);
    assert!(std::rc::Rc::ptr_eq(&lhs, &same));
}

#[kani::proof]
fn set_slot_updates_exact_index_and_preserves_sharing_on_noop() {
    let a0 = any_availability();
    let a1 = any_availability();
    let a2 = any_availability();
    let idx: usize = kani::any();
    kani::assume(idx < 3);
    let val = any_availability();

    let mut slots: Slots = vec![a0, a1, a2].into();
    let before = std::rc::Rc::clone(&slots);
    let unchanged = before[idx] == val;

    super::set_slot(&mut slots, idx, val);

    assert_eq!(slots[idx], val);
    if idx != 0 {
        assert_eq!(slots[0], a0);
    }
    if idx != 1 {
        assert_eq!(slots[1], a1);
    }
    if idx != 2 {
        assert_eq!(slots[2], a2);
    }
    assert_eq!(std::rc::Rc::ptr_eq(&slots, &before), unchanged);
}

#[kani::proof]
fn merge_slots_preserves_rc_sharing_when_unchanged_and_maybe_absorbs() {
    let a0 = any_availability();
    let a1 = any_availability();
    let b0 = any_availability();
    let b1 = any_availability();

    let mut lhs: Slots = vec![a0, a1].into();
    let before = std::rc::Rc::clone(&lhs);
    let rhs: Slots = vec![b0, b1].into();

    let changed = merge_slots(&mut lhs, &rhs);

    assert_eq!(changed, lhs[0] != a0 || lhs[1] != a1);
    if !changed {
        assert!(std::rc::Rc::ptr_eq(&lhs, &before));
    }
    if a0 == Availability::Maybe {
        assert_eq!(lhs[0], Availability::Maybe);
    }
    if a1 == Availability::Maybe {
        assert_eq!(lhs[1], Availability::Maybe);
    }
}

/// 任意 4 步 `merge_slots` 序列在 2 槽位上至多产生 2 次变更（每槽格高为 1：`Empty/Present -> Maybe`）。
#[kani::proof]
#[kani::unwind(6)]
fn merge_two_slots_bounded_at_most_two_changes_over_arbitrary_sequence() {
    let mut lhs: Slots = vec![any_availability(), any_availability()].into();
    let mut changes = 0u8;
    let mut step = 0u8;
    while step < 4 {
        let rhs: Slots = vec![any_availability(), any_availability()].into();
        if merge_slots(&mut lhs, &rhs) {
            changes += 1;
        }
        step += 1;
    }
    assert!(changes <= 2);
}

/// 任意 5 步 `merge_slots` 序列在 3 槽位上至多产生 3 次变更；若初始全为 `Maybe`，则恒为 0 次变更。
#[kani::proof]
#[kani::unwind(7)]
fn merge_three_slots_bounded_at_most_three_changes_over_arbitrary_five_steps() {
    let i0 = any_availability();
    let i1 = any_availability();
    let i2 = any_availability();
    let all_maybe =
        i0 == Availability::Maybe && i1 == Availability::Maybe && i2 == Availability::Maybe;
    let mut lhs: Slots = vec![i0, i1, i2].into();
    let mut changes = 0u8;
    let mut step = 0u8;
    while step < 5 {
        let rhs: Slots = vec![any_availability(), any_availability(), any_availability()].into();
        if merge_slots(&mut lhs, &rhs) {
            changes += 1;
        }
        step += 1;
    }
    assert!(changes <= 3);
    if all_maybe {
        assert_eq!(changes, 0);
    }
}

/// `Empty` 与 `Present` 互异合并必跃迁为 `Maybe`、报告 `changed == true` 并断开 `Rc` 共享；
/// `Maybe` 自合并必返回 `false` 且保持 `Rc` 共享。
#[kani::proof]
fn merge_slots_empty_and_present_yields_maybe_and_reports_changed() {
    let a = if kani::any() {
        Availability::Empty
    } else {
        Availability::Present
    };
    let b = if a == Availability::Empty {
        Availability::Present
    } else {
        Availability::Empty
    };

    let mut lhs: Slots = vec![a].into();
    let before = std::rc::Rc::clone(&lhs);
    let rhs: Slots = vec![b].into();

    assert!(merge_slots(&mut lhs, &rhs));
    assert_eq!(lhs[0], Availability::Maybe);
    assert!(!std::rc::Rc::ptr_eq(&lhs, &before));

    let after = std::rc::Rc::clone(&lhs);
    let maybe_rhs: Slots = vec![Availability::Maybe].into();
    assert!(!merge_slots(&mut lhs, &maybe_rhs));
    assert!(std::rc::Rc::ptr_eq(&lhs, &after));
}
