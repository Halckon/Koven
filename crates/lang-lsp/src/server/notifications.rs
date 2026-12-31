//! 磁盘工作区的成员选择、文件监听与热重载。

use std::collections::BTreeMap;

use lsp_server::{Connection, Notification};
use lsp_types::{
    DidChangeWatchedFilesParams, FileChangeType, InitializeParams, Uri,
    notification::{DidChangeConfiguration, DidChangeWatchedFiles, Notification as _},
};
use serde_json::Value;

use super::{
    NotificationError, OpenDocument, ServerOptions, SessionState, publish, publish_document,
    publish_unit,
};
use crate::{
    open_text::OpenText,
    unit_session::UnitSession,
    workspace_manifest::{self, WorkspaceManifestError},
};

/// 磁盘工作区的成员选择与尚未完成的重载。
pub(super) struct WorkspaceSelection {
    pub(super) member: Value,
    /// 磁盘已变化，但新配置因分析失败未能提交；文本恢复或相关变更后重试。
    reload_pending: bool,
    /// 当前通知已尝试过完整重载，避免在同一次通知尾部再次重试。
    attempted_in_notification: bool,
}

impl WorkspaceSelection {
    pub(super) fn new(member: Value) -> Self {
        Self {
            member,
            reload_pending: false,
            attempted_in_notification: false,
        }
    }

    /// 启动时的首次分析失败，等同于一次未完成的重载。
    pub(super) fn mark_reload_pending(&mut self) {
        self.reload_pending = true;
    }
}

fn collect_open_overlays(docs: &BTreeMap<String, OpenDocument>) -> BTreeMap<String, OpenText> {
    docs.iter()
        .map(|(uri, doc)| (uri.clone(), doc.open_text().clone()))
        .collect()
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
        return session.contains_directory(&ev.uri);
    }
    false
}

pub(super) fn discover(
    params: &InitializeParams,
    member: &Value,
) -> Result<Option<crate::source_set::SourceSetConfig>, WorkspaceManifestError> {
    let name = match member {
        Value::Null => None,
        Value::String(name) if !name.trim().is_empty() => Some(name.as_str()),
        _ => {
            return Err(WorkspaceManifestError::MultiProject(
                "koven.member must be a non-empty string or null".to_owned(),
            ));
        }
    };
    workspace_manifest::discover_source_set(params, name)
}

pub(super) fn report_discovery_error(
    connection: &Connection,
    error: WorkspaceManifestError,
) -> Result<(), super::ServerError> {
    match error {
        WorkspaceManifestError::Invalid(message) => super::send_log(
            connection,
            format!("workspace project.toml discovery skipped: {message}"),
        ),
        error => show_error(connection, error.to_string()),
    }
}

pub(super) fn show_error(
    connection: &Connection,
    message: String,
) -> Result<(), super::ServerError> {
    super::send_notification(
        connection,
        "window/showMessage",
        serde_json::to_value(lsp_types::ShowMessageParams {
            typ: lsp_types::MessageType::ERROR,
            message,
        })?,
    )
}

pub(super) fn handle_workspace(
    connection: &Connection,
    notification: Notification,
    state: &mut SessionState,
    options: ServerOptions,
    initialize_params: &InitializeParams,
    selection: &mut WorkspaceSelection,
) -> Result<(), NotificationError> {
    if notification.method == DidChangeConfiguration::METHOD {
        let Some(candidate) = notification.params.pointer("/settings/koven/member") else {
            return Ok(());
        };
        // 仅在新成员的分析快照就绪后提交选择，失败后文件事件继续使用原成员。
        match reload(
            connection,
            state,
            options,
            initialize_params,
            candidate,
            false,
        ) {
            Ok(_) => *selection = WorkspaceSelection::new(candidate.clone()),
            Err(error) => show_error(connection, error.to_string())?,
        }
        return Ok(());
    }
    let params: DidChangeWatchedFilesParams = serde_json::from_value(notification.params)?;
    let needs_full_reload = params
        .changes
        .iter()
        .any(|ev| is_workspace_reload_event(ev, state));
    if needs_full_reload {
        selection.attempted_in_notification = true;
        match reload_selected(connection, state, options, initialize_params, selection) {
            Ok(()) => return Ok(()),
            // 新配置未生效，同批的普通文件变更仍须进入现有会话。
            Err(error) => report_reload_error(connection, state, error)?,
        }
    }
    if let SessionState::Unit { session, .. } = state {
        let mut closed_updates = Vec::new();
        for ev in params.changes {
            if let Some(uri) = session.source_uri(&ev.uri)
                && let Some(path) = workspace_manifest::file_uri_to_path(&ev.uri)
                && let Ok(disk_text) = std::fs::read_to_string(&path)
            {
                if session.open_document_version(&uri).is_some() {
                    session.refresh_open_base_text(&uri, disk_text);
                } else {
                    closed_updates.push((uri, disk_text));
                }
            }
        }
        if !closed_updates.is_empty()
            && let Some(update) = session.base_text(closed_updates)
        {
            // 先记录磁盘文本：此时若有打开文档使分析失败，这批外部变更也不能丢。
            session.stage(&update);
            let update = session.analyze(update)?;
            publish_unit(connection, update.publications())?;
            session.commit(update);
        }
    }
    Ok(())
}

