//! 源码身份、字节范围与展示位置的统一基础设施。
#![allow(unexpected_cfgs)]

mod kernel;
#[cfg(kani)]
mod kernel_kani;
#[cfg(test)]
mod kernel_tests;

use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fmt,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

const COLUMN_CHECKPOINT_INTERVAL: usize = 128;

static NEXT_SOURCE_MAP_ID: AtomicU64 = AtomicU64::new(1);

/// 一份源码在所属 [`SourceMap`] 中的身份。
///
/// ID 只在分配它的 source map 内有意义；内部 owner identity 会拒绝来自其他 map 的同下标
/// ID，并从稳定 `Debug` 表示中隐藏。ID 不等同于文件系统路径，也不能作为稳定输出的排序
/// 依据。
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct SourceId {
    map_id: u64,
    index: usize,
}

impl fmt::Debug for SourceId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        // map identity 只用于防止跨 map 串源，不进入可能被快照保存的稳定表示。
        formatter
            .debug_tuple("SourceId")
            .field(&self.index)
            .finish()
    }
}

/// 关联源码的半开字节范围 `[start, end)`。
///
/// 行列位置不存储在 span 中，而是由 [`SourceMap::position`] 在展示边界统一计算。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Span {
    source_id: SourceId,
    start: usize,
    end: usize,
}

impl Span {
    /// 返回该范围所属的源码 ID。
    #[must_use]
    pub const fn source_id(self) -> SourceId {
        self.source_id
    }

    /// 返回包含端的字节偏移。
    #[must_use]
    pub const fn start(self) -> usize {
        self.start
    }

    /// 返回不包含端的字节偏移。
    #[must_use]
    pub const fn end(self) -> usize {
        self.end
    }

    /// 返回范围的字节长度。
    #[must_use]
    pub const fn len(self) -> usize {
        self.end - self.start
    }

    /// 返回该范围是否为空。
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.start == self.end
    }

    #[cfg(any(test, kani))]
    pub(crate) const fn synthetic_for_verification() -> Self {
        Self::synthetic_range_for_verification(0, 0)
    }

    #[cfg(any(test, kani))]
    pub(crate) const fn synthetic_range_for_verification(start: usize, end: usize) -> Self {
        Self {
            source_id: SourceId {
                map_id: 0,
                index: 0,
            },
            start,
            end,
        }
    }
}

/// 面向用户展示的 1-based 源码行列位置。
///
/// 列按行首到目标字节偏移之前的 Unicode scalar value 数量加一计算，tab 计一个 scalar。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourcePosition {
    line: usize,
    column: usize,
}

impl SourcePosition {
    /// 返回 1-based 行号。
    #[must_use]
    pub const fn line(self) -> usize {
        self.line
    }

    /// 返回 1-based 列号。
    #[must_use]
    pub const fn column(self) -> usize {
        self.column
    }
}

/// 将零起点 UTF-16 位置转换到源码字节范围的结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Utf16Offset {
    /// 位置对应的有效 UTF-8 字节边界。
    Byte(usize),
    /// 行不存在或列超出行内容。
    OutOfRange,
    /// 位置位于一个补充平面字符的代理对中间。
    InsideSurrogatePair,
}

/// source / span 校验失败的具体原因。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceError {
    /// Source ID 不属于被查询的 source map。
    InvalidSourceId {
        /// 无法解析的源码 ID。
        source_id: SourceId,
    },
    /// 用户可见名称已在当前 source map 中注册。
    DuplicateSourceName {
        /// 被拒绝的重复名称。
        name: String,
    },
    /// Span 的起点位于终点之后。
    ReversedSpan {
        /// Span 携带的源码 ID。
        source_id: SourceId,
        /// 起始字节偏移。
        start: usize,
        /// 结束字节偏移。
        end: usize,
    },
    /// 单个字节偏移超出源码范围。
    OffsetOutOfBounds {
        /// 被查询的源码 ID。
        source_id: SourceId,
        /// 被拒绝的字节偏移。
        offset: usize,
        /// 源文本的字节长度。
        source_len: usize,
    },
    /// Span 的一个或两个端点超出源码范围。
    SpanOutOfBounds {
        /// Span 携带的源码 ID。
        source_id: SourceId,
        /// 起始字节偏移。
        start: usize,
        /// 结束字节偏移。
        end: usize,
        /// 源文本的字节长度。
        source_len: usize,
    },
    /// 字节偏移落在 UTF-8 多字节字符内部。
    NotCharBoundary {
        /// 被查询的源码 ID。
        source_id: SourceId,
        /// 被拒绝的字节偏移。
        offset: usize,
    },
}

