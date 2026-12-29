//! 文档同步通知：先推进客户端文本，再分析、发布并提交快照。

use std::collections::BTreeMap;

use lsp_server::{Connection, Notification};
use lsp_types::{
    DidChangeTextDocumentParams, DidCloseTextDocumentParams, DidOpenTextDocumentParams,
    DidSaveTextDocumentParams, TextDocumentContentChangeEvent, Uri,
    notification::{
        DidChangeTextDocument, DidCloseTextDocument, DidOpenTextDocument, DidSaveTextDocument,
        Notification as LspNotification,
    },
};

use super::{NotificationError, OpenDocument, publish, publish_document, publish_unit};
use crate::{open_text::OpenText, unit_session::UnitSession, workspace_manifest};

/// 非增量模式只接受恰好一个全文变更。
fn check_full_change(changes: &[TextDocumentContentChangeEvent]) -> Result<(), NotificationError> {
    let first = changes.first();
    if crate::server_kernel::is_valid_single_full_change(
        changes.len(),
        first.is_some_and(|change| change.range.is_some()),
        first.is_some_and(|change| change.range_length.is_some()),
    ) {
        Ok(())
    } else {
        Err(NotificationError::ExpectedSingleFullChange)
    }
}

#[cfg(test)]
pub(super) fn handle_single_document_notification(
    connection: &Connection,
    notification: Notification,
    documents: &mut BTreeMap<String, OpenDocument>,
) -> Result<(), NotificationError> {
    handle_single_document_notification_with_options(
        connection,
        notification,
        documents,
        false,
        false,
    )
}

pub(super) fn handle_single_document_notification_with_options(
    connection: &Connection,
    notification: Notification,
    documents: &mut BTreeMap<String, OpenDocument>,
    enrich_diagnostics: bool,
    allow_incremental: bool,
) -> Result<(), NotificationError> {
    match notification.method.as_str() {
        DidOpenTextDocument::METHOD => {
            let params: DidOpenTextDocumentParams = serde_json::from_value(notification.params)?;
            let document = params.text_document;
            if allow_incremental && documents.contains_key(document.uri.as_str()) {
                return Ok(());
            }
            let open = OpenText::new(document.version, document.text);
            update_document(
                connection,
                &document.uri,
                open,
                documents,
                enrich_diagnostics,
            )?;
        }
        DidChangeTextDocument::METHOD => {
            let params: DidChangeTextDocumentParams = serde_json::from_value(notification.params)?;
            let document = params.text_document;
            let Some(existing) = documents.get(document.uri.as_str()) else {
                return Ok(());
            };
            // 脱离所选成员的文档仍可能重新加入，不能让旧编辑覆盖较新版本。
            if allow_incremental
                && crate::unit_session_kernel::check_overlay_change(
                    Some(existing.version()),
                    document.version,
                )
                .is_err()
            {
                return Ok(());
            }
            if !allow_incremental {
                check_full_change(&params.content_changes)?;
            }
            let mut open = existing.open_text().clone();
            open.apply(document.version, &params.content_changes);
            update_document(
                connection,
                &document.uri,
                open,
                documents,
                enrich_diagnostics,
            )?;
        }
        DidCloseTextDocument::METHOD => {
            let params: DidCloseTextDocumentParams = serde_json::from_value(notification.params)?;
            documents.remove(params.text_document.uri.as_str());
            publish(connection, params.text_document.uri, None, Vec::new())?;
        }
        _ => {}
    }
    Ok(())
}

/// 分析并发布一份文档。分析失败仍提交新文本，旧快照标记为过期；只有发送失败不提交任何状态。
fn update_document(
    connection: &Connection,
    uri: &Uri,
    open: OpenText,
    documents: &mut BTreeMap<String, OpenDocument>,
    enrich_diagnostics: bool,
) -> Result<(), NotificationError> {
    let analyzed = OpenDocument::analyze(uri, open.clone())
        .map_err(NotificationError::from)
        .and_then(|document| {
            publish_document(connection, uri, &document, enrich_diagnostics)?;
            Ok(document)
        });
    match analyzed {
        Ok(document) => {
            documents.insert(uri.as_str().to_owned(), document);
            Ok(())
        }
        Err(error @ NotificationError::Server(_)) => Err(error),
        Err(error) => {
            let previous = documents.remove(uri.as_str());
            let document = OpenDocument::outdated(uri, open, previous)?;
            documents.insert(uri.as_str().to_owned(), document);
            Err(error)
        }
    }
}

#[cfg(test)]
pub(super) fn handle_unit_notification(
    connection: &Connection,
    notification: Notification,
    session: &mut UnitSession,
) -> Result<(), NotificationError> {
    handle_unit_notification_with_options(connection, notification, session, false)
}

pub(super) fn handle_unit_notification_with_options(
    connection: &Connection,
    notification: Notification,
    session: &mut UnitSession,
    allow_incremental: bool,
) -> Result<(), NotificationError> {
    let update = match notification.method.as_str() {
        DidOpenTextDocument::METHOD => {
            let params: DidOpenTextDocumentParams = serde_json::from_value(notification.params)?;
            let document = params.text_document;
            session.open_text(&document.uri, document.version, document.text)?
        }
        DidChangeTextDocument::METHOD => {
            let params: DidChangeTextDocumentParams = serde_json::from_value(notification.params)?;
            if !allow_incremental {
                check_full_change(&params.content_changes)?;
            }
            let document = params.text_document;
            session.change_text(&document.uri, document.version, &params.content_changes)?
        }
        DidSaveTextDocument::METHOD => {
            let params: DidSaveTextDocumentParams = serde_json::from_value(notification.params)?;
            let uri = params.text_document.uri;
            let saved_text = params
                .text
                .or_else(|| session.overlay_text(&uri).map(str::to_owned))
                .or_else(|| {
                    workspace_manifest::file_uri_to_path(&uri)
                        .and_then(|p| std::fs::read_to_string(p).ok())
                });
            let Some(update) = saved_text.and_then(|text| session.base_text(vec![(uri, text)]))
            else {
                return Ok(());
            };
            update
        }
        DidCloseTextDocument::METHOD => {
            let params: DidCloseTextDocumentParams = serde_json::from_value(notification.params)?;
            session.close_text(&params.text_document.uri)?
        }
        _ => return Ok(()),
    };
    // 增量变更以上一版文本为基准，文本必须先于分析提交。
    // 全量同步的下一次变更自带全文，按 ADR-0021 在失败时保留 last-good overlay。
    if allow_incremental {
        session.stage(&update);
    }
    let update = session.analyze(update)?;
    if let Some(cleared) = update.cleared_uri() {
        publish(connection, cleared.clone(), None, Vec::new())?;
    }
    publish_unit(connection, update.publications())?;
    session.commit(update);
    Ok(())
}
