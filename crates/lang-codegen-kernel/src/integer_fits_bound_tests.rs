use super::*;

#[test]
fn integer_fits_width_matches_exact_bounds() {
    assert!(!integer_fits_width(0, 0, true));
    assert!(!integer_fits_width(0, 129, true));
    assert!(integer_fits_width(-128, 8, true));
    assert!(integer_fits_width(127, 8, true));
    assert!(!integer_fits_width(128, 8, true));
    assert!(!integer_fits_width(-1, 8, false));
    assert!(integer_fits_width(255, 8, false));
    assert!(!integer_fits_width(256, 8, false));
    assert!(integer_fits_width(i128::MIN, 128, true));
    assert!(integer_fits_width(i128::MAX, 128, false));
    assert!(is_bitwise_integer_width(32));
    assert!(!is_bitwise_integer_width(128));
    assert!(is_koven_int_width(32, true));
    assert!(!is_koven_int_width(32, false));
    assert!(integer_fits_width(0, 127, false));
    assert!(integer_fits_width(i128::MAX, 127, false));
}
