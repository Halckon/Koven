//! Kani bounded verification harnesses for `destructure` resource conservation
//! and double-move / copyable idempotence invariants (ADR-0050 Phase A).
use super::{UseStep, step_destructure_use};
use crate::input::{Span, TypeClass};

fn any_resolved_class() -> TypeClass {
    match kani::any::<u8>() % 3 {
        0 => TypeClass::Copyable,
        1 => TypeClass::PureMoveOnly,
        _ => TypeClass::LexicalResource,
    }
}

#[kani::proof]
fn destructure_two_field_resource_conservation() {
    let c0 = any_resolved_class();
    let c1 = any_resolved_class();
    let classes = [c0, c1];
    let copy = c0 == TypeClass::Copyable && c1 == TypeClass::Copyable;

    let mut moved: [Option<Span>; 2] = [None, None];
    let mut handed_off = [0u8; 2];

    let f0: u8 = kani::any();
    kani::assume(f0 < 3);
    let f1: u8 = kani::any();
    kani::assume(f1 < 3);

    let uses = [
        (
            if f0 == 2 { None } else { Some(f0 as usize) },
            Span { start: 10, end: 12 },
        ),
        (
            if f1 == 2 { None } else { Some(f1 as usize) },
            Span { start: 20, end: 22 },
        ),
    ];

    let mut rejected = false;
    for (field, at) in uses {
        let class = field.map(|id| classes[id]);
        match step_destructure_use(copy, field, class, &mut moved, at) {
            UseStep::Skip => {
                if field.is_none() {
                    assert!(copy);
                }
            }
            UseStep::Handoff(id) => {
                assert!(classes[id] == TypeClass::LexicalResource);
                handed_off[id] += 1;
            }
            UseStep::RejectRoot => {
                assert!(!copy && field.is_none());
                rejected = true;
                break;
            }
            UseStep::RejectField(_) => {
                rejected = true;
                break;
            }
        }
    }

    if !rejected {
        for id in 0..2 {
            let dropped =
                u8::from(classes[id] == TypeClass::LexicalResource && moved[id].is_none());
            let expected = u8::from(classes[id] == TypeClass::LexicalResource);
            assert!(handed_off[id] + dropped == expected);
        }
    }
}

#[kani::proof]
fn destructure_double_move_and_copyable_idempotence() {
    let class = any_resolved_class();
    let copy = class == TypeClass::Copyable;
    let mut moved: [Option<Span>; 1] = [None];
    let first = Span { start: 10, end: 12 };
    let second = Span { start: 20, end: 22 };

    let step1 = step_destructure_use(copy, Some(0), Some(class), &mut moved, first);
    let step2 = step_destructure_use(copy, Some(0), Some(class), &mut moved, second);

    match class {
        TypeClass::Copyable => {
            assert!(step1 == UseStep::Skip);
            assert!(step2 == UseStep::Skip);
            assert!(moved[0].is_none());
        }
        TypeClass::PureMoveOnly => {
            assert!(step1 == UseStep::Skip);
            assert!(step2 == UseStep::RejectField(first));
            assert!(moved[0] == Some(first));
        }
        TypeClass::LexicalResource => {
            assert!(step1 == UseStep::Handoff(0));
            assert!(step2 == UseStep::RejectField(first));
            assert!(moved[0] == Some(first));
        }
        TypeClass::Unknown | TypeClass::Error => unreachable!(),
    }
}

#[kani::proof]
fn destructure_non_copy_root_use_always_rejects_and_preserves_moved() {
    let prior0 = kani::any::<bool>().then_some(Span { start: 1, end: 2 });
    let prior1 = kani::any::<bool>().then_some(Span { start: 3, end: 4 });
    let initial = [prior0, prior1];
    let mut moved = initial;
    let at = Span { start: 10, end: 12 };

    let step = step_destructure_use(false, None, None, &mut moved, at);
    assert_eq!(step, UseStep::RejectRoot);
    assert_eq!(moved, initial);
}

