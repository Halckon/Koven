//! F6 第四十九片：`ownership_checking/handoff` 与 `const_handoff` 零分配共享纯内核。
//!
//! 将普通 owned compilation unit 与常量专用 owned compilation unit 交接的来源门与分析身份门
//! 错误仲裁规则抽离为纯函数，由生产 `handoff.rs` / `const_handoff.rs` 与 Kani harness 直接共享。

use super::OwnedCompilationUnitViewError;

/// 来源与签名身份门仲裁：来源 index 重建失败严格优先返回 `MismatchedSource`，
/// 其余身份不匹配返回 `MismatchedAnalysis`，三项全真方放行。
#[inline]
pub(crate) const fn validate_source_analysis_gate(
    index_rebuilt_ok: bool,
    index_matches_names: bool,
    signatures_compatible: bool,
) -> Result<(), OwnedCompilationUnitViewError> {
    if !index_rebuilt_ok {
        return Err(OwnedCompilationUnitViewError::MismatchedSource);
    }
    if !index_matches_names || !signatures_compatible {
        return Err(OwnedCompilationUnitViewError::MismatchedAnalysis);
    }
    Ok(())
}

/// 完整交接门仲裁：保留来源门错误优先级，仅在来源门通过且 ownership 兼容时放行。
#[inline]
pub(crate) const fn validate_owned_handoff_gate(
    source_gate: Result<(), OwnedCompilationUnitViewError>,
    ownership_compatible: bool,
) -> Result<(), OwnedCompilationUnitViewError> {
    match source_gate {
        Err(err) => Err(err),
        Ok(()) => {
            if ownership_compatible {
                Ok(())
            } else {
                Err(OwnedCompilationUnitViewError::MismatchedAnalysis)
            }
        }
    }
}
