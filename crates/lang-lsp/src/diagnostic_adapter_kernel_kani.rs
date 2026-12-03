//! Kani 有界模型检验 harness：验证 `diagnostic_adapter_kernel` 的严重度映射、片段门控与标签路由。

use lang_frontend::diagnostic::Severity;
use lsp_types::DiagnosticSeverity;

use super::diagnostic_adapter_kernel::{
    RelatedLabelRoute, classify_related_label_route, map_severity, snippet_eligible,
};

#[kani::proof]
fn verify_lsp_diagnostic_map_severity_bijection() {
    let is_error: bool = kani::any();
    let sev = if is_error {
        Severity::Error
    } else {
        Severity::Warning
    };
    let mapped = map_severity(sev);
    #[deny(unreachable_patterns)]
    match sev {
        Severity::Error => assert_eq!(mapped, DiagnosticSeverity::ERROR),
        Severity::Warning => assert_eq!(mapped, DiagnosticSeverity::WARNING),
    }
}

#[kani::proof]
fn verify_lsp_diagnostic_snippet_eligible_full_usize() {
    let len: usize = kani::any();
    let has_newline: bool = kani::any();
    let ok = snippet_eligible(len, has_newline);
    assert_eq!(ok, len >= 1 && len <= 60 && !has_newline);
    if has_newline || len == 0 || len > 60 {
        assert!(!ok);
    }
}

#[kani::proof]
fn verify_lsp_diagnostic_related_label_route_exhaustive() {
    let has_uri: bool = kani::any();
    let is_embedded: bool = kani::any();
    let route = classify_related_label_route(has_uri, is_embedded);
    if has_uri {
        assert_eq!(route, RelatedLabelRoute::RelatedLocation);
    } else if is_embedded {
        assert_eq!(route, RelatedLabelRoute::FallbackNote);
    } else {
        assert_eq!(route, RelatedLabelRoute::UnknownSource);
    }
}
