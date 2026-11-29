//! Shared zero-allocation pure kernels for line-start indexing, span line-break queries,
//! column checkpoints, and UTF-16 offset stepping (`SPEC-0533`).

use super::{COLUMN_CHECKPOINT_INTERVAL, ColumnCheckpoint, Utf16Offset};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Utf16StepOutcome {
    Matched,
    InsideSurrogatePair,
    Continue(usize),
}

pub(super) fn line_index_for_offset(line_starts: &[usize], offset: usize) -> usize {
    line_starts
        .partition_point(|&line_start| line_start <= offset)
        .saturating_sub(1)
}

pub(super) fn span_has_line_break_in(line_starts: &[usize], start: usize, end: usize) -> bool {
    let next = line_starts.partition_point(|&line_start| line_start <= start);
    line_starts
        .get(next)
        .is_some_and(|&line_start| line_start <= end)
}

pub(super) fn line_end_for(line_starts: &[usize], text_len: usize, line: usize) -> usize {
    line_starts.get(line + 1).map_or(text_len, |&next| next - 1)
}

pub(super) const fn line_content_end(end: usize, crlf: bool) -> usize {
    end - crlf as usize
}

pub(super) const fn step_utf16_column(
    utf16: usize,
    target_column: usize,
    char_len_utf16: usize,
) -> Utf16StepOutcome {
    if utf16 == target_column {
        return Utf16StepOutcome::Matched;
    }
    let next = utf16 + char_len_utf16;
    if next > target_column {
        Utf16StepOutcome::InsideSurrogatePair
    } else {
        Utf16StepOutcome::Continue(next)
    }
}

pub(super) const fn finish_utf16_column(
    utf16: usize,
    target_column: usize,
    content_end: usize,
) -> Utf16Offset {
    if utf16 == target_column {
        Utf16Offset::Byte(content_end)
    } else {
        Utf16Offset::OutOfRange
    }
}

pub(super) fn select_checkpoint_before_offset(
    checkpoints: &[ColumnCheckpoint],
    line_start: usize,
    offset: usize,
) -> ColumnCheckpoint {
    if offset.saturating_sub(line_start) < COLUMN_CHECKPOINT_INTERVAL {
        return ColumnCheckpoint::line_start(line_start);
    }
    let end = checkpoints.partition_point(|point| point.offset <= offset);
    checkpoints[..end]
        .last()
        .copied()
        .unwrap_or_else(|| ColumnCheckpoint::line_start(line_start))
}

pub(super) fn select_checkpoint_before_column(
    checkpoints: &[ColumnCheckpoint],
    line_start: usize,
    end: usize,
    column: usize,
) -> ColumnCheckpoint {
    if end.saturating_sub(line_start) < COLUMN_CHECKPOINT_INTERVAL
        || column < COLUMN_CHECKPOINT_INTERVAL / 4
    {
        return ColumnCheckpoint::line_start(line_start);
    }
    let index = checkpoints.partition_point(|point| point.offset <= end && point.utf16 <= column);
    checkpoints[..index]
        .last()
        .copied()
        .unwrap_or_else(|| ColumnCheckpoint::line_start(line_start))
}
