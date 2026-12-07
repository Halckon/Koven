use super::*;

#[kani::proof]
fn verify_rhs_join_signature_bounds() {
    let pc: usize = kani::any();
    let bc: usize = kani::any();
    let l: bool = kani::any();
    let c: bool = kani::any();
    let f: bool = kani::any();
    if is_rhs_join_signature(pc, bc, l, c, f) {
        assert!(pc == 3 && bc == 4 && l && c && f);
    }
}

#[kani::proof]
fn verify_rhs_diamond_topology() {
    let lt: bool = kani::any();
    let d4: bool = kani::any();
    let lc: usize = kani::any();
    let ic: usize = kani::any();
    let dc: usize = kani::any();
    if is_rhs_diamond_topology(lt, d4, lc, ic, dc) {
        assert!(lt && d4 && lc == 1 && ic == 1 && dc == 1);
    }
}

#[kani::proof]
fn verify_rhs_done_terminal_contract() {
    let a: bool = kani::any();
    let b: bool = kani::any();
    let c: bool = kani::any();
    let d: bool = kani::any();
    let e: bool = kani::any();
    let f: bool = kani::any();
    let g: bool = kani::any();
    assert_eq!(
        is_rhs_done_terminal_valid(a, b, c, d, e, f, g),
        a && b && c && d && e && f && g
    );
}
