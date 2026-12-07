use super::*;

#[kani::proof]
fn verify_container_length_role_gate() {
    let tag: u8 = kani::any();
    kani::assume(tag < 4);
    let role = match tag {
        0 => ContainerOwnerRole::Value,
        1 => ContainerOwnerRole::SharedLoan,
        2 => ContainerOwnerRole::ExclusiveLoan,
        _ => ContainerOwnerRole::Place,
    };
    let seq: bool = kani::any();
    let ri: bool = kani::any();
    let ok = container_length_allowed(role, seq, ri);
    if matches!(
        role,
        ContainerOwnerRole::ExclusiveLoan | ContainerOwnerRole::Place
    ) {
        assert!(!ok);
    }
}

#[kani::proof]
fn verify_container_element_place_exclusive_list_rejected() {
    let ii: bool = kani::any();
    let rm: bool = kani::any();
    assert!(!container_element_place_allowed(
        ContainerOwnerRole::ExclusiveLoan,
        SeqContainerKind::List,
        ii,
        rm
    ));
    assert!(!container_element_place_allowed(
        ContainerOwnerRole::Place,
        SeqContainerKind::MutableList,
        ii,
        rm
    ));
}

#[kani::proof]
fn verify_container_replace_mutability_gate() {
    let m: bool = kani::any();
    let e: bool = kani::any();
    let i: bool = kani::any();
    let v: bool = kani::any();
    let ok = container_replace_allowed(m, e, i, v);
    if !m {
        assert!(!ok);
    }
    assert_eq!(ok, m && e && i && v);
}
