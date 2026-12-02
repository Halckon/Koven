use super::ElementIndexIdentity;
use super::place_overlap_kernel::{
    can_push_field, element_index_may_alias, legacy_projection_steps, ordered_places_overlap,
    places_overlap, same_ordered_projection,
};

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

#[test]
fn ordered_unit_path_matches_legacy_overlap_and_exact_identity() {
    use ElementIndexIdentity::{Known, Unknown};

    fn sequences<T: Copy>(values: &[T]) -> Vec<Vec<T>> {
        let mut paths = vec![Vec::new()];
        for &first in values {
            paths.push(vec![first]);
            for &second in values {
                paths.push(vec![first, second]);
            }
        }
        paths
    }

    let fields = sequences(&[10, 11]);
    let elements = sequences(&[Known(0), Known(1), Unknown]);
    let roots = [1, 2];
    let mut paths = Vec::new();
    for root in &roots {
        for fields in &fields {
            for elements in &elements {
                paths.push((root, fields, elements));
            }
        }
    }
    for &(left_root, left_fields, left_elements) in &paths {
        for &(right_root, right_fields, right_elements) in &paths {
            let left_steps = || legacy_projection_steps(left_fields, left_elements);
            let right_steps = || legacy_projection_steps(right_fields, right_elements);
            assert_eq!(
                ordered_places_overlap(left_root, left_steps(), right_root, right_steps()),
                places_overlap(
                    left_root,
                    left_fields,
                    left_elements,
                    right_root,
                    right_fields,
                    right_elements,
                ),
                "roots and paths {left_root}:{left_fields:?}/{left_elements:?}                  vs {right_root}:{right_fields:?}/{right_elements:?}"
            );
            assert_eq!(
                left_root == right_root && same_ordered_projection(left_steps(), right_steps()),
                left_root == right_root
                    && left_fields == right_fields
                    && left_elements == right_elements,
            );
        }
    }
}
