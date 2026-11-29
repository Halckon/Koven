use super::kernel::{
    Utf16StepOutcome, finish_utf16_column, line_content_end, line_end_for, line_index_for_offset,
    select_checkpoint_before_column, select_checkpoint_before_offset, span_has_line_break_in,
    step_utf16_column,
};
use super::{COLUMN_CHECKPOINT_INTERVAL, ColumnCheckpoint, Utf16Offset};

#[kani::proof]
#[kani::unwind(8)]
fn verify_line_index_and_span_line_break_len_6() {
    let len: usize = kani::any();
    kani::assume((1..=6).contains(&len));
    let mut starts = [0usize; 6];
    let mut i = 1usize;
    while i < len {
        let delta: usize = kani::any();
        kani::assume((1..=16).contains(&delta));
        starts[i] = starts[i - 1] + delta;
        i += 1;
    }
    let text_len = starts[len - 1] + (kani::any::<usize>() % 16);
    let ls = &starts[..len];

    // 1. `line_index_for_offset` brackets offset and is monotone.
    let offset1: usize = kani::any();
    let offset2: usize = kani::any();
    kani::assume(offset1 <= offset2 && offset2 <= text_len);
    let idx1 = line_index_for_offset(ls, offset1);
    let idx2 = line_index_for_offset(ls, offset2);
    assert!(idx1 < len && idx2 < len);
    assert!(idx1 <= idx2);
    assert!(ls[idx1] <= offset1);
    if idx1 + 1 < len {
        assert!(offset1 < ls[idx1 + 1]);
    }
    let line_end = line_end_for(ls, text_len, idx1);
    assert!(ls[idx1] <= line_end && line_end <= text_len);

    // 2. `span_has_line_break_in` matches linear existence of start < ls[k] <= end.
    let mut exists_in_range = false;
    let mut k = 0usize;
    while k < len {
        if offset1 < ls[k] && ls[k] <= offset2 {
            exists_in_range = true;
        }
        k += 1;
    }
    assert_eq!(
        span_has_line_break_in(ls, offset1, offset2),
        exists_in_range
    );
}

#[kani::proof]
#[kani::unwind(8)]
fn verify_utf16_step_and_scan_len_6() {
    let n: usize = kani::any();
    kani::assume(n <= 6);
    let mut lens = [1usize; 6];
    let mut total_utf16 = 0usize;
    let mut i = 0usize;
    while i < n {
        let is_surrogate: bool = kani::any();
        lens[i] = if is_surrogate { 2 } else { 1 };
        total_utf16 += lens[i];
        i += 1;
    }

    let target: usize = kani::any();
    kani::assume(target <= 16);
    let start_offset = 10usize;
    let content_end = start_offset + total_utf16;

    let mut utf16 = 0usize;
    let mut outcome: Option<Utf16Offset> = None;
    let mut idx = 0usize;
    while idx < n {
        match step_utf16_column(utf16, target, lens[idx]) {
            Utf16StepOutcome::Matched => {
                outcome = Some(Utf16Offset::Byte(start_offset + utf16));
                break;
            }
            Utf16StepOutcome::InsideSurrogatePair => {
                assert_eq!(lens[idx], 2);
                assert_eq!(target, utf16 + 1);
                outcome = Some(Utf16Offset::InsideSurrogatePair);
                break;
            }
            Utf16StepOutcome::Continue(next) => {
                assert_eq!(next, utf16 + lens[idx]);
                utf16 = next;
            }
        }
        idx += 1;
    }
    let result = outcome.unwrap_or_else(|| finish_utf16_column(utf16, target, content_end));
    if target > total_utf16 {
        assert_eq!(result, Utf16Offset::OutOfRange);
    } else if target == total_utf16 {
        assert_eq!(result, Utf16Offset::Byte(content_end));
    } else {
        assert!(!matches!(result, Utf16Offset::OutOfRange));
    }

    // CRLF content end invariant.
    let end: usize = kani::any();
    kani::assume((1..=1000).contains(&end));
    assert_eq!(line_content_end(end, false), end);
    assert_eq!(line_content_end(end, true), end - 1);
}

#[kani::proof]
#[kani::unwind(6)]
fn verify_checkpoint_selection_invariants_len_4() {
    let line_start: usize = kani::any();
    kani::assume(line_start <= 100);
    let n: usize = kani::any();
    kani::assume(n <= 4);

    let mut cps = [ColumnCheckpoint::line_start(line_start); 4];
    let mut prev_off = line_start;
    let mut prev_utf16 = 0usize;
    let mut i = 0usize;
    while i < n {
        let d_off: usize = kani::any();
        let d_u16: usize = kani::any();
        kani::assume((COLUMN_CHECKPOINT_INTERVAL..=256).contains(&d_off));
        kani::assume((1..=d_off).contains(&d_u16));
        prev_off += d_off;
        prev_utf16 += d_u16;
        cps[i] = ColumnCheckpoint {
            offset: prev_off,
            scalars: prev_utf16,
            utf16: prev_utf16,
        };
        i += 1;
    }

    let end = prev_off + 200;
    let offset: usize = kani::any();
    kani::assume(line_start <= offset && offset <= end);
    let cp_off = select_checkpoint_before_offset(&cps[..n], line_start, offset);
    assert!(line_start <= cp_off.offset && cp_off.offset <= offset);

    let col: usize = kani::any();
    kani::assume(col <= prev_utf16 + 200);
    let cp_col = select_checkpoint_before_column(&cps[..n], line_start, end, col);
    assert!(line_start <= cp_col.offset && cp_col.offset <= end);
    assert!(cp_col.utf16 <= col);
}
