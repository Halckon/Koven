use super::ElementIndexIdentity;
use super::place_overlap_kernel::{can_push_field, element_index_may_alias, places_overlap};

#[test]
fn element_index_aliasing_and_field_push_gate_match_spec() {
    assert!(element_index_may_alias(
        ElementIndexIdentity::Known(3),
        ElementIndexIdentity::Known(3)
    ));
    assert!(!element_index_may_alias(
        ElementIndexIdentity::Known(3),
        ElementIndexIdentity::Known(4)
    ));
    assert!(element_index_may_alias(
        ElementIndexIdentity::Unknown,
        ElementIndexIdentity::Known(4)
    ));
    assert!(element_index_may_alias(
        ElementIndexIdentity::Known(4),
        ElementIndexIdentity::Unknown
    ));
    assert!(can_push_field(0));
    assert!(!can_push_field(1));
}

#[test]
fn places_overlap_handles_roots_field_prefixes_and_elements() {
    let k0 = ElementIndexIdentity::Known(0);
    let k1 = ElementIndexIdentity::Known(1);
    let unk = ElementIndexIdentity::Unknown;

    assert!(!places_overlap(&1u32, &[], &[], &2u32, &[], &[]));
    assert!(places_overlap(&1u32, &[10], &[k0], &1u32, &[10, 20], &[k1]));
    assert!(!places_overlap(
        &1u32,
        &[10, 20],
        &[],
        &1u32,
        &[10, 21],
        &[]
    ));
    assert!(!places_overlap(&1u32, &[10], &[k0], &1u32, &[10], &[k1]));
    assert!(places_overlap(&1u32, &[10], &[k0], &1u32, &[10], &[unk]));
    assert!(places_overlap(&1u32, &[10], &[], &1u32, &[10], &[k1]));
}