impl fmt::Display for SourceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSourceId { source_id } => {
                write!(formatter, "source ID {source_id:?} does not exist")
            }
            Self::DuplicateSourceName { name } => {
                write!(formatter, "source name {name:?} is already registered")
            }
            Self::ReversedSpan {
                source_id,
                start,
                end,
            } => write!(
                formatter,
                "span {start}..{end} for source ID {source_id:?} is reversed"
            ),
            Self::OffsetOutOfBounds {
                source_id,
                offset,
                source_len,
            } => write!(
                formatter,
                "byte offset {offset} is outside source ID {source_id:?} of length {source_len}"
            ),
            Self::SpanOutOfBounds {
                source_id,
                start,
                end,
                source_len,
            } => write!(
                formatter,
                "span {start}..{end} is outside source ID {source_id:?} of length {source_len}"
            ),
            Self::NotCharBoundary { source_id, offset } => write!(
                formatter,
                "byte offset {offset} is not a UTF-8 character boundary in source ID {source_id:?}"
            ),
        }
    }
}

impl Error for SourceError {}

/// 拥有源码文本并集中提供范围与行列换算的容器。
///
/// 添加后的名称、文本和行索引保持不可变。`SourceId` 按添加顺序分配，但面向用户的稳定
/// 产物必须按源码名称与范围排序，不能依赖该顺序。
pub struct SourceMap {
    map_id: u64,
    sources: Vec<Source>,
    names: BTreeSet<Arc<str>>,
}

impl Default for SourceMap {
    fn default() -> Self {
        Self::new()
    }
}

impl SourceMap {
    /// 创建空 source map。
    #[must_use]
    pub fn new() -> Self {
        Self {
            map_id: next_source_map_id(),
            sources: Vec::new(),
            names: BTreeSet::new(),
        }
    }

    /// 添加唯一的用户可见名称和 UTF-8 源文本，并返回 map-local ID。
    ///
    /// # Errors
    ///
    /// 当名称已在当前 map 中注册时返回 [`SourceError::DuplicateSourceName`]，现有源码保持
    /// 不变。
    pub fn add_source(
        &mut self,
        name: impl Into<String>,
        text: impl Into<String>,
    ) -> Result<SourceId, SourceError> {
        self.register_source(name.into(), text.into(), None)
    }

    /// 添加源码及宿主明确提供的文件名；文件名不参与逻辑身份，不读取文件系统。
    ///
    /// # Errors
    ///
    /// 逻辑名称重复时返回 [`SourceError::DuplicateSourceName`]。
    pub fn add_source_with_file_name(
        &mut self,
        name: impl Into<String>,
        text: impl Into<String>,
        file_name: impl Into<String>,
    ) -> Result<SourceId, SourceError> {
        self.register_source(name.into(), text.into(), Some(file_name.into()))
    }

    fn register_source(
        &mut self,
        name: String,
        text: String,
        file_name: Option<String>,
    ) -> Result<SourceId, SourceError> {
        let name: Arc<str> = name.into();
        if !self.names.insert(Arc::clone(&name)) {
            return Err(SourceError::DuplicateSourceName {
                name: name.to_string(),
            });
        }

        let source_id = SourceId {
            map_id: self.map_id,
            index: self.sources.len(),
        };
        let line_starts = line_starts(&text);
        let has_standalone_cr = has_standalone_cr(text.as_bytes());
        // Short lines never need a column index. Long lines build theirs on first use.
        let columns = line_starts
            .iter()
            .copied()
            .zip(
                line_starts
                    .iter()
                    .skip(1)
                    .copied()
                    .chain(std::iter::once(text.len())),
            )
            .enumerate()
            .filter(|&(_, (start, end))| end - start >= COLUMN_CHECKPOINT_INTERVAL)
            .map(|(line, _)| (line, OnceLock::new()))
            .collect();

        self.sources.push(Source {
            name,
            file_name,
            text,
            line_starts,
            has_standalone_cr,
            columns,
        });

        Ok(source_id)
    }

