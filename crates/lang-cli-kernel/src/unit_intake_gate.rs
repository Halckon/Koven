//! 编译单元密封资源细化准入与隐式 Display 补全门禁纯内核（SPEC-0609）。

/// 编译单元资源细化准入模式。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnitIntakeMode {
    /// 禁用密封细化准入。
    Disabled,
    /// 单文件准入模式。
    Single,
    /// 双文件跨文件准入模式。
    CrossFile,
}

/// 所有权校验返回未决事实时的重试决策。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OwnershipRetryOutcome {
    /// 走密封资源细化产物。
    PreparedResource,
    /// 走单文件循环资源细化产物。
    PreparedLoopResource,
    /// 拒绝并报 `IncompleteOwnership`。
    IncompleteOwnership,
}

/// 已检查编译单元的产物形态分类。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CheckedProductKind {
    /// 普通已验证产物。
    Basic,
    /// 常量启用产物。
    Constant,
    /// 密封资源细化产物。
    PreparedResource,
    /// 密封循环资源细化产物。
    PreparedLoopResource,
    /// 精确控制流边经证明的混合循环细化产物。
    PreparedMixedLoop,
}

/// 判定所有权未决事实时的重试路由（`PreparedResource > PreparedLoopResource > IncompleteOwnership`）。
#[must_use]
pub const fn decide_unit_ownership_retry(
    mode: UnitIntakeMode,
    has_prepared_resource: bool,
    intake_allows_resource: bool,
    has_prepared_loop_resource: bool,
) -> OwnershipRetryOutcome {
    if !matches!(mode, UnitIntakeMode::Disabled) && has_prepared_resource && intake_allows_resource
    {
        OwnershipRetryOutcome::PreparedResource
    } else if matches!(mode, UnitIntakeMode::Single) && has_prepared_loop_resource {
        OwnershipRetryOutcome::PreparedLoopResource
    } else {
        OwnershipRetryOutcome::IncompleteOwnership
    }
}

/// 判定给定产物形态是否允许执行隐式 `Display` 类型补全。
#[must_use]
pub const fn should_run_display_completion(kind: CheckedProductKind) -> bool {
    matches!(
        kind,
        CheckedProductKind::Basic | CheckedProductKind::Constant
    )
}
