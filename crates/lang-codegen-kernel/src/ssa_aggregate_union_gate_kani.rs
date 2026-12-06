use crate::ssa_aggregate_union_gate::{
    CompositeOwnership, derive_composite_ownership, is_valid_aggregate_ownership,
    is_valid_tagged_union_header,
};

#[kani::proof]
fn verify_codegen_composite_ownership_derivation() {
    let any_move_only: bool = kani::any();
    assert_eq!(
        derive_composite_ownership(any_move_only),
        if any_move_only {
            CompositeOwnership::MoveOnly
        } else {
            CompositeOwnership::Copyable
        }
    );
}

#[kani::proof]
fn verify_codegen_aggregate_ownership_iff_derived() {
    let declared_move_only: bool = kani::any();
    let any_field_move_only: bool = kani::any();
    let declared = if declared_move_only {
        CompositeOwnership::MoveOnly
    } else {
        CompositeOwnership::Copyable
    };
    assert_eq!(
        is_valid_aggregate_ownership(declared, any_field_move_only),
        declared == derive_composite_ownership(any_field_move_only)
    );
}

#[kani::proof]
fn verify_codegen_tagged_union_header_iff() {
    let variant_count: usize = kani::any();
    let declared_move_only: bool = kani::any();
    let any_variant_move_only: bool = kani::any();
    let declared = if declared_move_only {
        CompositeOwnership::MoveOnly
    } else {
        CompositeOwnership::Copyable
    };
    assert_eq!(
        is_valid_tagged_union_header(variant_count, declared, any_variant_move_only),
        variant_count > 0 && is_valid_aggregate_ownership(declared, any_variant_move_only)
    );
}
