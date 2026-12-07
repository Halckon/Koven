use super::*;

#[test]
fn container_access_contracts_enforce_roles_and_mutability() {
    assert!(container_length_allowed(
        ContainerOwnerRole::Value,
        true,
        true
    ));
    assert!(container_length_allowed(
        ContainerOwnerRole::SharedLoan,
        true,
        true
    ));
    assert!(!container_length_allowed(
        ContainerOwnerRole::ExclusiveLoan,
        true,
        true
    ));
    assert!(!container_length_allowed(
        ContainerOwnerRole::Place,
        true,
        true
    ));
    assert!(!container_element_place_allowed(
        ContainerOwnerRole::ExclusiveLoan,
        SeqContainerKind::List,
        true,
        true
    ));
    assert!(container_element_place_allowed(
        ContainerOwnerRole::ExclusiveLoan,
        SeqContainerKind::MutableList,
        true,
        true
    ));
    assert!(!container_element_place_allowed(
        ContainerOwnerRole::Place,
        SeqContainerKind::MutableList,
        true,
        true
    ));
    assert!(container_replace_allowed(true, true, true, true));
    assert!(!container_replace_allowed(false, true, true, true));
}