/// 补做此前因分析失败而未完成的重载；磁盘内容重新读取，因此不需要保留原事件。
/// 仍然失败时保持待重载且不重复提示，用户在首次失败时已经看到原因。
pub(super) fn retry_reload(
    connection: &Connection,
    method: &str,
    state: &mut SessionState,
    options: ServerOptions,
    initialize_params: &InitializeParams,
    selection: &mut WorkspaceSelection,
) -> Result<(), super::ServerError> {
    let already_attempted = std::mem::take(&mut selection.attempted_in_notification);
    if !selection.reload_pending
        || already_attempted
        || state.has_out_of_sync_unit_doc()
        || !(method.starts_with("textDocument/did") || method == DidChangeWatchedFiles::METHOD)
    {
        return Ok(());
    }
    match reload_selected(connection, state, options, initialize_params, selection) {
        Err(error) if !selection.reload_pending => report_reload_error(connection, state, error),
        _ => Ok(()),
    }
}

/// 以当前成员重载，并记录是否还需重试。发现阶段的错误只能由磁盘变化修复，届时会有新事件。
fn reload_selected(
    connection: &Connection,
    state: &mut SessionState,
    options: ServerOptions,
    initialize_params: &InitializeParams,
    selection: &mut WorkspaceSelection,
) -> Result<(), NotificationError> {
    let result = reload(
        connection,
        state,
        options,
        initialize_params,
        &selection.member,
        true,
    );
    selection.reload_pending = match &result {
        Ok(false) => true,
        Ok(true) => false,
        Err(error) => !matches!(error, NotificationError::Discovery(_)),
    };
    result.map(|_| ())
}

fn report_reload_error(
    connection: &Connection,
    state: &SessionState,
    error: NotificationError,
) -> Result<(), super::ServerError> {
    match error {
        NotificationError::Discovery(error) if !matches!(state, SessionState::Unit { session, .. } if session.is_graph()) => {
            report_discovery_error(connection, error)
        }
        error => show_error(connection, error.to_string()),
    }
}

/// 先分析所有脱离成员的打开文档，任何一份失败都保留原会话及其 overlay。
fn prepare_detached(
    detached: Vec<crate::unit_session::DetachedOpenDoc>,
) -> Result<Vec<(Uri, OpenDocument)>, NotificationError> {
    detached
        .into_iter()
        .map(|doc| {
            let analysis = OpenDocument::analyze(&doc.uri, doc.open)?;
            Ok((doc.uri, analysis))
        })
        .collect()
}

fn reload(
    connection: &Connection,
    state: &mut SessionState,
    options: ServerOptions,
    initialize_params: &InitializeParams,
    member: &Value,
    defer_if_out_of_sync: bool,
) -> Result<bool, NotificationError> {
    let discovered = discover(initialize_params, member).map_err(NotificationError::Discovery)?;
    let Some(mut new_config) = discovered else {
        if let SessionState::Unit { session, fallback } = state {
            let (open_docs, closed_uris) = session.partition_uris();
            let detached = prepare_detached(open_docs)?;
            for closed in closed_uris {
                publish(connection, closed, None, Vec::new())?;
            }
            for (uri, doc) in &detached {
                publish_document(connection, uri, doc, options.diagnostic_context)?;
            }
            fallback.extend(
                detached
                    .into_iter()
                    .map(|(uri, doc)| (uri.as_str().to_owned(), doc)),
            );
            *state = SessionState::SingleDocument(std::mem::take(fallback));
        }
        return Ok(true);
    };
    // 重新发现得到的是默认拼写，打开的文档继续使用客户端的 URI。
    for uri in state.open_uris() {
        new_config.adopt_uri(&uri);
    }
    if defer_if_out_of_sync && state.has_out_of_sync_open_doc_in(&new_config) {
        return Ok(false);
    }
    match state {
        SessionState::Unit { session, fallback } => {
            let extra_overlays = collect_open_overlays(fallback);
            let outcome = session.rebuild_from_config(
                new_config,
                extra_overlays,
                options.workspace_manifest,
            )?;
            let publications = outcome.session.publications()?;
            let detached = prepare_detached(outcome.detached_open_docs)?;
            for removed in outcome.removed_closed_uris {
                publish(connection, removed, None, Vec::new())?;
            }
            publish_unit(connection, &publications)?;
            for (uri, doc) in &detached {
                publish_document(connection, uri, doc, options.diagnostic_context)?;
            }
            for p in &publications {
                fallback.remove(p.uri.as_str());
            }
            fallback.extend(
                detached
                    .into_iter()
                    .map(|(uri, doc)| (uri.as_str().to_owned(), doc)),
            );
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
    Ok(true)
}
