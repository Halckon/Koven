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
