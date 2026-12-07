use crate::direct_field_disjoint::{
    DirectPath, fold_negated_i32_index, path_disjoint_from_receiver_field, paths_disjoint,
};

fn any_path() -> DirectPath {
    match kani::any::<u8>() % 4 {
        0 => DirectPath::Unknown,
        1 => DirectPath::Payload {
            root: kani::any(),
            ty: kani::any(),
        },
        2 => DirectPath::Field {
            root: kani::any(),
            ty: kani::any(),
            field: kani::any(),
        },
        _ => DirectPath::Element {
            ty: kani::any(),
            index: kani::any(),
        },
    }
}

#[kani::proof]
fn verify_codegen_direct_paths_irreflexive_and_symmetric() {
    let left = any_path();
    let right = any_path();
    assert!(!paths_disjoint(left, left));
    assert_eq!(paths_disjoint(left, right), paths_disjoint(right, left));
}

#[kani::proof]
fn verify_codegen_receiver_field_disjoint_iff_field_paths_disjoint() {
    let path = any_path();
    let root: usize = kani::any();
    let ty: usize = kani::any();
    let field: usize = kani::any();
    assert_eq!(
        path_disjoint_from_receiver_field(path, root, ty, field),
        paths_disjoint(path, DirectPath::Field { root, ty, field })
    );
}

#[kani::proof]
fn verify_codegen_fold_negated_i32_index_no_overflow() {
    let value: i32 = kani::any();
    let has_negation: bool = kani::any();
    let negate: bool = kani::any();
    // Soundness precondition: negate implies has_negation in production.
    kani::assume(!negate || has_negation);
    let result = fold_negated_i32_index(value, has_negation, negate);
    if has_negation && value == i32::MIN {
        assert_eq!(result, None);
    } else {
        assert!(result.is_some());
    }
}
