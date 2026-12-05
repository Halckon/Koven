//! A MoveOnly enum's recursive owners leave the active Result payload intact.

use super::assert_both_native_entries;

#[test]
fn boxed_enum_success_preserves_recursive_owners_and_early_return() {
    assert_both_native_entries(
        include_str!("../fixtures/boxed-result-success-0686/success.ko"),
        include_bytes!("../fixtures/boxed-result-success-0686/success.stdout"),
    );
}
