//! `SourceMap` UTF-8 byte position与 LSP UTF-16 position 的集中适配。

use std::{error::Error, fmt};

use lang_frontend::source::{SourceError, SourceId, SourceMap, Span, Utf16Offset};
use lsp_types::{Position, Range, TextDocumentContentChangeEvent};

pub(crate) fn span_range(sources: &SourceMap, span: Span) -> Result<Range, PositionMappingError> {
    Ok(Range::new(
        utf16_position(sources, span.source_id(), span.start())?,
        utf16_position(sources, span.source_id(), span.end())?,
    ))
}

/// 把 UTF-8 byte offset 转成 0-based UTF-16 position；行尾按 LSP 规范识别 LF、CRLF 与裸 CR。
pub(crate) fn utf16_position(
    sources: &SourceMap,
    source_id: SourceId,
    offset: usize,
) -> Result<Position, PositionMappingError> {
    // `SourceMap` 先校验 offset 边界；它只按 LF 分行，含裸 CR 的文本改用 LSP 分行规则。
    let mut mapped = sources.position_utf16(source_id, offset)?;
    if sources.has_standalone_cr(source_id)? {
        mapped = utf16_offset_in_text(sources.source_text(source_id)?, offset);
    }
    let (line, column) = mapped;
    let (line, column) = crate::position_adapter_kernel::u32_position_in_bounds(line, column)
        .ok_or(PositionMappingError::PositionOverflow)?;
    Ok(Position::new(line, column))
}

/// 把打开 buffer 中的 0-based UTF-16 cursor 转回 UTF-8 byte boundary。
///
/// 不存在的行或超过行内容的 character 返回 `Ok(None)`；surrogate pair 中间位置是无效 LSP
/// position，返回具体错误。LF、CRLF 与裸 CR terminator 不属于可寻址行内容。
pub(crate) fn byte_offset(
    sources: &SourceMap,
    source_id: SourceId,
    position: Position,
) -> Result<Option<usize>, PositionMappingError> {
    if sources.has_standalone_cr(source_id)? {
        return match utf16_pos_in_text(sources.source_text(source_id)?, position) {
            Ok(offset) => Ok(Some(offset)),
            Err(PositionMappingError::InvalidChangeRange) => Ok(None),
            Err(error) => Err(error),
        };
    }
    let line =
        usize::try_from(position.line).map_err(|_| PositionMappingError::PositionOverflow)?;
    let column =
        usize::try_from(position.character).map_err(|_| PositionMappingError::PositionOverflow)?;
    match sources.byte_offset_utf16(source_id, line, column)? {
        Utf16Offset::Byte(offset) => Ok(Some(offset)),
        Utf16Offset::OutOfRange => Ok(None),
        Utf16Offset::InsideSurrogatePair => Err(PositionMappingError::InsideSurrogatePair),
    }
}

/// 按 LSP 3.17 顺序将一组全量或增量 `TextDocumentContentChangeEvent` 应用到文档文本。
pub(crate) fn apply_content_changes(
    initial: &str,
    changes: &[TextDocumentContentChangeEvent],
) -> Result<String, PositionMappingError> {
    let mut text = initial.to_owned();
    for change in changes {
        let Some(range) = change.range else {
            text.clone_from(&change.text);
            continue;
        };
        let start_byte = change_offset(&text, range.start)?;
        let end_byte = change_offset(&text, range.end)?;
        if !crate::position_adapter_kernel::change_byte_range_valid(start_byte, end_byte) {
            return Err(PositionMappingError::InvalidChangeRange);
        }
        text.replace_range(start_byte..end_byte, &change.text);
    }
    Ok(text)
}

/// 变更端点：character 超过行尾时按 LSP 规定取行尾；不存在的行仍是错误。
fn change_offset(text: &str, pos: Position) -> Result<usize, PositionMappingError> {
    locate_utf16(text, pos).map(|(offset, _)| offset)
}

/// 查询用 cursor 只接受真实存在的位置，不做钳制。
fn utf16_pos_in_text(text: &str, pos: Position) -> Result<usize, PositionMappingError> {
    match locate_utf16(text, pos)? {
        (offset, true) => Ok(offset),
        (_, false) => Err(PositionMappingError::InvalidChangeRange),
    }
}

/// 返回 position 的 byte offset 及其是否精确存在；character 超过行尾时给出行尾与 `false`。
fn locate_utf16(text: &str, pos: Position) -> Result<(usize, bool), PositionMappingError> {
    let target_line =
        usize::try_from(pos.line).map_err(|_| PositionMappingError::PositionOverflow)?;
    let target_col =
        usize::try_from(pos.character).map_err(|_| PositionMappingError::PositionOverflow)?;
    let bytes = text.as_bytes();
    let mut line_start = 0usize;
    for _ in 0..target_line {
        let (content_end, next_start) = next_line_bounds(bytes, line_start);
        if next_start == content_end {
            return Err(PositionMappingError::InvalidChangeRange);
        }
        line_start = next_start;
    }
    let (content_end, _) = next_line_bounds(bytes, line_start);
    let mut utf16 = 0usize;
    for (rel, ch) in text[line_start..content_end].char_indices() {
        match crate::position_adapter_kernel::utf16_column_step(utf16, ch.len_utf16(), target_col) {
            crate::position_adapter_kernel::Utf16ColumnStep::Hit => {
                return Ok((line_start + rel, true));
            }
            crate::position_adapter_kernel::Utf16ColumnStep::SplitSurrogate => {
                return Err(PositionMappingError::InsideSurrogatePair);
            }
            crate::position_adapter_kernel::Utf16ColumnStep::Advance(next) => utf16 = next,
        }
    }
    Ok((content_end, utf16 == target_col))
}