    /// 返回源码的用户可见名称。
    ///
    /// # Errors
    ///
    /// 当 ID 不属于本 map 时返回 [`SourceError::InvalidSourceId`]。
    pub fn source_name(&self, source_id: SourceId) -> Result<&str, SourceError> {
        Ok(&self.source(source_id)?.name)
    }

    /// 返回宿主提供的文件名；未提供时回退到逻辑名称。
    ///
    /// # Errors
    ///
    /// 当 ID 不属于本 map 时返回 [`SourceError::InvalidSourceId`]。
    pub fn source_file_name(&self, source_id: SourceId) -> Result<&str, SourceError> {
        let source = self.source(source_id)?;
        Ok(source.file_name.as_deref().unwrap_or(&source.name))
    }

    /// 返回不可变 UTF-8 源文本。
    ///
    /// # Errors
    ///
    /// 当 ID 不属于本 map 时返回 [`SourceError::InvalidSourceId`]。
    pub fn source_text(&self, source_id: SourceId) -> Result<&str, SourceError> {
        Ok(&self.source(source_id)?.text)
    }

    /// 返回源码是否含有不属于 CRLF 的 `\r`；结果在登记源码时算出，查询不再扫描文本。
    ///
    /// # Errors
    ///
    /// 当 ID 不属于本 map 时返回 [`SourceError::InvalidSourceId`]。
    pub fn has_standalone_cr(&self, source_id: SourceId) -> Result<bool, SourceError> {
        Ok(self.source(source_id)?.has_standalone_cr)
    }

    /// 创建一个已针对本 map 校验过的 span。
    ///
    /// # Errors
    ///
    /// 当 source ID 无效、范围逆序或越界、端点不位于 UTF-8 字符边界时，返回对应的
    /// [`SourceError`]。
    pub fn span(&self, source_id: SourceId, start: usize, end: usize) -> Result<Span, SourceError> {
        let source = self.source(source_id)?;
        if start > end {
            return Err(SourceError::ReversedSpan {
                source_id,
                start,
                end,
            });
        }

        self.validate_range(source_id, source, start, end)?;
        Ok(Span {
            source_id,
            start,
            end,
        })
    }

    /// 返回 span 对应的源码切片。
    ///
    /// # Errors
    ///
    /// 当 source ID 无效、范围越界或端点不位于 UTF-8 字符边界时，返回对应的
    /// [`SourceError`]。
    pub fn slice(&self, span: Span) -> Result<&str, SourceError> {
        let source = self.source_for_span(span)?;
        Ok(&source.text[span.start..span.end])
    }

    /// True if the span contains an LF, including the LF in a CRLF pair.
    pub(crate) fn span_has_line_break(&self, span: Span) -> Result<bool, SourceError> {
        let source = self.source_for_span(span)?;
        Ok(kernel::span_has_line_break_in(
            &source.line_starts,
            span.start,
            span.end,
        ))
    }

    /// 把字节偏移转换为统一的 1-based 行列位置。
    ///
    /// `\n` 后的第一个字节开始新行；在 `\r\n` 中，`\r` 与 `\n` 的 offset 都仍属于前一
    /// 行。尾随换行后的 EOF 位于下一行第 1 列。
    ///
    /// # Errors
    ///
    /// 当 source ID 无效、offset 越界或不位于 UTF-8 字符边界时，返回对应的
    /// [`SourceError`]。
    pub fn position(
        &self,
        source_id: SourceId,
        offset: usize,
    ) -> Result<SourcePosition, SourceError> {
        let (source, line) = self.checked_position(source_id, offset)?;
        let checkpoint = source.checkpoint_before_offset(line, offset);
        let column = checkpoint.scalars + source.text[checkpoint.offset..offset].chars().count();
        Ok(SourcePosition {
            line: line + 1,
            column: column + 1,
        })
    }

