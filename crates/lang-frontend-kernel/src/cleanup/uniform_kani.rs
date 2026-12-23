use super::{ReturnSlot, Slot};
use crate::cleanup::ResourceId;

fn any_resource() -> ResourceId {
    ResourceId {
        block: kani::any::<u8>() as usize,
        init_index: kani::any::<u8>() as usize,
    }
}

fn any_slot() -> Slot {
    match kani::any::<u8>() % 3 {
        0 => Slot::Known(any_resource()),
        1 => Slot::MaybeOwned(any_resource()),
        _ => Slot::Multiple,
    }
}

#[kani::proof]
fn uniform_slot_merge_idempotent_and_exact_change_flag() {
    let mut slot = any_slot();
    let before = slot;
    // 自合并必须幂等。
    assert!(!slot.merge_predecessor(Some(&before)));
    assert_eq!(slot, before);

    // 任意前驱合并时，返回值严格等于状态是否变化。
    let other = any_slot();
    let changed = slot.merge_predecessor(Some(&other));
    assert_eq!(changed, slot != before);

    // 再次合并同一个前驱必须幂等。
    let after = slot;
    assert!(!slot.merge_predecessor(Some(&other)));
    assert_eq!(slot, after);
}

#[kani::proof]
fn uniform_slot_merge_multiple_is_absorbing() {
    let mut slot = Slot::Multiple;
    assert!(!slot.merge_predecessor(None));
    assert_eq!(slot, Slot::Multiple);

    let other = any_slot();
    assert!(!slot.merge_predecessor(Some(&other)));
    assert_eq!(slot, Slot::Multiple);
}

#[kani::proof]
fn uniform_slot_merge_none_downgrades_known_to_maybe() {
    let r = any_resource();
    let mut known = Slot::Known(r);
    assert!(known.merge_predecessor(None));
    assert_eq!(known, Slot::MaybeOwned(r));

    // MaybeOwned 与 None 合并保持不变且返回 false。
    assert!(!known.merge_predecessor(None));
    assert_eq!(known, Slot::MaybeOwned(r));
}

#[kani::proof]
fn uniform_slot_merge_same_and_distinct_resources() {
    let a = any_resource();
    let b = any_resource();

    // Known(a) merge Known(b): 同源不变，异源退化为 Multiple。
    let mut k = Slot::Known(a);
    let changed_k = k.merge_predecessor(Some(&Slot::Known(b)));
    if a == b {
        assert!(!changed_k);
        assert_eq!(k, Slot::Known(a));
    } else {
        assert!(changed_k);
        assert_eq!(k, Slot::Multiple);
    }

    // Known(a) merge MaybeOwned(b): 同源降级为 MaybeOwned(a)，异源退化为 Multiple。
    let mut km = Slot::Known(a);
    let changed_km = km.merge_predecessor(Some(&Slot::MaybeOwned(b)));
    assert!(changed_km);
    if a == b {
        assert_eq!(km, Slot::MaybeOwned(a));
    } else {
        assert_eq!(km, Slot::Multiple);
    }

    // MaybeOwned(a) merge Known(b): 同源保持 MaybeOwned(a)，异源退化为 Multiple。
    let mut mk = Slot::MaybeOwned(a);
    let changed_mk = mk.merge_predecessor(Some(&Slot::Known(b)));
    if a == b {
        assert!(!changed_mk);
        assert_eq!(mk, Slot::MaybeOwned(a));
    } else {
        assert!(changed_mk);
        assert_eq!(mk, Slot::Multiple);
    }
}

fn slot_rank(slot: Slot) -> u8 {
    match slot {
        Slot::Known(_) => 0,
        Slot::MaybeOwned(_) => 1,
        Slot::Multiple => 2,
    }
}

