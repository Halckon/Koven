use lang_frontend::diagnostic::Severity;
use lsp_types::DiagnosticSeverity;

use super::diagnostic_adapter_kernel::{
    RelatedLabelRoute, classify_related_label_route, map_severity, snippet_eligible,
};

#[test]
fn diagnostic_adapter_kernel_covers_severity_snippet_and_label_routes() {
    assert_eq!(map_severity(Severity::Error), DiagnosticSeverity::ERROR);
    assert_eq!(map_severity(Severity::Warning), DiagnosticSeverity::WARNING);
    assert!(snippet_eligible(1, false));
    assert!(snippet_eligible(60, false));
    assert!(!snippet_eligible(0, false));
    assert!(!snippet_eligible(61, false));
    assert!(!snippet_eligible(10, true));
    assert_eq!(
        classify_related_label_route(true, true),
        RelatedLabelRoute::RelatedLocation
    );
    assert_eq!(
        classify_related_label_route(false, true),
        RelatedLabelRoute::FallbackNote
    );
    assert_eq!(
        classify_related_label_route(false, false),
        RelatedLabelRoute::UnknownSource
    );
}
