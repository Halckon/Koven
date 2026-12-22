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
