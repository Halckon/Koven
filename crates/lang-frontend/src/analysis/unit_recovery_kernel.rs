//! F6 Slice 58 共享纯内核：`analysis/unit_recovery` 与 `analysis/unit_basic_ownership` 的恢复分流与短路门禁。
//!
//! 生产代码与 Kani harness 直接共享本模块的纯函数；零堆分配，严格保持短路求值与错误传播顺序。

/// 严格短路恢复期 Display 补全门禁：仅当 `has_valid_basic_types` 为真时才执行补全回调。
pub(crate) fn run_recovery_display_completion_by<T, E>(
    has_valid_basic_types: bool,
    complete: impl FnOnce() -> Result<Option<T>, E>,
) -> Result<Option<T>, E> {
    if !has_valid_basic_types {
        return Ok(None);
    }
    complete()
}

/// 严格短路恢复期产物选择：仅当补全产出 `Some(completed)` 时才重跑所有权检查，否则原样保留 `(typed, owned)`。
pub(crate) fn select_recovery_stage_by<T, O, E>(
    typed: T,
    owned: O,
    completed: Option<T>,
    recheck_ownership: impl FnOnce(&T) -> Result<O, E>,
) -> Result<(T, O), E> {
    match completed {
        Some(completed) => {
            let rechecked = recheck_ownership(&completed)?;
            Ok((completed, rechecked))
        }
        None => Ok((typed, owned)),
    }
}

/// 严格短路基础所有权分流：`validate` 失败（`Err(raw)`）时绝不调用所有权检查，直接返回 `Ok(Err(raw))`。
pub(crate) fn dispatch_basic_ownership_by<V, R, O, E>(
    validated: Result<V, R>,
    check_ownership: impl FnOnce(&V) -> Result<O, E>,
) -> Result<Result<(V, O), R>, E> {
    match validated {
        Ok(typed) => {
            let owned = check_ownership(&typed)?;
            Ok(Ok((typed, owned)))
        }
        Err(raw) => Ok(Err(raw)),
    }
}
