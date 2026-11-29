use super::kernel::{
    Utf16StepOutcome, finish_utf16_column, line_content_end, line_end_for, line_index_for_offset,
    span_has_line_break_in, step_utf16_column,
};
use super::{SourceMap, Utf16Offset};

#[test]
fn line_index_and_span_line_break_kernels_match_contract() {
    let starts = [0usize, 4, 9, 10];
    assert_eq!(line_index_for_offset(&starts, 0), 0);
    assert_eq!(line_index_for_offset(&starts, 3), 0);
    assert_eq!(line_index_for_offset(&starts, 4), 1);
    assert_eq!(line_index_for_offset(&starts, 9), 2);
    assert_eq!(line_index_for_offset(&starts, 10), 3);
    assert_eq!(line_index_for_offset(&starts, 15), 3);

    assert_eq!(line_end_for(&starts, 15, 0), 3);
    assert_eq!(line_end_for(&starts, 15, 1), 8);
    assert_eq!(line_end_for(&starts, 15, 2), 9);
    assert_eq!(line_end_for(&starts, 15, 3), 15);
    assert_eq!(line_content_end(8, false), 8);
    assert_eq!(line_content_end(8, true), 7);

    assert!(!span_has_line_break_in(&starts, 0, 3));
    assert!(span_has_line_break_in(&starts, 0, 4));
    assert!(!span_has_line_break_in(&starts, 4, 8));
    assert!(span_has_line_break_in(&starts, 4, 9));
    assert!(span_has_line_break_in(&starts, 9, 10));
    assert!(!span_has_line_break_in(&starts, 10, 15));
}

#[test]
fn utf16_step_kernel_and_production_source_map_agree_on_surrogates_and_crlf() {
    assert_eq!(step_utf16_column(0, 0, 2), Utf16StepOutcome::Matched);
    assert_eq!(
        step_utf16_column(0, 1, 2),
        Utf16StepOutcome::InsideSurrogatePair
    );
    assert_eq!(step_utf16_column(0, 2, 2), Utf16StepOutcome::Continue(2));
    assert_eq!(finish_utf16_column(2, 2, 14), Utf16Offset::Byte(14));
    assert_eq!(finish_utf16_column(2, 3, 14), Utf16Offset::OutOfRange);

    // Production entry point with BMP, supplementary plane emoji, and CRLF.
    let text = "a😀b\r\nc";
    let mut map = SourceMap::new();
    let id = map.add_source("utf16.ko", text).unwrap();
    assert_eq!(
        map.byte_offset_utf16(id, 0, 0).unwrap(),
        Utf16Offset::Byte(0)
    );
    assert_eq!(
        map.byte_offset_utf16(id, 0, 1).unwrap(),
        Utf16Offset::Byte(1)
    );
    assert_eq!(
        map.byte_offset_utf16(id, 0, 2).unwrap(),
        Utf16Offset::InsideSurrogatePair
    );
    assert_eq!(
        map.byte_offset_utf16(id, 0, 3).unwrap(),
        Utf16Offset::Byte(5)
    );
    assert_eq!(
        map.byte_offset_utf16(id, 0, 4).unwrap(),
        Utf16Offset::Byte(6)
    );
    assert_eq!(
        map.byte_offset_utf16(id, 0, 5).unwrap(),
        Utf16Offset::OutOfRange
    );
    assert_eq!(map.position_utf16(id, 5).unwrap(), (0, 3));
    assert_eq!(map.position_utf16(id, 8).unwrap(), (1, 0));
}

#[test]
fn production_long_line_checkpoints_match_exact_utf16_roundtrip() {
    let long_line = format!("{}😀z\n", "x".repeat(300));
    let mut map = SourceMap::new();
    let id = map.add_source("long.ko", &long_line).unwrap();
    assert_eq!(
        map.byte_offset_utf16(id, 0, 300).unwrap(),
        Utf16Offset::Byte(300)
    );
    assert_eq!(
        map.byte_offset_utf16(id, 0, 301).unwrap(),
        Utf16Offset::InsideSurrogatePair
    );
    assert_eq!(
        map.byte_offset_utf16(id, 0, 302).unwrap(),
        Utf16Offset::Byte(304)
    );
    assert_eq!(map.position_utf16(id, 304).unwrap(), (0, 302));
}
