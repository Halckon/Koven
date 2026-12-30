//! LSP lifecycle、打开文档状态与诊断发布。

mod capabilities;
mod documents;
mod ide_p3_requests;
mod ide_p4_requests;
mod ide_requests;
mod notifications;
mod text_sync;

use std::{collections::BTreeMap, error::Error, fmt};

use lsp_server::{Connection, ErrorCode, Message, Notification, Request, Response};
use lsp_types::{
    GotoDefinitionParams, GotoDefinitionResponse, InitializeParams, InitializeResult, Location,
    LogMessageParams, MessageType, PublishDiagnosticsParams, ServerInfo, Uri,
    notification::{
        DidChangeConfiguration, DidChangeWatchedFiles, DidCloseTextDocument, DidOpenTextDocument,
        DidSaveTextDocument, Exit, LogMessage, Notification as LspNotification, PublishDiagnostics,
    },
    request::{
        Completion, DocumentDiagnosticRequest, DocumentSymbolRequest, Formatting, GotoDefinition,
        HoverRequest, InlayHintRequest, InlayHintResolveRequest, PrepareRenameRequest, References,
        Rename, Request as LspRequest, ResolveCompletionItem, SignatureHelpRequest,
        WorkspaceDiagnosticRequest, WorkspaceSymbolRequest,
    },
};

use crate::{
    analysis::AnalysisError,
    diagnostic_adapter::{DiagnosticMappingError, convert_unit_diagnostics_with_context},
    position_adapter::{PositionMappingError, byte_offset, span_range},
    semantic_tokens::SemanticTokenCache,
    source_set::SourceSetConfig,
    unit_session::{UnitDefinitionQueryError, UnitPublication, UnitSession, UnitSessionError},
    workspace_manifest,
};

#[cfg(test)]
use self::text_sync::{handle_single_document_notification, handle_unit_notification};
use self::{
    documents::{OpenDocument, SessionState},
    notifications::WorkspaceSelection,
    text_sync::{
        handle_single_document_notification_with_options, handle_unit_notification_with_options,
    },
};

/// `lang-lsp` 运行选项；默认全关闭以精确保留 ADR-0021 既有行为。
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ServerOptions {
    pub(crate) workspace_manifest: bool,
    pub(crate) diagnostic_context: bool,
}

/// 运行一个已建立 transport 的 Koven LSP 会话（默认选项）。
#[allow(dead_code)]
pub(crate) fn run(connection: Connection) -> Result<(), ServerError> {
    run_with_options(connection, ServerOptions::default())
}