#[kani::proof]
fn uniform_slot_merge_is_commutative_and_associative() {
    let a = any_slot();
    let b = any_slot();
    let c = any_slot();

    // 交换律：a merge b == b merge a。
    let mut ab = a;
    let _ = ab.merge_predecessor(Some(&b));
    let mut ba = b;
    let _ = ba.merge_predecessor(Some(&a));
    assert_eq!(ab, ba);

    // 结合律：(a merge b) merge c == a merge (b merge c)。
    let mut ab_c = ab;
    let _ = ab_c.merge_predecessor(Some(&c));
    let mut bc = b;
    let _ = bc.merge_predecessor(Some(&c));
    let mut a_bc = a;
    let _ = a_bc.merge_predecessor(Some(&bc));
    assert_eq!(ab_c, a_bc);

    // 空前驱与任意槽合并满足交换：(a merge None) merge b == (a merge b) merge None。
    let mut a_none_b = a;
    let _ = a_none_b.merge_predecessor(None);
    let _ = a_none_b.merge_predecessor(Some(&b));
    let mut ab_none = ab;
    let _ = ab_none.merge_predecessor(None);
    assert_eq!(a_none_b, ab_none);
}

#[kani::proof]
fn uniform_slot_merge_strictly_increases_rank_on_change() {
    let mut slot = any_slot();
    let before = slot;
    let other = if kani::any() { Some(any_slot()) } else { None };

    let changed = slot.merge_predecessor(other.as_ref());

    assert!(slot_rank(slot) >= slot_rank(before));
    assert_eq!(changed, slot != before);
    if changed {
        assert!(slot_rank(slot) > slot_rank(before));
    }
}

/// 任意 4 步前驱合并序列中，`Slot::merge_predecessor` 至多触发 2 次状态变更
/// （严格对应高度为 2 的格链 `Known -> MaybeOwned -> Multiple`）。
#[kani::proof]
#[kani::unwind(6)]
fn uniform_slot_merge_bounded_two_changes_for_arbitrary_sequence() {
    let mut slot = any_slot();
    let mut changes = 0u8;
    let mut step = 0u8;
    while step < 4 {
        let other = if kani::any() { Some(any_slot()) } else { None };
        if slot.merge_predecessor(other.as_ref()) {
            changes += 1;
        }
        step += 1;
    }
    assert!(changes <= 2);
}

/// 连续两次与空前驱 `None` 合并必幂等，且对 `Known(r)` / `MaybeOwned(r)` 保持资源身份不退化为 `Multiple`。
#[kani::proof]
fn uniform_slot_merge_with_none_is_idempotent_and_preserves_identity() {
    let initial = any_slot();
    let mut slot = initial;

    let first = slot.merge_predecessor(None);
    let second = slot.merge_predecessor(None);
    assert!(!second);

    match initial {
        Slot::Known(r) => {
            assert!(first);
            assert_eq!(slot, Slot::MaybeOwned(r));
            assert_eq!(slot_rank(slot), 1);
        }
        Slot::MaybeOwned(r) => {
            assert!(!first);
            assert_eq!(slot, Slot::MaybeOwned(r));
            assert_eq!(slot_rank(slot), 1);
        }
        Slot::Multiple => {
            assert!(!first);
            assert_eq!(slot, Slot::Multiple);
            assert_eq!(slot_rank(slot), 2);
        }
    }
}

/// `Known(a)` 与 `Known(b)`、`MaybeOwned(a)` 与 `MaybeOwned(b)` 合并：同源必无变更，异源必一步跃迁至 `Multiple`。
#[kani::proof]
fn uniform_slot_merge_known_with_same_resource_noop_and_distinct_reaches_multiple() {
    let a = any_resource();
    let b = any_resource();

    let mut known = Slot::Known(a);
    let k_changed = known.merge_predecessor(Some(&Slot::Known(b)));
    assert_eq!(k_changed, a != b);
    assert_eq!(slot_rank(known), if a == b { 0 } else { 2 });

    let mut maybe = Slot::MaybeOwned(a);
    let m_changed = maybe.merge_predecessor(Some(&Slot::MaybeOwned(b)));
    assert_eq!(m_changed, a != b);
    assert_eq!(slot_rank(maybe), if a == b { 1 } else { 2 });
}
