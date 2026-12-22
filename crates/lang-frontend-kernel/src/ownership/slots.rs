//! 存储和值各用一张槽表。只在事实改变时分离共享快照。
use crate::input::LocalId;
use std::rc::Rc;

/// 存储或其值在所有到达路径上均不存在、均存在，或仅部分路径存在。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

#[cfg(test)]
mod t1_exhaustive_tests {
    use super::*;

    const ALL: [Availability; 3] = [
        Availability::Empty,
        Availability::Present,
        Availability::Maybe,
    ];

    fn le(a: Availability, b: Availability) -> bool {
        a == b || b == Availability::Maybe
    }

    fn merged(a: &[Availability], b: &[Availability]) -> (Vec<Availability>, bool) {
        let mut lhs: Slots = a.to_vec().into();
        let before = Rc::clone(&lhs);
        let rhs: Slots = b.to_vec().into();
        let changed = merge_slots(&mut lhs, &rhs);
        if !changed {
            assert!(
                Rc::ptr_eq(&lhs, &before),
                "merge_slots must preserve Rc sharing when changed == false"
            );
        }
        ((*lhs).clone(), changed)
    }

    #[test]
    fn t1_merge_slots_semilattice_exhaustive_single_and_four_slots() {
        // Exhaustive 3^3 = 27 triples for single-slot semilattice laws
        for &a in &ALL {
            let (idem, changed) = merged(&[a], &[a]);
            assert_eq!(idem, vec![a]);
            assert!(!changed);
            for &b in &ALL {
                let (ab, ch_ab) = merged(&[a], &[b]);
                let (ba, _) = merged(&[b], &[a]);
                assert_eq!(ab, ba, "commutativity failed for ({a:?}, {b:?})");
                assert_eq!(ch_ab, ab != vec![a], "changed flag mismatch");
                assert!(le(a, ab[0]) && le(b, ab[0]), "upper bound failed");
                for &c in &ALL {
                    let (ab_c, _) = merged(&ab, &[c]);
                    let (bc, _) = merged(&[b], &[c]);
                    let (a_bc, _) = merged(&[a], &bc);
                    assert_eq!(ab_c, a_bc, "associativity failed");
                }
            }
        }

        // Exhaustive 3^4 x 3^4 = 6,561 pairs of 4-slot vectors
        let mut vecs = Vec::with_capacity(81);
        for &a in &ALL {
            for &b in &ALL {
                for &c in &ALL {
                    for &d in &ALL {
                        vecs.push([a, b, c, d]);
                    }
                }
            }
        }
        for v1 in &vecs {
            for v2 in &vecs {
                let (m12, ch12) = merged(v1, v2);
                let (m21, _) = merged(v2, v1);
                assert_eq!(m12, m21);
                assert_eq!(ch12, m12.as_slice() != v1.as_slice());
                for i in 0..4 {
                    assert!(le(v1[i], m12[i]) && le(v2[i], m12[i]));
                }
            }
        }
    }
}

#[cfg(kani)]
#[path = "slots_kani.rs"]
mod kani_proofs;
