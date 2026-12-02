use super::position_adapter_kernel::{
    Utf16ColumnStep, change_byte_range_valid, next_line_bounds, u32_position_in_bounds,
    utf16_column_step,
};

#[test]
fn next_line_bounds_handles_lf_crlf_bare_cr_and_eof() {
    assert_eq!(next_line_bounds(b"abc\ndef", 0), (3, 4));
    assert_eq!(next_line_bounds(b"abc\r\ndef", 0), (3, 5));
    assert_eq!(next_line_bounds(b"abc\rdef", 0), (3, 4));
    assert_eq!(next_line_bounds(b"abcdef", 0), (6, 6));
    assert_eq!(next_line_bounds(b"a\r\n", 3), (3, 3));
}

#[test]
fn utf16_column_step_and_bounds_cover_surrogates_and_overflow() {
    assert_eq!(utf16_column_step(0, 2, 0), Utf16ColumnStep::Hit);
    assert_eq!(utf16_column_step(0, 2, 1), Utf16ColumnStep::SplitSurrogate);
    assert_eq!(utf16_column_step(0, 2, 2), Utf16ColumnStep::Advance(2));
    assert_eq!(utf16_column_step(0, 1, 1), Utf16ColumnStep::Advance(1));
    assert!(change_byte_range_valid(4, 4));
    assert!(!change_byte_range_valid(5, 4));
    assert_eq!(
        u32_position_in_bounds(0, u32::MAX as usize),
        Some((0, u32::MAX))
    );
    assert_eq!(u32_position_in_bounds(u32::MAX as usize + 1, 0), None);
}
