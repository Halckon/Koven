use super::tagged_union_storage::{compute_tagged_storage_units, effective_unit_size};

#[kani::proof]
fn verify_codegen_tagged_storage_covers_max_size_full_u64() {
    let max_size: u64 = kani::any();
    let unit_idx: u8 = kani::any();
    kani::assume(unit_idx < 6);
    let unit_size: u64 = match unit_idx {
        0 => 0,
        1 => 1,
        2 => 2,
        3 => 4,
        4 => 8,
        _ => 16,
    };
    let eff = effective_unit_size(unit_size);
    assert!(eff >= 1);
    if let Some(units) = compute_tagged_storage_units(max_size, unit_size) {
        let covered = u128::from(units) * u128::from(eff);
        assert!(covered >= u128::from(max_size));
        if units > 0 {
            assert!(u128::from(units - 1) * u128::from(eff) < u128::from(max_size));
        }
    }
}

#[kani::proof]
fn verify_codegen_tagged_storage_zero_max_is_zero_full_u64() {
    let unit_size: u64 = kani::any();
    assert_eq!(compute_tagged_storage_units(0, unit_size), Some(0));
}

#[kani::proof]
fn verify_codegen_tagged_storage_unit1_exact_full_u64() {
    let max_size: u64 = kani::any();
    let res = compute_tagged_storage_units(max_size, 1);
    if max_size <= u64::from(u32::MAX) {
        assert_eq!(res, Some(max_size as u32));
    } else {
        assert!(res.is_none());
    }
}
