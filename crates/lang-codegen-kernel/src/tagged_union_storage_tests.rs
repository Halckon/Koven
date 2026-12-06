use super::tagged_union_storage::{compute_tagged_storage_units, effective_unit_size};

#[test]
fn tagged_storage_units_examples() {
    assert_eq!(effective_unit_size(0), 1);
    assert_eq!(effective_unit_size(8), 8);
    assert_eq!(compute_tagged_storage_units(0, 8), Some(0));
    assert_eq!(compute_tagged_storage_units(9, 8), Some(2));
    assert_eq!(
        compute_tagged_storage_units(u64::from(u32::MAX), 1),
        Some(u32::MAX)
    );
    assert_eq!(
        compute_tagged_storage_units(u64::from(u32::MAX) + 1, 1),
        None
    );
}
