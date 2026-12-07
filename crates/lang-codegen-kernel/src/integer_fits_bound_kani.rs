use super::*;

#[kani::proof]
fn verify_integer_fits_no_shift_overflow() {
    let val: i128 = kani::any();
    let bits: u16 = kani::any();
    let signed: bool = kani::any();
    let fits = integer_fits_width(val, bits, signed);
    if bits == 0 || bits > 128 {
        assert!(!fits);
    }
    if bits >= 1 && bits <= 128 && val == 0 {
        assert!(fits);
    }
}

#[kani::proof]
fn verify_integer_fits_unsigned_nonnegative() {
    let val: i128 = kani::any();
    let bits: u16 = kani::any();
    if val < 0 {
        assert!(!integer_fits_width(val, bits, false));
    }
}

#[kani::proof]
fn verify_bitwise_and_koven_int_widths() {
    let bits: u16 = kani::any();
    let signed: bool = kani::any();
    assert_eq!(
        is_bitwise_integer_width(bits),
        bits == 8 || bits == 16 || bits == 32 || bits == 64
    );
    assert_eq!(is_koven_int_width(bits, signed), bits == 32 && signed);
}
