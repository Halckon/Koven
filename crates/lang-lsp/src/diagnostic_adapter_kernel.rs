//! F6 Slice 68 共享纯内核：`lang-lsp/diagnostic_adapter` 的严重度双射映射、源码片段准入与关联标签路由。
//!
//! 生产代码与 Kani harness 直接共享本模块的纯函数；零堆分配，严格保持原有控制流与边界。

use lang_frontend::diagnostic::Severity;
use lsp_types::DiagnosticSeverity;

/// 关联诊断标签的目标路由决策。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RelatedLabelRoute {
    /// 目标源码在工作区 URI 映射中，发布为标准 `DiagnosticRelatedInformation`。
    RelatedLocation,
    /// 目标源码属于内嵌标准库源，降级附加为诊断 `note:` 文本。
    FallbackNote,
    /// 目标源码既不在工作区映射也不属于内嵌源，返回 `UnknownSource` 错误。
    UnknownSource,
}

/// 前端诊断严重度到 LSP `DiagnosticSeverity` 的纯双射映射。
#[inline]
pub(crate) const fn map_severity(severity: Severity) -> DiagnosticSeverity {
    match severity {
        Severity::Error => DiagnosticSeverity::ERROR,
        Severity::Warning => DiagnosticSeverity::WARNING,
    }
}

/// 校验裁剪后的源码片段是否满足附加到诊断首行的长度与单行门控（`1..=60` 且不含换行）。
#[inline]
pub(crate) const fn snippet_eligible(trimmed_len: usize, has_newline: bool) -> bool {
    trimmed_len > 0 && trimmed_len <= 60 && !has_newline
}

/// 判定关联诊断标签的三路路由：`has_uri` 优先于 `is_embedded`。
#[inline]
pub(crate) const fn classify_related_label_route(
    has_uri: bool,
    is_embedded: bool,
) -> RelatedLabelRoute {
    if has_uri {
        RelatedLabelRoute::RelatedLocation
    } else if is_embedded {
        RelatedLabelRoute::FallbackNote
    } else {
        RelatedLabelRoute::UnknownSource
    }
}
