//! F6 Slice 37：闭包捕获规则与 Transferability 半格聚合共享纯内核的 Kani 有界验证 harness。

use super::{
    Transferability,
    capture_rules_kernel::{combine_transferability, scope_chain_contains, span_bounds_contain},
};

fn any_transferability() -> Transferability {
    let tag: u8 = kani::any();
    kani::assume(tag < 4);
    match tag {
        0 => Transferability::Transferable,
        1 => Transferability::NotTransferable,
        2 => Transferability::Unknown,
        _ => Transferability::Error,
    }
}

const fn transferability_rank(value: Transferability) -> u8 {
    match value {
        Transferability::Transferable => 0,
        Transferability::NotTransferable => 1,
        Transferability::Unknown => 2,
        Transferability::Error => 3,
    }
}

#[kani::proof]
fn verify_transferability_semilattice_laws() {
    let a = any_transferability();
    let b = any_transferability();
    let c = any_transferability();

    // Commutative, associative, idempotent
    assert_eq!(combine_transferability(a, b), combine_transferability(b, a));
    assert_eq!(
        combine_transferability(combine_transferability(a, b), c),
        combine_transferability(a, combine_transferability(b, c))
    );
    assert_eq!(combine_transferability(a, a), a);

    // Identity and absorbing elements
    assert_eq!(combine_transferability(Transferability::Transferable, a), a);
    assert_eq!(
        combine_transferability(Transferability::Error, a),
        Transferability::Error
    );

    // Exact severity max-rank law
    let ra = transferability_rank(a);
    let rb = transferability_rank(b);
    let expected_rank = if ra >= rb { ra } else { rb };
    assert_eq!(
        transferability_rank(combine_transferability(a, b)),
        expected_rank
    );
}

#[kani::proof]
fn verify_span_bounds_contain_partial_order() {
    let s1: u8 = kani::any();
    let s2: u8 = kani::any();
    let s3: u8 = kani::any();
    let a0: usize = kani::any();
    let a1: usize = kani::any();
    let b0: usize = kani::any();
    let b1: usize = kani::any();
    let c0: usize = kani::any();
    let c1: usize = kani::any();

    // Reflexive
    assert!(span_bounds_contain(true, a0, a1, a0, a1));

    // Different sources never contain
    if s1 != s2 {
        assert!(!span_bounds_contain(false, a0, a1, b0, b1));
    }

    // Antisymmetric on identical source
    let ab = span_bounds_contain(s1 == s2, a0, a1, b0, b1);
    let ba = span_bounds_contain(s2 == s1, b0, b1, a0, a1);
    if ab && ba {
        assert_eq!(s1, s2);
        assert_eq!(a0, b0);
        assert_eq!(a1, b1);
    }

    // Transitive
    let bc = span_bounds_contain(s2 == s3, b0, b1, c0, c1);
    if ab && bc {
        assert!(span_bounds_contain(s1 == s3, a0, a1, c0, c1));
    }
}

#[kani::proof]
#[kani::unwind(8)]
fn verify_scope_chain_contains_reflexive_and_bounded_len_6() {
    const N: usize = 6;
    let len: usize = kani::any();
    kani::assume(len >= 1 && len <= N);
    let start: usize = kani::any();
    let target: usize = kani::any();
    kani::assume(start < len && target < len);

    let mut parents = [None; N];
    let mut i = 1;
    while i < len {
        let has_parent: bool = kani::any();
        if has_parent {
            let p: usize = kani::any();
            kani::assume(p < i);
            parents[i] = Some(p);
        }
        i += 1;
    }

    // Reflexive
    assert!(scope_chain_contains(len, start, start, |s| parents[s]));

    // Strictly decreasing parent chain implies ancestor <= start
    let found = scope_chain_contains(len, start, target, |s| parents[s]);
    if found {
        assert!(target <= start);
    }
    if target > start {
        assert!(!found);
    }
}
