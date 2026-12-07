use super::*;

#[kani::proof]
fn verify_receiver_and_never_returns_header() {
    let is_place: bool = kani::any();
    let matches: bool = kani::any();
    if is_place {
        assert!(!is_valid_instance_receiver(is_place, matches));
    }
    let nr: bool = kani::any();
    let rc: usize = kani::any();
    let hb: bool = kani::any();
    let hc: bool = kani::any();
    let ok = is_valid_never_returns_header(nr, rc, hb, hc);
    if nr && ok {
        assert!(rc == 0 && !hb && !hc);
    }
    if !nr {
        assert!(ok);
    }
}

#[kani::proof]
fn verify_normal_return_terminator_gate() {
    let hb: bool = kani::any();
    let nr: bool = kani::any();
    let actual: usize = kani::any();
    let expected: usize = kani::any();
    let ok = is_valid_normal_return_terminator(hb, nr, actual, expected);
    if hb || nr {
        assert!(!ok);
    }
    if ok {
        assert!(actual == expected);
    }
}

#[kani::proof]
fn verify_non_null_edge_arity_and_proof_closure() {
    let params: usize = kani::any();
    let args: usize = kani::any();
    kani::assume(args < usize::MAX);
    assert_eq!(
        is_valid_non_null_edge_arity(params, args),
        params == args + 1
    );
    let uniq: bool = kani::any();
    let entry: bool = kani::any();
    let vm: bool = kani::any();
    let sm: bool = kani::any();
    if uniq && entry {
        assert!(!is_proof_closed_non_null_edge(uniq, entry, vm, sm));
    }
}
