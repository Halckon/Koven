//! F6 Slice 63 共享纯内核：`type_checking/map_iteration` 与 `ownership_checking/compilation_unit/map_iteration_validation` 的 Map provider 双向映射、来源访问一致性与分量校验短路门。
//!
//! 生产代码与 Kani harness 直接共享本模块的纯函数；零堆分配，严格保持短路求值。

use super::{IntrinsicTypeConstructor, MapIterationKind};

/// 仅接受真实 `Map` / `MutableMap` 内建构造器，其余构造器一律返回 `None`。
#[inline]
pub(crate) const fn map_iteration_kind_from_constructor(
    value: IntrinsicTypeConstructor,
) -> Option<MapIterationKind> {
    match value {
        IntrinsicTypeConstructor::Map => Some(MapIterationKind::Map),
        IntrinsicTypeConstructor::MutableMap => Some(MapIterationKind::MutableMap),
        _ => None,
    }
}

/// 将 `MapIterationKind` 还原为精确内建构造器，与 `map_iteration_kind_from_constructor` 构成局部双射。
#[inline]
pub(crate) const fn map_iteration_kind_to_constructor(
    kind: MapIterationKind,
) -> IntrinsicTypeConstructor {
    match kind {
        MapIterationKind::Map => IntrinsicTypeConstructor::Map,
        MapIterationKind::MutableMap => IntrinsicTypeConstructor::MutableMap,
    }
}

/// 校验 Map 迭代来源是否为临时对象与 `source_access == Temporary` 严格一致。
#[inline]
pub(crate) const fn map_iteration_source_access_consistent(
    is_temporary_origin: bool,
    is_temporary_access: bool,
) -> bool {
    is_temporary_origin == is_temporary_access
}

/// 严格短路分量校验门：先检查 O(1) 的符号匹配与 `Shared` 绑定类别，再按序执行绑定注册查询与 loan 头部核对。
#[inline]
pub(crate) fn map_iteration_component_entry_valid_by(
    binding_symbol_matches: bool,
    is_shared_binding: bool,
    binding_registered: impl FnOnce() -> bool,
    loan_header_matches: impl FnOnce() -> bool,
) -> bool {
    binding_symbol_matches && is_shared_binding && binding_registered() && loan_header_matches()
}
