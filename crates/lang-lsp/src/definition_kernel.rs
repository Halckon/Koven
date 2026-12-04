//! `definition` 共享纯内核：定义索引半开/右边界匹配、引用声明过滤与重命名目标基数守卫。
//!
//! 本模块仅包含零堆分配纯函数，供 `definition.rs` 生产路径、单元测试与 Kani 有界验证共享。

/// 严格左闭右开匹配：`[start, end)` 非空且包含 `offset`。
#[inline]
pub(crate) const fn span_strictly_contains(start: usize, end: usize, offset: usize) -> bool {
    start <= offset && offset < end && start < end
}

/// 右边界回退匹配：非空 span 且光标恰位于 `end`（`start < offset && offset == end`）。
#[inline]
pub(crate) const fn span_at_right_boundary(start: usize, end: usize, offset: usize) -> bool {
    start < offset && offset == end
}

/// 引用查询中是否收录某条索引项（声明条目仅在 `include_declaration = true` 时收录）。
#[inline]
pub(crate) const fn should_include_reference(
    include_declaration: bool,
    is_declaration_entry: bool,
) -> bool {
    include_declaration || !is_declaration_entry
}

/// 重命名目标基数门禁结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RenameTargetArity {
    Empty,
    Single,
    SharedOverload,
}

/// 按候选目标数量划分重命名准入：0 无目标、1 单目标可继续、>= 2 拒绝共享重载引用。
#[inline]
pub(crate) const fn classify_rename_target_arity(target_count: usize) -> RenameTargetArity {
    match target_count {
        0 => RenameTargetArity::Empty,
        1 => RenameTargetArity::Single,
        _ => RenameTargetArity::SharedOverload,
    }
}