/// 以显式选项运行 Koven LSP 会话。
pub(crate) fn run_with_options(
    connection: Connection,
    options: ServerOptions,
) -> Result<(), ServerError> {
    let (initialize_id, initialize_params) = connection.initialize_start()?;
    let initialize_params: InitializeParams = match serde_json::from_value(initialize_params) {
        Ok(params) => params,
        Err(error) => {
            send_response(
                &connection,
                Response::new_err(
                    initialize_id,
                    ErrorCode::InvalidParams as i32,
                    format!("invalid initialize params: {error}"),
                ),
            )?;
            return Ok(());
        }
    };
    let supports_document_changes = initialize_params
        .capabilities
        .workspace
        .as_ref()
        .and_then(|w| w.workspace_edit.as_ref())
        .and_then(|e| e.document_changes)
        .unwrap_or(false);
    let hierarchical_document_symbols = initialize_params
        .capabilities
        .text_document
        .as_ref()
        .and_then(|t| t.document_symbol.as_ref())
        .and_then(|d| d.hierarchical_document_symbol_support)
        .unwrap_or(false);
    let supports_code_action_literals = initialize_params
        .capabilities
        .text_document
        .as_ref()
        .and_then(|t| t.code_action.as_ref())
        .and_then(|ca| ca.code_action_literal_support.as_ref())
        .is_some();
    let snippet_support = initialize_params
        .capabilities
        .text_document
        .as_ref()
        .and_then(|t| t.completion.as_ref())
        .and_then(|c| c.completion_item.as_ref())
        .and_then(|item| item.snippet_support)
        .unwrap_or(false);
    let mut token_cache = SemanticTokenCache::default();
    let source_set = match SourceSetConfig::from_initialization_options(
        initialize_params.initialization_options.as_ref(),
    ) {
        Ok(source_set) => source_set,
        Err(error) => {
            send_response(
                &connection,
                Response::new_err(
                    initialize_id,
                    ErrorCode::InvalidParams as i32,
                    error.to_string(),
                ),
            )?;
            return Ok(());
        }
    };
    let explicit_source_set = source_set.is_some();
    let member = initialize_params
        .initialization_options
        .as_ref()
        .and_then(|value| value.pointer("/koven/member"))
        .cloned()
        .unwrap_or_default();
    let (source_set, discovery_error) = if options.workspace_manifest && !explicit_source_set {
        match notifications::discover(&initialize_params, &member) {
            Ok(config) => (config, None),
            Err(error) => (None, Some(error)),
        }
    } else {
        (source_set, None)
    };
    let mut selection = WorkspaceSelection::new(member);
    let mut startup_error = None;
    let (mut state, initial_publications) = match source_set {
        Some(config) => {
            // 显式源集由客户端提供全部输入，分析失败仍按协议错误拒绝；磁盘项目降级启动。
            let fallback_config = (!explicit_source_set).then(|| config.clone());
            let started = UnitSession::new_with_options(
                config,
                options.diagnostic_context,
                options.workspace_manifest,
            )
            .and_then(|session| {
                let publications = session.publications()?;
                Ok((session, Some(publications)))
            })
            .or_else(|error| {
                let Some(config) = fallback_config else {
                    return Err(error);
                };
                let session = UnitSession::new_outdated(
                    config,
                    options.diagnostic_context,
                    options.workspace_manifest,
                )?;
                selection.mark_reload_pending();
                startup_error = Some(error);
                Ok((session, None))
            });
            match started {
                Ok((session, publications)) => (
                    SessionState::Unit {
                        session: Box::new(session),
                        fallback: BTreeMap::new(),
                    },
                    publications,
                ),
                Err(error) => {
                    send_response(
                        &connection,
                        Response::new_err(
                            initialize_id,
                            ErrorCode::InternalError as i32,
                            error.to_string(),
                        ),
                    )?;
                    return Ok(());
                }
            }
        }
        None => (SessionState::SingleDocument(BTreeMap::new()), None),
    };
    let initialize_result = InitializeResult {
        capabilities: capabilities::capabilities(
            supports_code_action_literals,
            options.workspace_manifest,
        ),
        server_info: Some(ServerInfo {
            name: "koven-lsp".to_owned(),
            version: Some(env!("CARGO_PKG_VERSION").to_owned()),
        }),
    };
    let mut initialize_result_value = serde_json::to_value(initialize_result)?;
    if let Some(caps) = initialize_result_value
        .get_mut("capabilities")
        .and_then(serde_json::Value::as_object_mut)
    {
        caps.insert(
            "typeHierarchyProvider".to_owned(),
            serde_json::Value::Bool(true),
        );
    }
    connection.initialize_finish(initialize_id, initialize_result_value)?;
    if let Some(error) = discovery_error {
        notifications::report_discovery_error(&connection, error)?;
    }
    if let Some(error) = startup_error {
        notifications::show_error(&connection, error.to_string())?;
    }
    if let Some(publications) = initial_publications {
        publish_unit(&connection, &publications)
            .map_err(|error| ServerError::Internal(error.to_string()))?;
    }

    for message in &connection.receiver {
        match message {
            Message::Request(request) => {
                if connection.handle_shutdown(&request)? {
                    return Ok(());
                }
                let Request { id, method, params } = request;
                // 快照落后于客户端文本时，按旧位置算出的结果必然错误；客户端会忽略或重试此错误码。
                if state.is_stale_for(&method, &params) {
                    send_response(
                        &connection,
                        Response::new_err(
                            id,
                            ErrorCode::ContentModified as i32,
                            "document changed since the last successful analysis".to_owned(),
                        ),
                    )?;
                    continue;
                }
                macro_rules! dispatch_json {
                    ($result:expr) => {{
                        let response = match $result {
                            Ok(value) => Response::new_ok(id, serde_json::to_value(value)?),
                            Err(RequestError::InvalidParams(message)) => {
                                Response::new_err(id, ErrorCode::InvalidParams as i32, message)
                            }
                            Err(RequestError::Internal(message)) => {
                                Response::new_err(id, ErrorCode::InternalError as i32, message)
                            }
                        };
                        send_response(&connection, response)?;
                    }};
                }
                match method.as_str() {
                    GotoDefinition::METHOD => dispatch_json!(definition_response(params, &state)),
                    References::METHOD => {
                        dispatch_json!(ide_requests::references_response(params, &state))
                    }
                    HoverRequest::METHOD => {
                        dispatch_json!(ide_requests::hover_response(params, &state))
                    }
                    InlayHintRequest::METHOD => {
                        dispatch_json!(ide_requests::inlay_hint_response(params, &state))
                    }
                    Completion::METHOD => {
                        dispatch_json!(ide_requests::completion_response(
                            params,
                            &state,
                            snippet_support
                        ))
                    }
                    SignatureHelpRequest::METHOD => {
                        dispatch_json!(ide_requests::signature_help_response(params, &state))
                    }
                    DocumentSymbolRequest::METHOD => {
                        dispatch_json!(ide_requests::document_symbol_response(
                            params,
                            &state,
                            hierarchical_document_symbols
                        ))
                    }
                    WorkspaceSymbolRequest::METHOD => {
                        dispatch_json!(ide_requests::workspace_symbol_response(params, &state))
                    }
                    PrepareRenameRequest::METHOD => {
                        dispatch_json!(ide_requests::prepare_rename_response(params, &state))
                    }
                    Rename::METHOD => dispatch_json!(ide_requests::rename_response(
                        params,
                        &state,
                        supports_document_changes
                    )),
                    Formatting::METHOD => dispatch_json!(formatting_response(params, &state)),
                    DocumentDiagnosticRequest::METHOD => {
                        dispatch_json!(ide_p4_requests::document_diagnostic_response(
                            params,
                            &state,
                            options.diagnostic_context
                        ))
                    }
                    WorkspaceDiagnosticRequest::METHOD => {
                        dispatch_json!(ide_p4_requests::workspace_diagnostic_response(
                            params,
                            &state,
                            options.diagnostic_context
                        ))
                    }
                    InlayHintResolveRequest::METHOD => {
                        dispatch_json!(ide_p4_requests::inlay_hint_resolve_response(params, &state))
                    }
                    ResolveCompletionItem::METHOD => {
                        dispatch_json!(ide_p4_requests::completion_item_resolve_response(
                            params, &state
                        ))
                    }
                    other => {
                        if let Some(result) = ide_p3_requests::try_dispatch_p3_request(
                            other,
                            params,
                            &state,
                            &mut token_cache,
                            supports_document_changes,
                            supports_code_action_literals,
                        ) {
                            dispatch_json!(result);
                        } else {
                            send_response(
                                &connection,
                                Response::new_err(
                                    id,
                                    ErrorCode::MethodNotFound as i32,
                                    format!("unsupported request method {method:?}"),
                                ),
                            )?;
                        }
                    }
                }
            }
            // 正常的 exit 由 `handle_shutdown` 消费；走到这里说明没有先收到 shutdown。
            Message::Notification(notification) if notification.method == Exit::METHOD => {
                return Err(ServerError::ExitWithoutShutdown);
            }
            Message::Notification(notification) => {
                if notification.method.as_str() == DidCloseTextDocument::METHOD
                    && let Some(uri) = notification_document_uri(&notification)
                {
                    token_cache.remove(uri.as_str());
                }
                let method = notification.method.clone();
                if let Err(error) = handle_notification(
                    &connection,
                    notification,
                    &mut state,
                    options,
                    &initialize_params,
                    explicit_source_set,
                    &mut selection,
                ) {
                    send_log(&connection, error.to_string())?;
                }
                notifications::retry_reload(
                    &connection,
                    &method,
                    &mut state,
                    options,
                    &initialize_params,
                    &mut selection,
                )?;
            }
            Message::Response(_) => {}
        }
    }
    Ok(())
}

