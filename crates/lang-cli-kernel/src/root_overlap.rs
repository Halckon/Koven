//! 项目源码根逻辑路径祖先与重叠判定纯内核（SPEC-0598）。

/// ASCII 大小写不敏感地判定 `left` 是否为 `right` 的严格逻辑祖先目录（`right` 以 `left/` 开头）。
#[must_use]
pub fn is_logical_ancestor_bytes(left: &[u8], right: &[u8]) -> bool {
    if left.len() >= right.len() {
        return false;
    }
    let mut i = 0;
    while i < left.len() {
        if !left[i].eq_ignore_ascii_case(&right[i]) {
            return false;
        }
        i += 1;
    }
    right[left.len()] == b'/'
}

/// ASCII 大小写不敏感地判定两个逻辑源码根是否相等或互为祖先目录。
#[must_use]
pub fn roots_logically_overlap_bytes(left: &[u8], right: &[u8]) -> bool {
    left.eq_ignore_ascii_case(right)
        || is_logical_ancestor_bytes(left, right)
        || is_logical_ancestor_bytes(right, left)
}
