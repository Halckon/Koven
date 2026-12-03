//! 人类可读诊断中 source 名称单行转义与严重度标签纯内核。

/// source 名称单个字符的转义决策（仅转义 `\`、CR、LF 以维持单行无歧义输出）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceNameEscape {
    /// `\` -> `\\`
    Backslash,
    /// `\r` -> `\r`
    CarriageReturn,
    /// `\n` -> `\n`
    LineFeed,
    /// 其余字符原样输出。
    PassThrough(char),
}

/// 分类单个字符的转义方式。
#[inline]
pub const fn classify_source_name_char(ch: char) -> SourceNameEscape {
    match ch {
        '\\' => SourceNameEscape::Backslash,
        '\r' => SourceNameEscape::CarriageReturn,
        '\n' => SourceNameEscape::LineFeed,
        other => SourceNameEscape::PassThrough(other),
    }
}

/// 计算字节切片经 `escape_source_name` 后的精确输出字节长度（无堆分配）。
pub fn escaped_source_name_byte_len(bytes: &[u8]) -> usize {
    let mut total = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        total += match bytes[i] {
            b'\\' | b'\r' | b'\n' => 2,
            _ => 1,
        };
        i += 1;
    }
    total
}

/// 按精确预计算容量对 source 名称执行单行转义。
pub fn escape_source_name(name: &str) -> String {
    let mut escaped = String::with_capacity(escaped_source_name_byte_len(name.as_bytes()));
    for ch in name.chars() {
        match classify_source_name_char(ch) {
            SourceNameEscape::Backslash => escaped.push_str("\\\\"),
            SourceNameEscape::CarriageReturn => escaped.push_str("\\r"),
            SourceNameEscape::LineFeed => escaped.push_str("\\n"),
            SourceNameEscape::PassThrough(other) => escaped.push(other),
        }
    }
    escaped
}

/// 诊断严重度文本标签（`is_error = true` 为 `"error"`，否则 `"warning"`）。
#[inline]
pub const fn severity_label(is_error: bool) -> &'static str {
    if is_error { "error" } else { "warning" }
}