fn handle_notification(
    connection: &Connection,
    notification: Notification,
    state: &mut SessionState,
    options: ServerOptions,
    initialize_params: &InitializeParams,
    explicit_source_set: bool,
    selection: &mut WorkspaceSelection,
) -> Result<(), NotificationError> {
    if matches!(
        notification.method.as_str(),
        DidChangeWatchedFiles::METHOD | DidChangeConfiguration::METHOD
    ) {
        if options.workspace_manifest && !explicit_source_set {
            notifications::handle_workspace(
                connection,
                notification,
                state,
                options,
                initialize_params,
                selection,
            )?;
        }
        return Ok(());
    }
    match state {
        SessionState::SingleDocument(documents) => {
            handle_single_document_notification_with_options(
                connection,
                notification,
                documents,
                options.diagnostic_context,
                options.workspace_manifest,
            )
        }
        SessionState::Unit { session, fallback } => {
            // 显式图的文本由客户端提供，保存事件只刷新磁盘发现图的基线。
            if explicit_source_set
                && session.is_graph()
                && notification.method == DidSaveTextDocument::METHOD
            {
                return Ok(());
            }
            let doc_uri = notification_document_uri(&notification);
            if options.workspace_manifest
                && notification.method == DidOpenTextDocument::METHOD
                && let Some(uri) = &doc_uri
                && let Some(replaced) = session.adopt_client_uri(uri)
            {
                // 旧拼写不再发布，先清空其上的诊断。
                publish(connection, replaced, None, Vec::new())?;
            }
            let in_session = doc_uri
                .as_ref()
                .is_some_and(|uri| session.contains_uri(uri));
            match crate::server_kernel::route_unit_notification(
                options.workspace_manifest,
                doc_uri.is_some(),
                in_session,
            ) {
                crate::server_kernel::UnitNotificationRoute::FallbackSingleDocument => {
                    handle_single_document_notification_with_options(
                        connection,
                        notification,
                        fallback,
                        options.diagnostic_context,
                        options.workspace_manifest,
                    )
                }
                crate::server_kernel::UnitNotificationRoute::SessionUnit => {
                    handle_unit_notification_with_options(
                        connection,
                        notification,
                        session,
                        options.workspace_manifest,
                    )
                }
            }
        }
    }
}

