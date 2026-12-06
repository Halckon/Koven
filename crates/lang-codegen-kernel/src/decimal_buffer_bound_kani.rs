use crate::decimal_buffer_bound::{
    DECIMAL_BUFFER_BYTES, DECIMAL_I64_MAX_DIGITS, DECIMAL_SIGNED_I64_MAX_DIGITS,
    decimal_digit_count_u64, decimal_suffix_length, required_decimal_buffer_bytes,
};

#[kani::proof]
fn verify_codegen_decimal_digit_count_u64_bounds() {
    let value: u64 = kani::any();
    let digits = decimal_digit_count_u64(value);
    assert!(digits >= 1 && digits <= DECIMAL_I64_MAX_DIGITS);
    assert!(required_decimal_buffer_bytes(digits, false) <= DECIMAL_BUFFER_BYTES);
}

#[kani::proof]
fn verify_codegen_decimal_signed_i64_fits_buffer() {
    let value: i64 = kani::any();
    let digits = decimal_digit_count_u64(value.unsigned_abs());
    assert!(digits >= 1 && digits <= DECIMAL_SIGNED_I64_MAX_DIGITS);
    assert!(required_decimal_buffer_bytes(digits, true) <= DECIMAL_BUFFER_BYTES);
}

#[kani::proof]
fn verify_codegen_decimal_suffix_length_complement() {
    let start_slot: u32 = kani::any();
    match decimal_suffix_length(DECIMAL_BUFFER_BYTES, start_slot) {
        Some(len) => {
            assert!(start_slot <= DECIMAL_BUFFER_BYTES);
            assert_eq!(start_slot + len, DECIMAL_BUFFER_BYTES);
        }
        None => {
            assert!(start_slot > DECIMAL_BUFFER_BYTES);
        }
    }
}