/// 按 LSP 行尾规则定位已校验的 byte offset，返回 (行, UTF-16 列)。
fn utf16_offset_in_text(text: &str, offset: usize) -> (usize, usize) {
    let bytes = text.as_bytes();
    let mut line = 0usize;
    let mut line_start = 0usize;
    loop {
        let (content_end, next_start) = next_line_bounds(bytes, line_start);
        if next_start == content_end || offset < next_start {
            let column = text[line_start..offset].encode_utf16().count();
            return (line, column);
        }
        line += 1;
        line_start = next_start;
    }
}

fn next_line_bounds(bytes: &[u8], start: usize) -> (usize, usize) {
    crate::position_adapter_kernel::next_line_bounds(bytes, start)
}

#[derive(Debug)]
pub(crate) enum PositionMappingError {
    Source(SourceError),
    PositionOverflow,
    InsideSurrogatePair,
    InvalidChangeRange,
}

impl fmt::Display for PositionMappingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Source(error) => write!(formatter, "invalid source position: {error}"),
            Self::PositionOverflow => formatter.write_str("source position exceeds LSP u32 range"),
            Self::InsideSurrogatePair => {
                formatter.write_str("LSP position splits a UTF-16 surrogate pair")
            }
            Self::InvalidChangeRange => {
                formatter.write_str("incremental change range is outside document bounds")
            }
        }
    }
}

impl Error for PositionMappingError {}

impl From<SourceError> for PositionMappingError {
    fn from(error: SourceError) -> Self {
        Self::Source(error)
    }
}

#[cfg(test)]
mod tests {
    use lang_frontend::source::SourceMap;
    use lsp_types::{Position, Range};

    use super::{PositionMappingError, byte_offset, span_range, utf16_position};

    #[test]
    fn maps_utf8_and_utf16_both_directions_across_crlf_and_eof() {
        let mut sources = SourceMap::new();
        let source = sources
            .add_source("unicode.ko", "a😀b\r\nnext\n")
            .expect("source");
        let emoji_to_b = sources.span(source, 1, 6).expect("span");
        assert_eq!(
            span_range(&sources, emoji_to_b).expect("range"),
            Range::new(Position::new(0, 1), Position::new(0, 4))
        );
        assert_eq!(
            byte_offset(&sources, source, Position::new(0, 3)).expect("offset"),
            Some(5)
        );
        assert_eq!(
            byte_offset(&sources, source, Position::new(1, 4)).expect("offset"),
            Some(12)
        );
        assert_eq!(
            byte_offset(&sources, source, Position::new(2, 0)).expect("EOF line"),
            Some(13)
        );
    }

    #[test]
    fn maps_standalone_cr_mixed_with_crlf_and_lf_in_both_directions() {
        let mut sources = SourceMap::new();
        // Trailing lone CR: EOF is (1, 0), and (0, 2) is out of range (CR is a line terminator).
        let lone_cr = sources.add_source("lone-cr.ko", "x\r").expect("source");
        assert_eq!(
            utf16_position(&sources, lone_cr, 0).expect("pos 0"),
            Position::new(0, 0)
        );
        assert_eq!(
            utf16_position(&sources, lone_cr, 1).expect("pos 1"),
            Position::new(0, 1)
        );
        assert_eq!(
            utf16_position(&sources, lone_cr, 2).expect("EOF"),
            Position::new(1, 0)
        );
        assert_eq!(
            byte_offset(&sources, lone_cr, Position::new(0, 1)).expect("line 0 end"),
            Some(1)
        );
        assert_eq!(
            byte_offset(&sources, lone_cr, Position::new(0, 2)).expect("past CR"),
            None
        );
        assert_eq!(
            byte_offset(&sources, lone_cr, Position::new(1, 0)).expect("EOF"),
            Some(2)
        );

        // Mixed CR, CRLF, LF with surrogate pair:
        // "a😀\r" -> [0..6], "b\r\n" -> [6..9], "c\n" -> [9..11], EOF -> 11
        let mixed = sources
            .add_source("mixed.ko", "a😀\rb\r\nc\n")
            .expect("source");
        for (offset, pos) in [
            (0, Position::new(0, 0)),
            (1, Position::new(0, 1)),
            (5, Position::new(0, 3)),
            (6, Position::new(1, 0)),
            (7, Position::new(1, 1)),
            (9, Position::new(2, 0)),
            (10, Position::new(2, 1)),
            (11, Position::new(3, 0)),
        ] {
            assert_eq!(
                utf16_position(&sources, mixed, offset).expect("forward"),
                pos,
                "offset {offset}"
            );
            assert_eq!(
                byte_offset(&sources, mixed, pos).expect("reverse"),
                Some(offset),
                "pos {pos:?}"
            );
        }
        assert!(matches!(
            byte_offset(&sources, mixed, Position::new(0, 2)),
            Err(PositionMappingError::InsideSurrogatePair)
        ));
        assert_eq!(
            byte_offset(&sources, mixed, Position::new(0, 4)).expect("CR column"),
            None
        );
        assert_eq!(
            byte_offset(&sources, mixed, Position::new(4, 0)).expect("past EOF line"),
            None
        );
    }

    #[test]
    fn rejects_surrogate_middle_and_returns_none_for_out_of_range_positions() {
        let mut sources = SourceMap::new();
        let source = sources.add_source("unicode.ko", "😀\r\n").expect("source");
        assert!(matches!(
            byte_offset(&sources, source, Position::new(0, 1)),
            Err(PositionMappingError::InsideSurrogatePair)
        ));
        assert_eq!(
            byte_offset(&sources, source, Position::new(0, 3)).expect("column"),
            None
        );
        assert_eq!(
            byte_offset(&sources, source, Position::new(2, 0)).expect("line"),
            None
        );
    }
}