fn notification_document_uri(notification: &Notification) -> Option<Uri> {
    let uri_value = notification.params.get("textDocument")?.get("uri")?;
    serde_json::from_value(uri_value.clone()).ok()
}

fn publish_unit(
    connection: &Connection,
    publications: &[UnitPublication],
) -> Result<(), NotificationError> {
    for publication in publications {
        publish(
            connection,
            publication.uri.clone(),
            publication.version,
            publication.diagnostics.clone(),
        )?;
    }
    Ok(())
}

fn publish_document(
    connection: &Connection,
    uri: &Uri,
    document: &OpenDocument,
    enrich_diagnostics: bool,
) -> Result<(), NotificationError> {
    let diagnostics = convert_unit_diagnostics_with_context(
        document.analysis.name_snapshot().sources(),
        &[(document.source_id, uri.clone())],
        document.analysis.diagnostics(),
        enrich_diagnostics,
        document
            .analysis
            .name_snapshot()
            .names()
            .builtin_display_source(),
    )?
    .into_iter()
    .next()
    .ok_or(DiagnosticMappingError::UnknownSource(document.source_id))?;
    publish(
        connection,
        uri.clone(),
        Some(document.version()),
        diagnostics,
    )
}

fn map_unit_query_error(error: UnitDefinitionQueryError) -> RequestError {
    match error {
        UnitDefinitionQueryError::Position(PositionMappingError::InsideSurrogatePair) => {
            RequestError::InvalidParams("position splits a UTF-16 surrogate pair".to_owned())
        }
        other => RequestError::Internal(other.to_string()),
    }
}

fn map_position_error(error: PositionMappingError) -> RequestError {
    match error {
        PositionMappingError::InsideSurrogatePair => {
            RequestError::InvalidParams("position splits a UTF-16 surrogate pair".to_owned())
        }
        other => RequestError::Internal(other.to_string()),
    }
}

