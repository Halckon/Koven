//! P4 / LSP 3.17 扩展请求分发：`textDocument/diagnostic`（Pull Diagnostics）等。

use lsp_types::{
    Diagnostic, DocumentDiagnosticParams, DocumentDiagnosticReport, DocumentDiagnosticReportResult,
    FullDocumentDiagnosticReport, RelatedFullDocumentDiagnosticReport,
    RelatedUnchangedDocumentDiagnosticReport, UnchangedDocumentDiagnosticReport, Uri,
};

use super::{OpenDocument, RequestError, SessionState};
use crate::diagnostic_adapter::convert_unit_diagnostics_with_context;

/// 处理 `textDocument/diagnostic`（LSP 3.17 Pull Diagnostics），支持基于确定性指纹的 `Full` / `Unchanged` 增量响应。
pub(super) fn document_diagnostic_response(
    params: serde_json::Value,
    state: &SessionState,
    enrich_diagnostics: bool,
) -> Result<DocumentDiagnosticReportResult, RequestError> {
    let params: DocumentDiagnosticParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let uri = &params.text_document.uri;
    let items = diagnostics_for_uri(state, uri, enrich_diagnostics)?;
    let result_id = diagnostic_fingerprint(&items);

    if params.previous_result_id.as_deref() == Some(result_id.as_str()) {
        return Ok(DocumentDiagnosticReportResult::Report(
            DocumentDiagnosticReport::Unchanged(RelatedUnchangedDocumentDiagnosticReport {
                related_documents: None,
                unchanged_document_diagnostic_report: UnchangedDocumentDiagnosticReport {
                    result_id,
                },
            }),
        ));
    }

    Ok(DocumentDiagnosticReportResult::Report(
        DocumentDiagnosticReport::Full(RelatedFullDocumentDiagnosticReport {
            related_documents: None,
            full_document_diagnostic_report: FullDocumentDiagnosticReport {
                result_id: Some(result_id),
                items,
            },
        }),
    ))
}

fn diagnostics_for_uri(
    state: &SessionState,
    uri: &Uri,
    enrich_diagnostics: bool,
) -> Result<Vec<Diagnostic>, RequestError> {
    match state {
        SessionState::Unit { session, fallback } => {
            if session.contains_uri(uri) {
                let publications = session
                    .publications()
                    .map_err(|err| RequestError::Internal(err.to_string()))?;
                Ok(publications
                    .into_iter()
                    .find(|pub_entry| &pub_entry.uri == uri)
                    .map(|pub_entry| pub_entry.diagnostics)
                    .unwrap_or_default())
            } else if let Some(doc) = fallback.get(uri.as_str()) {
                single_doc_diagnostics(uri, doc, enrich_diagnostics)
            } else {
                Ok(Vec::new())
            }
        }
        SessionState::SingleDocument(documents) => {
            let Some(doc) = documents.get(uri.as_str()) else {
                return Ok(Vec::new());
            };
            single_doc_diagnostics(uri, doc, enrich_diagnostics)
        }
    }
}

fn single_doc_diagnostics(
    uri: &Uri,
    doc: &OpenDocument,
    enrich_diagnostics: bool,
) -> Result<Vec<Diagnostic>, RequestError> {
    let list = convert_unit_diagnostics_with_context(
        doc.analysis.name_snapshot().sources(),
        &[(doc.source_id, uri.clone())],
        doc.analysis.diagnostics(),
        enrich_diagnostics,
        doc.analysis
            .name_snapshot()
            .names()
            .builtin_display_source(),
    )
    .map_err(|err| RequestError::Internal(err.to_string()))?;
    Ok(list.into_iter().next().unwrap_or_default())
}

fn diagnostic_fingerprint(items: &[Diagnostic]) -> String {
    let serialized = serde_json::to_string(items).unwrap_or_default();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in serialized.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("koven-diag-{hash:016x}")
}