    /// 将字节偏移换算为零起点的行和 UTF-16 列。
    /// 行分隔符和无效字节偏移的处理与 [`Self::position`] 一致。
    pub fn position_utf16(
        &self,
        source_id: SourceId,
        offset: usize,
    ) -> Result<(usize, usize), SourceError> {
        let (source, line) = self.checked_position(source_id, offset)?;
        let checkpoint = source.checkpoint_before_offset(line, offset);
        let column = checkpoint.utf16
            + source.text[checkpoint.offset..offset]
                .encode_utf16()
                .count();
        Ok((line, column))
    }

    /// 将零起点的行和 UTF-16 列换算为字节偏移。
    /// 可寻址列不包含行尾 LF 或 CRLF。
    pub fn byte_offset_utf16(
        &self,
        source_id: SourceId,
        line: usize,
        column: usize,
    ) -> Result<Utf16Offset, SourceError> {
        let source = self.source(source_id)?;
        let Some(&start) = source.line_starts.get(line) else {
            return Ok(Utf16Offset::OutOfRange);
        };
        let end = source.line_end(line);
        let crlf = source.text.as_bytes().get(end) == Some(&b'\n')
            && source.text[start..end].ends_with('\r');
        let content_end = kernel::line_content_end(end, crlf);
        if column > content_end - start {
            return Ok(Utf16Offset::OutOfRange);
        }

        let checkpoint = source.checkpoint_before_column(line, start, content_end, column);
        let mut utf16 = checkpoint.utf16;
        for (relative, character) in source.text[checkpoint.offset..content_end].char_indices() {
            match kernel::step_utf16_column(utf16, column, character.len_utf16()) {
                kernel::Utf16StepOutcome::Matched => {
                    return Ok(Utf16Offset::Byte(checkpoint.offset + relative));
                }
                kernel::Utf16StepOutcome::InsideSurrogatePair => {
                    return Ok(Utf16Offset::InsideSurrogatePair);
                }
                kernel::Utf16StepOutcome::Continue(next) => {
                    utf16 = next;
                }
            }
        }
        Ok(kernel::finish_utf16_column(utf16, column, content_end))
    }

    fn checked_position(
        &self,
        source_id: SourceId,
        offset: usize,
    ) -> Result<(&Source, usize), SourceError> {
        let source = self.source(source_id)?;
        if offset > source.text.len() {
            return Err(SourceError::OffsetOutOfBounds {
                source_id,
                offset,
                source_len: source.text.len(),
            });
        }
        if !source.text.is_char_boundary(offset) {
            return Err(SourceError::NotCharBoundary { source_id, offset });
        }

        let line_index = kernel::line_index_for_offset(&source.line_starts, offset);
        Ok((source, line_index))
    }

    fn source(&self, source_id: SourceId) -> Result<&Source, SourceError> {
        if source_id.map_id != self.map_id {
            return Err(SourceError::InvalidSourceId { source_id });
        }

        self.sources
            .get(source_id.index)
            .ok_or(SourceError::InvalidSourceId { source_id })
    }

    fn source_for_span(&self, span: Span) -> Result<&Source, SourceError> {
        let source = self.source(span.source_id)?;

        self.validate_range(span.source_id, source, span.start, span.end)?;
        Ok(source)
    }

    fn validate_range(
        &self,
        source_id: SourceId,
        source: &Source,
        start: usize,
        end: usize,
    ) -> Result<(), SourceError> {
        if end > source.text.len() {
            return Err(SourceError::SpanOutOfBounds {
                source_id,
                start,
                end,
                source_len: source.text.len(),
            });
        }
        if !source.text.is_char_boundary(start) {
            return Err(SourceError::NotCharBoundary {
                source_id,
                offset: start,
            });
        }
        if !source.text.is_char_boundary(end) {
            return Err(SourceError::NotCharBoundary {
                source_id,
                offset: end,
            });
        }

        Ok(())
    }
}