fn formatting_response(
    params: serde_json::Value,
    state: &SessionState,
) -> Result<Option<Vec<lsp_types::TextEdit>>, RequestError> {
    let params: lsp_types::DocumentFormattingParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    // 工具链采用 frontend 固定样式，客户端 options 不创建另一套格式语义。
    match state {
        SessionState::Unit { session, fallback } => {
            if session.contains_uri(&params.text_document.uri) {
                session.formatting_edits(&params.text_document.uri)
            } else if let Some(document) = fallback.get(params.text_document.uri.as_str()) {
                crate::formatting::edits(
                    document.analysis.name_snapshot().sources(),
                    document.source_id,
                )
            } else {
                Ok(None)
            }
        }
        SessionState::SingleDocument(documents) => {
            let Some(document) = documents.get(params.text_document.uri.as_str()) else {
                return Ok(None);
            };
            crate::formatting::edits(
                document.analysis.name_snapshot().sources(),
                document.source_id,
            )
        }
    }
    .map_err(RequestError::Internal)
}

fn definition_response(
    params: serde_json::Value,
    state: &SessionState,
) -> Result<Option<GotoDefinitionResponse>, RequestError> {
    let params: GotoDefinitionParams = serde_json::from_value(params)
        .map_err(|error| RequestError::InvalidParams(error.to_string()))?;
    let position = params.text_document_position_params;
    let locations = match state {
        SessionState::Unit { session, fallback } => {
            if session.contains_uri(&position.text_document.uri) {
                match session.definition_locations(&position.text_document.uri, position.position) {
                    Ok(locations) => locations,
                    Err(UnitDefinitionQueryError::Position(
                        PositionMappingError::InsideSurrogatePair,
                    )) => {
                        return Err(RequestError::InvalidParams(
                            "definition position splits a UTF-16 surrogate pair".to_owned(),
                        ));
                    }
                    Err(error) => return Err(RequestError::Internal(error.to_string())),
                }
            } else if let Some(document) = fallback.get(position.text_document.uri.as_str()) {
                match single_document_definition_locations(
                    document,
                    &position.text_document.uri,
                    position.position,
                )? {
                    Some(locations) => locations,
                    None => return Ok(None),
                }
            } else {
                return Ok(None);
            }
        }
        SessionState::SingleDocument(documents) => {
            let Some(document) = documents.get(position.text_document.uri.as_str()) else {
                return Ok(None);
            };
            match single_document_definition_locations(
                document,
                &position.text_document.uri,
                position.position,
            )? {
                Some(locations) => locations,
                None => return Ok(None),
            }
        }
    };
    Ok(
        match crate::server_kernel::classify_definition_response(locations.len()) {
            crate::server_kernel::DefinitionResponseShape::Empty => None,
            crate::server_kernel::DefinitionResponseShape::Scalar => {
                Some(GotoDefinitionResponse::Scalar(locations[0].clone()))
            }
            crate::server_kernel::DefinitionResponseShape::Array => {
                Some(GotoDefinitionResponse::Array(locations))
            }
        },
    )
}

