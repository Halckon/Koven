use crate::standard_register_retry::{
    should_retry_standard_register, standard_register_max_attempts,
};

#[kani::proof]
fn verify_cli_standard_register_pigeonhole_bound_full_usize() {
    let existing: usize = kani::any();
    let max_attempts = standard_register_max_attempts(existing);
    if existing < usize::MAX {
        assert!(max_attempts == existing + 1);
        assert!(max_attempts > existing);
    } else {
        assert!(max_attempts == usize::MAX);
    }
}

#[kani::proof]
fn verify_cli_standard_register_non_duplicate_never_retries_full_usize() {
    let suffix: usize = kani::any();
    let existing: usize = kani::any();
    assert!(!should_retry_standard_register(false, suffix, existing));
}

#[kani::proof]
fn verify_cli_standard_register_retry_iff_full_usize() {
    let is_dup: bool = kani::any();
    let suffix: usize = kani::any();
    let existing: usize = kani::any();
    assert!(
        should_retry_standard_register(is_dup, suffix, existing)
            == (is_dup && suffix >= 1 && suffix <= existing)
    );
}
