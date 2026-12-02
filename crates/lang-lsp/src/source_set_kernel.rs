//! `source_set` 共享纯内核：ADR-0021 v1 头部元数据校验、逻辑路径结构检验与字段白名单判定。
//!
//! 本模块仅包含零堆分配纯函数，供 `source_set.rs` 生产路径、单元测试与 Kani 有界验证共享。

/// ADR-0021 v1 `koven.sourceSet` 头部元数据错误（按 schema -> version 严格优先）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SourceSetMetaError {
    InvalidSchema,
    InvalidVersion,
}

/// 校验 `koven.sourceSet` 的 schema 与 version 头部元数据。
#[inline]
pub(crate) const fn validate_source_set_meta(
    schema_matches: bool,
    version: Option<u64>,
) -> Result<(), SourceSetMetaError> {
    if !schema_matches {
        return Err(SourceSetMetaError::InvalidSchema);
    }
    if !matches!(version, Some(1)) {
        return Err(SourceSetMetaError::InvalidVersion);
    }
    Ok(())
}

/// 判断单个 `/`-分隔逻辑路径段是否合法（非空且不为 `.` 或 `..`）。
#[inline]
pub(crate) fn logical_path_segment_valid(segment: &[u8]) -> bool {
    !segment.is_empty() && segment != b"." && segment != b".."
}

/// 判断逻辑路径字节串是否满足 ADR-0021 结构约束：
/// 非空、不以 `/` 开头、不含 `\`、以 `.ko` 结尾、且任意 `/`-分隔段均非空且不为 `.` 或 `..`。
///
/// 由于 `/`、`\`、`.`、`k`、`o` 均为单字节 ASCII（`< 0x80`），
/// 在合法 UTF-8 路径上逐字节切分与 `str::split('/')` 完全等价且零堆分配。
pub(crate) fn logical_path_bytes_valid(bytes: &[u8]) -> bool {
    if bytes.is_empty() || bytes[0] == b'/' || !bytes.ends_with(b".ko") {
        return false;
    }
    let mut seg_start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' {
            return false;
        }
        if b == b'/' {
            if !logical_path_segment_valid(&bytes[seg_start..i]) {
                return false;
            }
            seg_start = i + 1;
        }
        i += 1;
    }
    logical_path_segment_valid(&bytes[seg_start..])
}
