use super::*;

#[kani::proof]
fn verify_nested_signature_and_completion() {
    let pc: usize = kani::any();
    let oc: bool = kani::any();
    let fl: bool = kani::any();
    let bc: usize = kani::any();
    if is_nested_carrier_signature(pc, oc, fl, bc) {
        assert!(pc == 2 && bc > 4 && oc && fl);
    }
    let vb: usize = kani::any();
    let tb: usize = kani::any();
    let sc: usize = kani::any();
    let ot: bool = kani::any();
    let oi: bool = kani::any();
    let ol: bool = kani::any();
    if is_nested_verify_complete(vb, tb, sc, ot, oi, ol) {
        assert!(vb == tb && sc == 2 && ot && oi && ol);
    }
}

#[kani::proof]
fn verify_nested_invoke_cleanliness() {
    let tag: u8 = kani::any();
    kani::assume(tag < 3);
    let sel = match tag {
        0 => NestedSelection::Thin,
        1 => NestedSelection::Incoming,
        _ => NestedSelection::Local,
    };
    let hp: bool = kani::any();
    let he: bool = kani::any();
    let hi: bool = kani::any();
    let hl: bool = kani::any();
    let hli: bool = kani::any();
    let hpa: bool = kani::any();
    let ht: bool = kani::any();
    let ok = is_nested_invoke_clean(hp, he, hi, hl, hli, hpa, sel, ht);
    if ok {
        assert!(!hp && !he && !hi && !hl && !hli && !hpa);
        if !matches!(sel, NestedSelection::Thin) {
            assert!(!ht);
        }
    }
}

#[kani::proof]
fn verify_nested_early_drop_rules() {
    let nf: bool = kani::any();
    let hl: bool = kani::any();
    let ho: bool = kani::any();
    let clf: bool = kani::any();
    assert!(!is_nested_early_drop_allowed(
        nf, hl, false, ho, false, clf, false
    ));
}
