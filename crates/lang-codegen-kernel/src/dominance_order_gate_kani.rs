use crate::dominance_order_gate::{DominanceVerdict, check_entity_dominance};

#[kani::proof]
fn verify_codegen_dominance_same_block_order() {
    let def_p: usize = kani::any();
    let use_p: usize = kani::any();
    let dom: bool = kani::any();
    let verdict = check_entity_dominance(true, Some(def_p), Some(use_p), dom);
    if def_p >= use_p {
        assert_eq!(verdict, DominanceVerdict::UseBeforeDefinition);
    } else {
        assert_eq!(verdict, DominanceVerdict::Valid);
    }
}

#[kani::proof]
fn verify_codegen_dominance_block_param_or_terminator_valid() {
    let pos: usize = kani::any();
    let dom: bool = kani::any();
    assert_eq!(
        check_entity_dominance(true, None, Some(pos), dom),
        DominanceVerdict::Valid
    );
    assert_eq!(
        check_entity_dominance(true, Some(pos), None, dom),
        DominanceVerdict::Valid
    );
}

#[kani::proof]
fn verify_codegen_dominance_cross_block_iff() {
    let has_def: bool = kani::any();
    let has_use: bool = kani::any();
    let def_p: usize = kani::any();
    let use_p: usize = kani::any();
    let dom: bool = kani::any();
    let verdict = check_entity_dominance(
        false,
        if has_def { Some(def_p) } else { None },
        if has_use { Some(use_p) } else { None },
        dom,
    );
    assert_eq!(
        verdict,
        if dom {
            DominanceVerdict::Valid
        } else {
            DominanceVerdict::NonDominatingUse
        }
    );
}