fn single_document_definition_locations(
    document: &OpenDocument,
    uri: &Uri,
    position: lsp_types::Position,
) -> Result<Option<Vec<Location>>, RequestError> {
    let source_id = document.source_id;
    let sources = document.analysis.name_snapshot().sources();
    let units = document
        .analysis
        .name_snapshot()
        .names()
        .index()
        .source_units();
    let source_unit = units
        .iter()
        .find(|source| source.source_id() == source_id)
        .ok_or_else(|| RequestError::Internal("document source is absent from unit".to_owned()))?
        .id();
    let offset = match byte_offset(sources, source_id, position) {
        Ok(offset) => offset,
        Err(PositionMappingError::InsideSurrogatePair) => {
            return Err(RequestError::InvalidParams(
                "definition position splits a UTF-16 surrogate pair".to_owned(),
            ));
        }
        Err(error) => return Err(RequestError::Internal(error.to_string())),
    };
    let Some(offset) = offset else {
        return Ok(None);
    };
    let locations = document
        .analysis
        .definitions()
        .targets_at(source_unit, offset)
        .iter()
        .map(|target| {
            let target_source = units
                .iter()
                .find(|source| source.id() == target.source_unit)
                .ok_or_else(|| {
                    RequestError::Internal(
                        "definition target source is absent from unit".to_owned(),
                    )
                })?;
            if target_source.source_id() != source_id || target.span.source_id() != source_id {
                return Err(RequestError::Internal(
                    "single document definition target source mismatch".to_owned(),
                ));
            }
            span_range(sources, target.span)
                .map(|range| Location::new(uri.clone(), range))
                .map_err(|error| RequestError::Internal(error.to_string()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(locations))
}

enum RequestError {
    InvalidParams(String),
    Internal(String),
}

fn publish(
    connection: &Connection,
    uri: Uri,
    version: Option<i32>,
    diagnostics: Vec<lsp_types::Diagnostic>,
) -> Result<(), NotificationError> {
    send_notification(
        connection,
        PublishDiagnostics::METHOD,
        serde_json::to_value(PublishDiagnosticsParams::new(uri, diagnostics, version))?,
    )
    .map_err(NotificationError::Server)
}

fn send_log(connection: &Connection, message: String) -> Result<(), ServerError> {
    send_notification(
        connection,
        LogMessage::METHOD,
        serde_json::to_value(LogMessageParams {
            typ: MessageType::ERROR,
            message,
        })?,
    )
}

fn send_notification(
    connection: &Connection,
    method: &'static str,
    params: serde_json::Value,
) -> Result<(), ServerError> {
    let notification = Notification {
        method: method.to_owned(),
        params,
    };
    connection
        .sender
        .send(Message::Notification(notification))
        .map_err(|_| ServerError::Disconnected)
}

fn send_response(connection: &Connection, response: Response) -> Result<(), ServerError> {
    connection
        .sender
        .send(Message::Response(response))
        .map_err(|_| ServerError::Disconnected)
}

/// 会话级 transport 或协议失败。
#[derive(Debug)]
pub(crate) enum ServerError {
    Protocol(lsp_server::ProtocolError),
    Json(serde_json::Error),
    Internal(String),
    Disconnected,
    ExitWithoutShutdown,
}

impl fmt::Display for ServerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Protocol(error) => write!(formatter, "LSP protocol error: {error}"),
            Self::Json(error) => write!(formatter, "invalid LSP JSON payload: {error}"),
            Self::Internal(message) => write!(formatter, "LSP internal failure: {message}"),
            Self::Disconnected => formatter.write_str("LSP connection disconnected"),
            Self::ExitWithoutShutdown => formatter.write_str("LSP exit received before shutdown"),
        }
    }
}

impl Error for ServerError {}

impl From<lsp_server::ProtocolError> for ServerError {
    fn from(error: lsp_server::ProtocolError) -> Self {
        Self::Protocol(error)
    }
}

impl From<serde_json::Error> for ServerError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

#[derive(Debug)]
enum NotificationError {
    Discovery(workspace_manifest::WorkspaceManifestError),
    Json(serde_json::Error),
    Analysis(AnalysisError),
    Mapping(DiagnosticMappingError),
    Position(PositionMappingError),
    Unit(UnitSessionError),
    Server(ServerError),
    ExpectedSingleFullChange,
}

impl fmt::Display for NotificationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Discovery(error) => error.fmt(formatter),
            Self::Json(error) => write!(formatter, "invalid notification params: {error}"),
            Self::Analysis(error) => write!(formatter, "document analysis failed: {error}"),
            Self::Mapping(error) => write!(formatter, "diagnostic mapping failed: {error}"),
            Self::Position(error) => error.fmt(formatter),
            Self::Unit(error) => write!(formatter, "source-set update failed: {error}"),
            Self::Server(error) => write!(formatter, "diagnostic publication failed: {error}"),
            Self::ExpectedSingleFullChange => {
                formatter.write_str("didChange must contain exactly one full-document change")
            }
        }
    }
}

macro_rules! notification_error_from {
    ($source:ty, $variant:ident) => {
        impl From<$source> for NotificationError {
            fn from(error: $source) -> Self {
                Self::$variant(error)
            }
        }
    };
}

notification_error_from!(serde_json::Error, Json);
notification_error_from!(AnalysisError, Analysis);
notification_error_from!(DiagnosticMappingError, Mapping);
notification_error_from!(PositionMappingError, Position);
notification_error_from!(UnitSessionError, Unit);
notification_error_from!(ServerError, Server);

#[cfg(test)]
mod tests;
