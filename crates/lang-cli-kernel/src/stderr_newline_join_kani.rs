use crate::stderr_newline_join::{appended_stderr_len, needs_trailing_newline_before_append};

#[kani::proof]
fn verify_cli_stderr_needs_newline_full_usize() {
    let len: usize = kani::any();
    let ends_nl: bool = kani::any();
    assert_eq!(
        needs_trailing_newline_before_append(len, ends_nl),
        len > 0 && !ends_nl
    );
}

#[kani::proof]
fn verify_cli_stderr_appended_len_bounds_full_usize() {
    let base: usize = kani::any();
    let suffix: usize = kani::any();
    let ends_nl: bool = kani::any();
    kani::assume(base <= usize::MAX / 4 && suffix <= usize::MAX / 4);
    let total = appended_stderr_len(base, ends_nl, suffix);
    assert!(total >= base + suffix);
    assert!(total <= base + suffix + 1);
}

#[kani::proof]
fn verify_cli_stderr_appended_len_exact_iff_full_usize() {
    let base: usize = kani::any();
    let suffix: usize = kani::any();
    let ends_nl: bool = kani::any();
    kani::assume(base <= usize::MAX / 4 && suffix <= usize::MAX / 4);
    let total = appended_stderr_len(base, ends_nl, suffix);
    assert_eq!(total == base + suffix, base == 0 || ends_nl);
}