fn next_source_map_id() -> u64 {
    NEXT_SOURCE_MAP_ID
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
            current.checked_add(1)
        })
        .expect("source map identity space is exhausted")
}

struct Source {
    name: Arc<str>,
    file_name: Option<String>,
    text: String,
    line_starts: Vec<usize>,
    has_standalone_cr: bool,
    columns: BTreeMap<usize, OnceLock<Vec<ColumnCheckpoint>>>,
}

#[derive(Clone, Copy)]
struct ColumnCheckpoint {
    offset: usize,
    scalars: usize,
    utf16: usize,
}

impl ColumnCheckpoint {
    fn line_start(offset: usize) -> Self {
        Self {
            offset,
            scalars: 0,
            utf16: 0,
        }
    }
}

impl Source {
    fn line_end(&self, line: usize) -> usize {
        kernel::line_end_for(&self.line_starts, self.text.len(), line)
    }

    fn checkpoint_before_offset(&self, line: usize, offset: usize) -> ColumnCheckpoint {
        let start = self.line_starts[line];
        let checkpoints = if offset - start < COLUMN_CHECKPOINT_INTERVAL {
            &[]
        } else {
            self.column_checkpoints(line)
        };
        kernel::select_checkpoint_before_offset(checkpoints, start, offset)
    }

    fn checkpoint_before_column(
        &self,
        line: usize,
        start: usize,
        end: usize,
        column: usize,
    ) -> ColumnCheckpoint {
        let checkpoints = if end - start < COLUMN_CHECKPOINT_INTERVAL
            || column < COLUMN_CHECKPOINT_INTERVAL / 4
        {
            &[]
        } else {
            self.column_checkpoints(line)
        };
        kernel::select_checkpoint_before_column(checkpoints, start, end, column)
    }

    fn column_checkpoints(&self, line: usize) -> &[ColumnCheckpoint] {
        let Some(columns) = self.columns.get(&line) else {
            return &[];
        };
        columns.get_or_init(|| {
            let start = self.line_starts[line];
            let mut checkpoints = Vec::new();
            let mut column = ColumnCheckpoint::line_start(start);
            for (relative, character) in self.text[start..self.line_end(line)].char_indices() {
                let offset = start + relative;
                if offset - column.offset >= COLUMN_CHECKPOINT_INTERVAL {
                    column.offset = offset;
                    checkpoints.push(column);
                }
                column.scalars += 1;
                column.utf16 += character.len_utf16();
            }
            checkpoints
        })
    }
}

fn has_standalone_cr(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .enumerate()
        .any(|(index, &byte)| byte == b'\r' && bytes.get(index + 1) != Some(&b'\n'))
}

fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0];

    for (offset, byte) in text.bytes().enumerate() {
        if byte == b'\n' {
            starts.push(offset + 1);
        }
    }

    starts
}

#[cfg(test)]
mod tests {
    use super::SourceMap;

    #[test]
    fn standalone_cr_flag_ignores_crlf() {
        let mut map = SourceMap::new();
        for (name, text, expected) in [
            ("lf.ko", "a\nb", false),
            ("crlf.ko", "a\r\nb\r\n", false),
            ("trailing.ko", "a\r", true),
            ("double.ko", "a\r\r\nb", true),
        ] {
            let source = map.add_source(name, text).unwrap();
            assert_eq!(map.has_standalone_cr(source).unwrap(), expected, "{name}");
        }
    }

    #[test]
    fn indexed_line_break_query_matches_lf_in_a_checked_slice() {
        let text = "甲\r\n乙\r丙\n";
        let mut map = SourceMap::new();
        let root = map.add_source("lines.ko", text).unwrap();
        let offsets: Vec<_> = text
            .char_indices()
            .map(|(offset, _)| offset)
            .chain(std::iter::once(text.len()))
            .collect();
        for (first, &start) in offsets.iter().enumerate() {
            for &end in &offsets[first..] {
                let span = map.span(root, start, end).unwrap();
                assert_eq!(
                    map.span_has_line_break(span).unwrap(),
                    text[start..end].contains('\n'),
                    "{start}..{end}"
                );
            }
        }
    }
}
