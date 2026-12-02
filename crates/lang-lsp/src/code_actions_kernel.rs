//! `code_actions` 共享纯内核：区间重叠判定、头部后导入插入偏移扫描与未使用导入整行删除边界扫描。
//!
//! 本模块仅包含零堆分配纯函数，供 `code_actions.rs` 生产路径、单元测试与 Kani 有界验证共享。

/// 两个闭区间 `[a_start, a_end]` 与 `[b_start, b_end]` 是否存在交集。
#[inline]
pub(crate) const fn ranges_overlap_coords(
    a_start: (u32, u32),
    a_end: (u32, u32),
    b_start: (u32, u32),
    b_end: (u32, u32),
) -> bool {
    let a_before_b = a_end.0 < b_start.0 || (a_end.0 == b_start.0 && a_end.1 < b_start.1);
    let b_before_a = b_end.0 < a_start.0 || (b_end.0 == a_start.0 && b_end.1 < a_start.1);
    !(a_before_b || b_before_a)
}

/// 头部（`package` / `import`）结束后的导入插入模式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HeaderInsertMode {
    /// 头部后已到达 EOF，需要在前后均补换行。
    AtEof,
    /// 头部后紧跟行尾换行符，插入到下一行行首（按 `blank_line_before` 决定前缀）。
    AfterLineBreak,
    /// 同行还有尾随声明或块注释，在当前位置前后均补换行。
    SameLineTrailing,
}

/// 在 `bytes` 中从 `header_end` 向后跳过水平空白与可选 `;`，计算精确插入字节偏移与插入模式。
pub(crate) fn header_insertion_offset(
    bytes: &[u8],
    header_end: usize,
) -> (usize, HeaderInsertMode) {
    let mut cursor = if header_end <= bytes.len() {
        header_end
    } else {
        bytes.len()
    };
    while cursor < bytes.len() && matches!(bytes[cursor], b' ' | b'\t') {
        cursor += 1;
    }
    if cursor < bytes.len() && bytes[cursor] == b';' {
        cursor += 1;
        while cursor < bytes.len() && matches!(bytes[cursor], b' ' | b'\t') {
            cursor += 1;
        }
    }
    if cursor >= bytes.len() {
        return (bytes.len(), HeaderInsertMode::AtEof);
    }
    if bytes[cursor] == b'\r' {
        let next = if cursor + 1 < bytes.len() && bytes[cursor + 1] == b'\n' {
            cursor + 2
        } else {
            cursor + 1
        };
        return (next, HeaderInsertMode::AfterLineBreak);
    }
    if bytes[cursor] == b'\n' {
        return (cursor + 1, HeaderInsertMode::AfterLineBreak);
    }
    (cursor, HeaderInsertMode::SameLineTrailing)
}

/// 计算删除单条未使用 `import` 时的结束字节偏移（吞掉同行尾部空白与单个 CRLF/CR/LF）。
pub(crate) fn unused_import_delete_end(bytes: &[u8], import_end: usize) -> usize {
    let mut end_byte = if import_end <= bytes.len() {
        import_end
    } else {
        bytes.len()
    };
    while end_byte < bytes.len() && matches!(bytes[end_byte], b' ' | b'\t') {
        end_byte += 1;
    }
    if end_byte < bytes.len() && bytes[end_byte] == b'\r' {
        end_byte += 1;
        if end_byte < bytes.len() && bytes[end_byte] == b'\n' {
            end_byte += 1;
        }
    } else if end_byte < bytes.len() && bytes[end_byte] == b'\n' {
        end_byte += 1;
    }
    end_byte
}
