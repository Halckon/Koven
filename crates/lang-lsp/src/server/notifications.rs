//! `workspace/didChangeWatchedFiles` 热重载处理（独立拆分以保持 `server.rs` 精简）。

use std::collections::BTreeMap;

use lsp_server::{Connection, Notification};
use lsp_types::{DidChangeWatchedFilesParams, FileChangeType, InitializeParams};

use super::{
    NotificationError, OpenDocument, ServerOptions, SessionState, publish, publish_document,
    publish_unit,
};
use crate::{unit_session::UnitSession, workspace_manifest};

fn collect_open_overlays(docs: &BTreeMap<String, OpenDocument>) -> BTreeMap<String, (i32, String)> {
    let mut overlays = BTreeMap::new();
    for (uri_str, doc) in docs {
        if let Some(text) = doc.text() {
            overlays.insert(uri_str.clone(), (doc.version(), text.to_owned()));
        }
    }
    overlays
}

fn is_workspace_reload_event(ev: &lsp_types::FileEvent, state: &SessionState) -> bool {
    let uri = ev.uri.as_str();
    if uri.ends_with("/project.toml") {
        return true;
    }
    if !matches!(ev.typ, FileChangeType::CREATED | FileChangeType::DELETED) {
        return false;
    }
    if uri.ends_with(".ko") {
        return true;
    }
    if ev.typ == FileChangeType::CREATED
        && workspace_manifest::file_uri_to_path(&ev.uri).is_some_and(|path| path.is_dir())
    {
        return true;
    }
    if ev.typ == FileChangeType::DELETED
        && let SessionState::Unit { session, .. } = state
    {
        let prefix = if uri.ends_with('/') {
            uri.to_owned()
        } else {
            format!("{uri}/")
        };
        return session.contains_uri_prefix(&prefix);
    }
    false
}

pub(super) fn handle_watched_files(
    connection: &Connection,
    notification: Notification,
    state: &mut SessionState,
    options: ServerOptions,
    initialize_params: &InitializeParams,
) -> Result<(), NotificationError> {
    let params: DidChangeWatchedFilesParams = serde_json::from_value(notification.params)?;
    let needs_full_reload = params
        .changes
        .iter()
        .any(|ev| is_workspace_reload_event(ev, state));
    if needs_full_reload {
        let discovered = match workspace_manifest::discover_source_set(initialize_params) {
            Ok(discovered) => discovered,
            Err(error @ workspace_manifest::WorkspaceManifestError::MultiProject) => {
                // The old unit has no meaning under the new graph. Withdraw its diagnostics
                // before closing the session, including separately opened fallback documents.
                let docs = match state {
                    SessionState::SingleDocument(docs) => docs,
                    SessionState::Unit { session, fallback } => {
                        for uri in session.base_uris() {
                            publish(
                                connection,
                                uri.clone(),
                                session.open_document_version(uri),
                                Vec::new(),
                            )?;
                        }
                        fallback
                    }
                };
                for (key, doc) in docs {
                    let uri = key.parse().map_err(|_| {
                        super::ServerError::Internal("invalid open document URI".to_owned())
                    })?;
                    publish(connection, uri, Some(doc.version()), Vec::new())?;
                }
                super::send_notification(
                    connection,
                    "window/showMessage",
                    serde_json::to_value(lsp_types::ShowMessageParams {
                        typ: lsp_types::MessageType::ERROR,
                        message: error.to_string(),
                    })?,
                )?;
                return Err(NotificationError::UnsupportedProjectGraph);
            }
            Err(error) => {
                let _ = super::send_log(
                    connection,
                    format!("workspace project.toml reload skipped: {error}"),
                );
                return Ok(());
            }
        };
        let Some(new_config) = discovered else {
            if let SessionState::Unit { session, fallback } = state {
                let (open_docs, closed_uris) = session.partition_uris();
                for closed in closed_uris {
                    publish(connection, closed, None, Vec::new())?;
                }
                let mut docs = std::mem::take(fallback);
                for detached in open_docs {
                    let doc =
                        OpenDocument::analyze(&detached.uri, detached.version, &detached.text)?;
                    publish_document(connection, &detached.uri, &doc, options.diagnostic_context)?;
                    docs.insert(detached.uri.as_str().to_owned(), doc);
                }
                *state = SessionState::SingleDocument(docs);
            }
            return Ok(());
        };
        match state {
            SessionState::Unit { session, fallback } => {
                let extra_overlays = collect_open_overlays(fallback);
                let outcome = session.rebuild_from_config(
                    new_config,
                    extra_overlays,
                    options.workspace_manifest,
                )?;
                let publications = outcome.session.publications()?;
                for removed in outcome.removed_closed_uris {
                    publish(connection, removed, None, Vec::new())?;
                }
                for p in &publications {
                    fallback.remove(p.uri.as_str());
                }
                publish_unit(connection, &publications)?;
                for detached in outcome.detached_open_docs {
                    let doc =
                        OpenDocument::analyze(&detached.uri, detached.version, &detached.text)?;
                    publish_document(connection, &detached.uri, &doc, options.diagnostic_context)?;
                    fallback.insert(detached.uri.as_str().to_owned(), doc);
                }
                **session = outcome.session;
            }
            SessionState::SingleDocument(docs) => {
                let initial_overlays = collect_open_overlays(docs);
                let rebuilt = UnitSession::new_with_overlays(
                    new_config,
                    initial_overlays,
                    options.diagnostic_context,
                    options.workspace_manifest,
                )?;
                let publications = rebuilt.publications()?;
                publish_unit(connection, &publications)?;
                let mut fallback = std::mem::take(docs);
                for p in &publications {
                    fallback.remove(p.uri.as_str());
                }
                *state = SessionState::Unit {
                    session: Box::new(rebuilt),
                    fallback,
                };
            }
        }
        return Ok(());
    }
    if let SessionState::Unit { session, .. } = state {
        let mut closed_updates = Vec::new();
        for ev in params.changes {
            if session.contains_uri(&ev.uri)
                && let Some(path) = workspace_manifest::file_uri_to_path(&ev.uri)
                && let Ok(disk_text) = std::fs::read_to_string(&path)
            {
                if session.open_document_version(&ev.uri).is_some() {
                    session.refresh_open_base_text(&ev.uri, disk_text);
                } else {
                    closed_updates.push((ev.uri, disk_text));
                }
            }
        }
        if !closed_updates.is_empty()
            && let Some(update) = session.prepare_base_refresh_batch(closed_updates)?
        {
            publish_unit(connection, update.publications())?;
            session.commit(update);
        }
    }
    Ok(())
}
