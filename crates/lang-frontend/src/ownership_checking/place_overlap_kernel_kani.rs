use super::ElementIndexIdentity;
use super::place_overlap_kernel::{
    can_push_field, element_index_may_alias, legacy_projection_steps, ordered_places_overlap,
    places_overlap, same_ordered_projection,
};

fn any_element_index() -> ElementIndexIdentity {
    let is_known: bool = kani::any();
    if is_known {
        let v: i8 = kani::any();
        ElementIndexIdentity::Known(i128::from(v))
    } else {
        ElementIndexIdentity::Unknown
    }
}

#[kani::proof]
fn verify_element_index_may_alias_laws() {
    let a = any_element_index();
    let b = any_element_index();

    // Reflexive and symmetric.
    assert!(element_index_may_alias(a, a));
    assert_eq!(element_index_may_alias(a, b), element_index_may_alias(b, a));
    // Unknown aliases every index.
    assert!(element_index_may_alias(ElementIndexIdentity::Unknown, a));
    assert!(element_index_may_alias(a, ElementIndexIdentity::Unknown));
    // Known vs Known aliases iff equal.
    if let (ElementIndexIdentity::Known(x), ElementIndexIdentity::Known(y)) = (a, b) {
        assert_eq!(element_index_may_alias(a, b), x == y);
    }
}

#[kani::proof]
#[kani::unwind(6)]
fn verify_places_overlap_refl_symm_and_root_disjoint_len_4() {
    let r1: u8 = kani::any();
    let r2: u8 = kani::any();

    let f1_buf: [u8; 4] = [kani::any(), kani::any(), kani::any(), kani::any()];
    let f2_buf: [u8; 4] = [kani::any(), kani::any(), kani::any(), kani::any()];
    let f1_len: usize = kani::any();
    let f2_len: usize = kani::any();
    kani::assume(f1_len <= 4 && f2_len <= 4);

    let e1_buf: [ElementIndexIdentity; 4] = [
        any_element_index(),
        any_element_index(),
        any_element_index(),
        any_element_index(),
    ];
    let e2_buf: [ElementIndexIdentity; 4] = [
        any_element_index(),
        any_element_index(),
        any_element_index(),
        any_element_index(),
    ];
    let e1_len: usize = kani::any();
    let e2_len: usize = kani::any();
    kani::assume(e1_len <= 4 && e2_len <= 4);

    let f1 = &f1_buf[..f1_len];
    let f2 = &f2_buf[..f2_len];
    let e1 = &e1_buf[..e1_len];
    let e2 = &e2_buf[..e2_len];

    // Reflexivity.
    assert!(places_overlap(&r1, f1, e1, &r1, f1, e1));
    // Symmetry.
    let lr = places_overlap(&r1, f1, e1, &r2, f2, e2);
    let rl = places_overlap(&r2, f2, e2, &r1, f1, e1);
    assert_eq!(lr, rl);
    // Keep the existing unwind budget: the ordered comparison consumes the
    // combined path in one walk, unlike the two split loops checked above.
    if f1.len() + e1.len() <= 4 && f2.len() + e2.len() <= 4 {
        let left_steps = || legacy_projection_steps(f1, e1);
        let right_steps = || legacy_projection_steps(f2, e2);
        assert_eq!(
            ordered_places_overlap(&r1, left_steps(), &r2, right_steps()),
            lr
        );
        assert_eq!(
            r1 == r2 && same_ordered_projection(left_steps(), right_steps()),
            r1 == r2 && f1 == f2 && e1 == e2
        );
    }
    // Distinct roots never overlap.
    if r1 != r2 {
        assert!(!lr);
    }
}

#[kani::proof]
#[kani::unwind(6)]
fn verify_places_overlap_prefix_and_disjoint_element_len_4() {
    let root: u8 = kani::any();
    let f_buf: [u8; 4] = [kani::any(), kani::any(), kani::any(), kani::any()];
    let prefix_len: usize = kani::any();
    let full_len: usize = kani::any();
    kani::assume(prefix_len < full_len && full_len <= 4);

    let e1_buf: [ElementIndexIdentity; 4] = [
        any_element_index(),
        any_element_index(),
        any_element_index(),
        any_element_index(),
    ];
    let e2_buf: [ElementIndexIdentity; 4] = [
        any_element_index(),
        any_element_index(),
        any_element_index(),
        any_element_index(),
    ];
    let e1_len: usize = kani::any();
    let e2_len: usize = kani::any();
    kani::assume(e1_len <= 4 && e2_len <= 4);

    // Strict field prefix always overlaps regardless of element paths.
    assert!(places_overlap(
        &root,
        &f_buf[..prefix_len],
        &e1_buf[..e1_len],
        &root,
        &f_buf[..full_len],
        &e2_buf[..e2_len],
    ));

    // Equal fields with a pair of distinct Known elements at shared depth never overlap.
    let x: i8 = kani::any();
    let y: i8 = kani::any();
    kani::assume(x != y);
    let e_left = [ElementIndexIdentity::Known(i128::from(x))];
    let e_right = [ElementIndexIdentity::Known(i128::from(y))];
    assert!(!places_overlap(
        &root,
        &f_buf[..full_len],
        &e_left,
        &root,
        &f_buf[..full_len],
        &e_right,
    ));

    // can_push_field holds iff elements_len == 0.
    assert_eq!(can_push_field(e1_len), e1_len == 0);
}
