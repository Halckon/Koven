//! P4 / LSP 3.17 扩展请求分发：`textDocument/diagnostic`（Pull Diagnostics）等。

use std::collections::BTreeMap;

use lsp_types::{
    Diagnostic, DocumentDiagnosticParams, DocumentDiagnosticReport, DocumentDiagnosticReportResult,
    FullDocumentDiagnosticReport, RelatedFullDocumentDiagnosticReport,
    RelatedUnchangedDocumentDiagnosticReport, UnchangedDocumentDiagnosticReport, Uri,
    WorkspaceDiagnosticParams, WorkspaceDiagnosticReport, WorkspaceDiagnosticReportResult,
    WorkspaceDocumentDiagnosticReport, WorkspaceFullDocumentDiagnosticReport,
    WorkspaceUnchangedDocumentDiagnosticReport,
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

/// 处理 `workspace/diagnostic`（SPEC-0392 §920）：返回工作区/打开文档的增量 `Full` / `Unchanged` 诊断报告。
pub(super) fn workspace_diagnostic_response(
    params: serde_json::Value,
    state: &SessionState,
    enrich_diagnostics: bool,
) -> Result<WorkspaceDiagnosticReportResult, RequestError> {
    let params: WorkspaceDiagnosticParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let previous_by_uri: BTreeMap<String, String> = params
        .previous_result_ids
        .into_iter()
        .map(|entry| (entry.uri.as_str().to_owned(), entry.value))
        .collect();

    let mut entries: Vec<(Uri, Option<i64>, Vec<Diagnostic>)> = Vec::new();
    match state {
        SessionState::Unit { session, fallback } => {
            let publications = session
                .publications()
                .map_err(|err| RequestError::Internal(err.to_string()))?;
            let mut seen = std::collections::BTreeSet::new();
            for pub_entry in publications {
                seen.insert(pub_entry.uri.as_str().to_owned());
                entries.push((
                    pub_entry.uri,
                    pub_entry.version.map(i64::from),
                    pub_entry.diagnostics,
                ));
            }
            for (uri_str, doc) in fallback {
                if seen.contains(uri_str) {
                    continue;
                }
                if let Ok(uri) = uri_str.parse::<Uri>() {
                    let diags = single_doc_diagnostics(&uri, doc, enrich_diagnostics)?;
                    entries.push((uri, Some(i64::from(doc.version())), diags));
                }
            }
        }
        SessionState::SingleDocument(documents) => {
            for (uri_str, doc) in documents {
                if let Ok(uri) = uri_str.parse::<Uri>() {
                    let diags = single_doc_diagnostics(&uri, doc, enrich_diagnostics)?;
                    entries.push((uri, Some(i64::from(doc.version())), diags));
                }
            }
        }
    }

    let items = entries
        .into_iter()
        .map(|(uri, version, diags)| {
            let result_id = diagnostic_fingerprint(&diags);
            if previous_by_uri.get(uri.as_str()).map(String::as_str) == Some(result_id.as_str()) {
                WorkspaceDocumentDiagnosticReport::Unchanged(
                    WorkspaceUnchangedDocumentDiagnosticReport {
                        uri,
                        version,
                        unchanged_document_diagnostic_report: UnchangedDocumentDiagnosticReport {
                            result_id,
                        },
                    },
                )
            } else {
                WorkspaceDocumentDiagnosticReport::Full(WorkspaceFullDocumentDiagnosticReport {
                    uri,
                    version,
                    full_document_diagnostic_report: FullDocumentDiagnosticReport {
                        result_id: Some(result_id),
                        items: diags,
                    },
                })
            }
        })
        .collect();

    Ok(WorkspaceDiagnosticReportResult::Report(
        WorkspaceDiagnosticReport { items },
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

/// 处理 `inlayHint/resolve`（SPEC-0392 §914）：升级为带类型定义跳转链接的 `LabelParts` 并附加类型文档 `tooltip`。
pub(super) fn inlay_hint_resolve_response(
    params: serde_json::Value,
    state: &SessionState,
) -> Result<lsp_types::InlayHint, RequestError> {
    let hint: lsp_types::InlayHint = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let Some(uri_str) = hint
        .data
        .as_ref()
        .and_then(|d| d.get("uri"))
        .and_then(serde_json::Value::as_str)
    else {
        return Ok(hint);
    };
    let Ok(uri) = uri_str.parse::<Uri>() else {
        return Ok(hint);
    };

    match state {
        SessionState::Unit { session, fallback } => {
            if let Some((snap, su, sid)) = session.query_context(&uri) {
                Ok(crate::ide_features::inlay_hint_resolve::resolve_inlay_hint(
                    hint,
                    snap,
                    su,
                    sid,
                    &|target_su| session.uri_for_source_unit(target_su),
                ))
            } else if let Some(doc) = fallback.get(uri.as_str()) {
                Ok(resolve_single_doc_inlay_hint(hint, doc, &uri))
            } else {
                Ok(hint)
            }
        }
        SessionState::SingleDocument(documents) => {
            let Some(doc) = documents.get(uri.as_str()) else {
                return Ok(hint);
            };
            Ok(resolve_single_doc_inlay_hint(hint, doc, &uri))
        }
    }
}

fn resolve_single_doc_inlay_hint(
    hint: lsp_types::InlayHint,
    doc: &OpenDocument,
    uri: &Uri,
) -> lsp_types::InlayHint {
    let Some(source_unit) = doc
        .analysis
        .name_snapshot()
        .names()
        .index()
        .source_units()
        .iter()
        .find(|s| s.source_id() == doc.source_id)
        .map(|s| s.id())
    else {
        return hint;
    };
    crate::ide_features::inlay_hint_resolve::resolve_inlay_hint(
        hint,
        &doc.analysis,
        source_unit,
        doc.source_id,
        &|target_su| (target_su == source_unit).then(|| uri.clone()),
    )
}

/// 处理 `completionItem/resolve`（SPEC-0392 §917）：补全完整声明头、包路径与 KDoc 文档。
pub(super) fn completion_item_resolve_response(
    params: serde_json::Value,
    state: &SessionState,
) -> Result<lsp_types::CompletionItem, RequestError> {
    let item: lsp_types::CompletionItem = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let Some(uri_str) = item
        .data
        .as_ref()
        .and_then(|d| d.get("uri"))
        .and_then(serde_json::Value::as_str)
    else {
        return Ok(item);
    };
    let Ok(uri) = uri_str.parse::<Uri>() else {
        return Ok(item);
    };
    match state {
        SessionState::Unit { session, fallback } => {
            if let Some((snap, _, _)) = session.query_context(&uri) {
                Ok(crate::completion::resolve::resolve_completion_item(
                    item, snap,
                ))
            } else if let Some(doc) = fallback.get(uri.as_str()) {
                Ok(crate::completion::resolve::resolve_completion_item(
                    item,
                    &doc.analysis,
                ))
            } else {
                Ok(item)
            }
        }
        SessionState::SingleDocument(documents) => {
            let Some(doc) = documents.get(uri.as_str()) else {
                return Ok(item);
            };
            Ok(crate::completion::resolve::resolve_completion_item(
                item,
                &doc.analysis,
            ))
        }
    }
}
