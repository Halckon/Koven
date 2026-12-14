//! `workspace_manifest` 共享纯内核：十六进制字符解码、TOML 注释裁剪状态机与 `file://` URI 字节分类。
//!
//! 本模块仅包含零堆分配纯函数，供 `workspace_manifest.rs` 生产路径、单元测试与 Kani 有界验证共享。

/// 将单个 ASCII 十六进制字节解码为 `0..=15`，非法字节返回 `None`。
#[inline]
pub(crate) const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// 计算单行 TOML 文本中首个引号外 `#` 注释起始字节偏移；若无注释则返回 `bytes.len()`。
///
/// 同时识别双引号基本字符串（支持 `\` 转义）与单引号字面量字符串（TOML 语义下不处理 `\` 转义）。
/// 由于 `\`、`"`、`'`、`#` 均为单字节 ASCII（`< 0x80`），在合法 UTF-8 字节切片上扫描
/// 返回的偏移必然落在 UTF-8 字符边界上。
#[cfg(any(test, kani))]
pub(crate) fn strip_toml_comment_len(bytes: &[u8]) -> usize {
    let mut in_double = false;
    let mut in_single = false;
    let mut escape = false;
    let mut idx = 0usize;
    while idx < bytes.len() {
        let b = bytes[idx];
        if escape {
            escape = false;
            idx += 1;
            continue;
        }
        if in_double {
            match b {
                b'\\' => escape = true,
                b'"' => in_double = false,
                _ => {}
            }
        } else if in_single {
            if b == b'\'' {
                in_single = false;
            }
        } else {
            match b {
                b'"' => in_double = true,
                b'\'' => in_single = true,
                b'#' => return idx,
                _ => {}
            }
        }
        idx += 1;
    }
    bytes.len()
}

/// 判断路径字节在 `file://` URI 编码中是否可直接保留（无需 `%XX` 百分号编码）。
#[inline]
pub(crate) const fn is_uri_unreserved_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~')
}

/// 从 `file://` URI 原始字符串提取以 `/` 开头的本地路径片段（兼容可选 `localhost` 主机段）。
#[inline]
pub(crate) fn file_uri_path_part(raw: &str) -> Option<&str> {
    let rest = raw.strip_prefix("file://")?;
    let path_part = rest.strip_prefix("localhost").unwrap_or(rest);
    if !path_part.starts_with('/') {
        return None;
    }
    Some(path_part)
}
