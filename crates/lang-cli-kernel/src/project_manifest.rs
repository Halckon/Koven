//! `project.toml` 项目名与 `source-roots` 路径守卫纯内核（零堆分配）。

/// `project.source-roots` 路径校验错误分类（与 `lang_cli::project::error::SourceRootError` 一一对应）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceRootIssue {
    /// 空字符串。
    Empty,
    /// 以 `/` 或 Windows 盘符前缀开头的绝对路径。
    Absolute,
    /// 包含反斜杠 `\`。
    Backslash,
    /// 以 `/` 结尾。
    TrailingSeparator,
    /// 包含空段（连续 `//`）。
    EmptySegment,
    /// 包含 `.` 段。
    CurrentSegment,
    /// 包含 `..` 段。
    ParentSegment,
    /// 某路径段带有 Windows 盘符前缀（如 `C:`）。
    WindowsPrefix,
}

/// 判断字节串是否满足合法 `project.name`：首字节为 ASCII 字母，其余为 ASCII 字母/数字/`_`/`-`。
#[inline]
pub fn valid_project_name_bytes(bytes: &[u8]) -> bool {
    if bytes.is_empty() || !bytes[0].is_ascii_alphabetic() {
        return false;
    }
    let mut i = 1usize;
    while i < bytes.len() {
        let b = bytes[i];
        if !(b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
            return false;
        }
        i += 1;
    }
    true
}

/// 判断字节串是否以 Windows 盘符前缀开头（`[A-Za-z]:`）。
#[inline]
pub const fn has_windows_drive_prefix_bytes(bytes: &[u8]) -> bool {
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// 按精确优先级校验单条 `source-roots` 路径字节串：
/// `Empty -> Absolute -> Backslash -> TrailingSeparator -> 逐段 (EmptySegment / CurrentSegment / ParentSegment / WindowsPrefix)`。
pub fn validate_source_root_bytes(bytes: &[u8]) -> Result<(), SourceRootIssue> {
    if bytes.is_empty() {
        return Err(SourceRootIssue::Empty);
    }
    if bytes[0] == b'/' || has_windows_drive_prefix_bytes(bytes) {
        return Err(SourceRootIssue::Absolute);
    }
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            return Err(SourceRootIssue::Backslash);
        }
        i += 1;
    }
    if bytes[bytes.len() - 1] == b'/' {
        return Err(SourceRootIssue::TrailingSeparator);
    }
    let mut seg_start = 0usize;
    let mut j = 0usize;
    while j <= bytes.len() {
        if j == bytes.len() || bytes[j] == b'/' {
            let seg = &bytes[seg_start..j];
            if seg.is_empty() {
                return Err(SourceRootIssue::EmptySegment);
            }
            if seg == b"." {
                return Err(SourceRootIssue::CurrentSegment);
            }
            if seg == b".." {
                return Err(SourceRootIssue::ParentSegment);
            }
            if has_windows_drive_prefix_bytes(seg) {
                return Err(SourceRootIssue::WindowsPrefix);
            }
            seg_start = j + 1;
        }
        j += 1;
    }
    Ok(())
}
