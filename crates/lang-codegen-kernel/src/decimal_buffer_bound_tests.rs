use crate::decimal_buffer_bound::{
    DECIMAL_BUFFER_BYTES, DECIMAL_I64_MAX_DIGITS, DECIMAL_SIGNED_I64_MAX_DIGITS,
    decimal_digit_count_u64, decimal_suffix_length, required_decimal_buffer_bytes,
};

#[test]
fn decimal_buffer_constants_and_digits() {
    assert_eq!(DECIMAL_BUFFER_BYTES, 21);
    assert!(required_decimal_buffer_bytes(DECIMAL_I64_MAX_DIGITS, false) <= DECIMAL_BUFFER_BYTES);
    assert!(
        required_decimal_buffer_bytes(DECIMAL_SIGNED_I64_MAX_DIGITS, true) <= DECIMAL_BUFFER_BYTES
    );
    assert_eq!(decimal_digit_count_u64(0), 1);
    assert_eq!(decimal_digit_count_u64(9), 1);
    assert_eq!(decimal_digit_count_u64(10), 2);
    assert_eq!(decimal_digit_count_u64(u64::MAX), 20);
    assert_eq!(decimal_digit_count_u64(i64::MIN.unsigned_abs()), 19);
    assert_eq!(decimal_suffix_length(DECIMAL_BUFFER_BYTES, 1), Some(20));
    assert_eq!(decimal_suffix_length(DECIMAL_BUFFER_BYTES, 22), None);
}