/// 三字段值类对任意两个不同字段 `(f0, f1)` 按正反顺序移出，最终已移出掩码与剩余词法析构数严格一致。
#[kani::proof]
fn destructure_three_field_distinct_move_order_preserves_cleanup_count() {
    let classes = [
        any_resolved_class(),
        any_resolved_class(),
        any_resolved_class(),
    ];
    let copy = classes.iter().all(|&c| c == TypeClass::Copyable);
    let f0: usize = kani::any::<u8>() as usize % 3;
    let f1: usize = kani::any::<u8>() as usize % 3;
    kani::assume(f0 != f1);

    let s0 = Span { start: 10, end: 12 };
    let s1 = Span { start: 20, end: 22 };

    let mut moved_ab: [Option<Span>; 3] = [None; 3];
    let step_a1 = step_destructure_use(copy, Some(f0), Some(classes[f0]), &mut moved_ab, s0);
    let step_a2 = step_destructure_use(copy, Some(f1), Some(classes[f1]), &mut moved_ab, s1);

    let mut moved_ba: [Option<Span>; 3] = [None; 3];
    let step_b1 = step_destructure_use(copy, Some(f1), Some(classes[f1]), &mut moved_ba, s0);
    let step_b2 = step_destructure_use(copy, Some(f0), Some(classes[f0]), &mut moved_ba, s1);

    assert!(!matches!(
        step_a1,
        UseStep::RejectRoot | UseStep::RejectField(_)
    ));
    assert!(!matches!(
        step_a2,
        UseStep::RejectRoot | UseStep::RejectField(_)
    ));
    assert!(!matches!(
        step_b1,
        UseStep::RejectRoot | UseStep::RejectField(_)
    ));
    assert!(!matches!(
        step_b2,
        UseStep::RejectRoot | UseStep::RejectField(_)
    ));

    let mut rem_ab = 0u8;
    let mut rem_ba = 0u8;
    for i in 0..3 {
        assert_eq!(moved_ab[i].is_some(), moved_ba[i].is_some());
        if classes[i] == TypeClass::LexicalResource && moved_ab[i].is_none() {
            rem_ab += 1;
        }
        if classes[i] == TypeClass::LexicalResource && moved_ba[i].is_none() {
            rem_ba += 1;
        }
    }
    assert_eq!(rem_ab, rem_ba);
}

/// 全可复制值类在任意 3 步整根/字段访问序列下恒返回 `UseStep::Skip`，且不标记任何已移出槽。
#[kani::proof]
#[kani::unwind(5)]
fn destructure_all_copyable_root_and_field_uses_never_reject_or_mark_moved() {
    let mut moved: [Option<Span>; 2] = [None, None];
    let spans = [
        Span { start: 10, end: 12 },
        Span { start: 14, end: 16 },
        Span { start: 18, end: 20 },
    ];
    for at in spans {
        let pick: u8 = kani::any::<u8>() % 3;
        let (field, class) = if pick == 2 {
            (None, None)
        } else {
            (Some(pick as usize), Some(TypeClass::Copyable))
        };
        let step = step_destructure_use(true, field, class, &mut moved, at);
        assert_eq!(step, UseStep::Skip);
        assert_eq!(moved, [None, None]);
    }
}

/// 词法资源字段首次移出必返回 `UseStep::Handoff(field)` 且仅标记该字段，二次移出必拒绝并保持 `moved` 不变。
#[kani::proof]
fn destructure_lexical_resource_handoff_id_matches_field_and_blocks_second_use() {
    let field: usize = (kani::any::<u8>() % 3) as usize;
    let s1 = Span { start: 10, end: 12 };
    let s2 = Span { start: 20, end: 22 };
    let mut moved: [Option<Span>; 3] = [None; 3];

    let step1 = step_destructure_use(
        false,
        Some(field),
        Some(TypeClass::LexicalResource),
        &mut moved,
        s1,
    );
    assert_eq!(step1, UseStep::Handoff(field));
    assert_eq!(moved[field], Some(s1));
    for i in 0..3 {
        if i != field {
            assert!(moved[i].is_none());
        }
    }

    let snapshot = moved;
    let step2 = step_destructure_use(
        false,
        Some(field),
        Some(TypeClass::LexicalResource),
        &mut moved,
        s2,
    );
    assert_eq!(step2, UseStep::RejectField(s1));
    assert_eq!(moved, snapshot);
}
