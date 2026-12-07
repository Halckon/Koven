use crate::direct_field_disjoint::{
    DirectPath, fold_negated_i32_index, path_disjoint_from_receiver_field, paths_disjoint,
    paths_disjoint_elements,
};

#[test]
fn direct_field_and_element_disjointness_rules() {
    let f0 = DirectPath::Field {
        root: 1,
        ty: 2,
        field: 0,
    };
    let f1 = DirectPath::Field {
        root: 1,
        ty: 2,
        field: 1,
    };
    let e0 = DirectPath::Element { ty: 3, index: 0 };
    let e1 = DirectPath::Element { ty: 3, index: 1 };
    assert!(paths_disjoint(f0, f1));
    assert!(!paths_disjoint(f0, f0));
    assert!(paths_disjoint(e0, e1));
    assert!(paths_disjoint_elements(e0, e1));
    assert!(!paths_disjoint(f0, e0));
    assert!(path_disjoint_from_receiver_field(f1, 1, 2, 0));
    assert!(!path_disjoint_from_receiver_field(f0, 1, 2, 0));
}

#[test]
fn fold_negated_i32_index_rejects_min_with_negation() {
    assert_eq!(
        fold_negated_i32_index(i32::MIN, false, false),
        Some(i32::MIN)
    );
    assert_eq!(fold_negated_i32_index(i32::MIN, true, false), None);
    assert_eq!(fold_negated_i32_index(i32::MIN, true, true), None);
    assert_eq!(fold_negated_i32_index(5, true, true), Some(-5));
    assert_eq!(fold_negated_i32_index(5, true, false), Some(5));
    assert_eq!(fold_negated_i32_index(i32::MIN, false, true), None);
}
