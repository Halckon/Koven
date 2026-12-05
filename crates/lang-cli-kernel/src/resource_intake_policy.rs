//! 跨文件资源细化准入来源归属判定纯内核（SPEC-0612）。

/// 判定单个资源来源 ID 是否属于双文件用户源对 `(pair_a, pair_b)`。
#[must_use]
pub const fn in_user_pair(id: u32, pair_a: u32, pair_b: u32) -> bool {
    id == pair_a || id == pair_b
}

/// 判定跨文件 `ResourceIntake::CrossFile` 是否准入给定的资源细化视图摘要。
#[allow(clippy::too_many_arguments)]
#[must_use]
pub const fn allows_cross_file_resource_intake(
    caller_count: usize,
    has_additional_column: bool,
    is_nominal_resource: bool,
    owner_id: u32,
    body_id: u32,
    callee_id: u32,
    pair_a: u32,
    pair_b: u32,
) -> bool {
    caller_count == 1
        && !has_additional_column
        && is_nominal_resource
        && owner_id != body_id
        && in_user_pair(owner_id, pair_a, pair_b)
        && in_user_pair(body_id, pair_a, pair_b)
        && in_user_pair(callee_id, pair_a, pair_b)
}
