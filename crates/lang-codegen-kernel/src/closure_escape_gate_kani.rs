use super::*;

#[kani::proof]
fn verify_escape_write_overwrite_vs_monotone() {
    let prev: bool = kani::any();
    let repl: bool = kani::any();
    let whole: bool = kani::any();
    let exact: bool = kani::any();
    let next = escape_write_next_state(prev, repl, whole, exact);
    if whole && exact {
        assert_eq!(next, repl);
    } else if prev {
        assert!(next);
    }
}

#[kani::proof]
fn verify_escape_result_type_upper_bound() {
    let ty: bool = kani::any();
    let known: bool = kani::any();
    let val: bool = kani::any();
    let res = escape_result_state(ty, known, val);
    if !ty {
        assert!(!res);
    }
    if !known {
        assert_eq!(res, ty);
    }
}

#[kani::proof]
fn verify_mutate_escape_and_entry_projection() {
    let proj: bool = kani::any();
    let cap: bool = kani::any();
    if !proj {
        assert!(!mutate_place_escapes(proj, cap));
    }
    let inc: bool = kani::any();
    let ov: bool = kani::any();
    if !inc {
        assert!(entry_place_is_projected(inc, ov));
    }
}
