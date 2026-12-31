//! 会话状态：单文档的文本与 last-good 分析，以及快照过期判定。

use std::collections::BTreeMap;

use lang_frontend::source::SourceId;
use lsp_types::{
    Uri,
    request::{Request, WorkspaceDiagnosticRequest, WorkspaceSymbolRequest},
};

use crate::{
    analysis::{AnalysisError, analyze},
    open_text::OpenText,
    unit_analysis_snapshot::UnitAnalysisSnapshot,
    unit_session::UnitSession,
};

/// 一份独立打开的文档。`open` 总是客户端最新文本，`analysis` 可能落后。
pub(super) struct OpenDocument {
    open: OpenText,
    /// `analysis` 是否由 `open` 的当前文本得到。
    current: bool,
    pub(super) source_id: SourceId,
    pub(super) analysis: UnitAnalysisSnapshot,
}

impl OpenDocument {
    pub(super) fn analyze(uri: &Uri, open: OpenText) -> Result<Self, AnalysisError> {
        if let Some(reason) = open.sync_error() {
            return Err(AnalysisError::OutOfSync(reason.to_owned()));
        }
        let (source_id, analysis) = analyze(uri.as_str(), &open.text)?;
        Ok(Self {
            open,
            current: true,
            source_id,
            analysis,
        })
    }

    /// 分析失败时保留新文本与旧快照；首次打开就失败的文档以空文本快照占位。
    /// 过期快照由 [`SessionState::is_stale_for`] 挡住，不会用于作答。
    pub(super) fn outdated(
        uri: &Uri,
        open: OpenText,
        previous: Option<Self>,
    ) -> Result<Self, AnalysisError> {
        let previous = match previous {
            Some(previous) => previous,
            None => Self::analyze(uri, OpenText::new(open.version, String::new()))?,
        };
        Ok(Self {
            open,
            current: false,
            ..previous
        })
    }

    pub(super) fn version(&self) -> i32 {
        self.open.version
    }

    pub(super) fn open_text(&self) -> &OpenText {
        &self.open
    }
}

pub(super) enum SessionState {
    SingleDocument(BTreeMap<String, OpenDocument>),
    Unit {
        session: Box<UnitSession>,
        fallback: BTreeMap<String, OpenDocument>,
    },
}

impl SessionState {
    /// 请求是否只能由落后于客户端文本的快照回答。
    pub(super) fn is_stale_for(&self, method: &str, params: &serde_json::Value) -> bool {
        let (session, documents) = match self {
            Self::SingleDocument(documents) => (None, documents),
            Self::Unit { session, fallback } => (Some(session), fallback),
        };
        // 层级查询与 resolve 请求分别在 item / data 中携带文档 URI。
        let uri = ["/textDocument/uri", "/item/uri", "/data/uri"]
            .iter()
            .find_map(|path| params.pointer(path))
            .and_then(serde_json::Value::as_str);
        let Some(uri) = uri else {
            return matches!(
                method,
                WorkspaceSymbolRequest::METHOD | WorkspaceDiagnosticRequest::METHOD
            ) && (session.is_some_and(|session| session.is_stale_for(None, method))
                || documents.values().any(|document| !document.current));
        };
        match session {
            Some(session) if session.contains_uri_str(uri) => {
                session.is_stale_for(Some(uri), method)
            }
            _ => documents.get(uri).is_some_and(|document| !document.current),
        }
    }

    /// 全部打开文档的 URI；源集内的排在最后，同一文件有多种拼写时以它为准。
    pub(super) fn open_uris(&self) -> Vec<Uri> {
        let (session, documents) = match self {
            Self::SingleDocument(documents) => (None, documents),
            Self::Unit { session, fallback } => (Some(session), fallback),
        };
        documents
            .keys()
            .map(String::as_str)
            .chain(session.into_iter().flat_map(|session| session.open_uris()))
            .filter_map(|uri| uri.parse().ok())
            .collect()
    }

    /// 当前单元会话自身是否存在失步打开文档（不含可能无关的 fallback 文档）。
    pub(super) fn has_out_of_sync_unit_doc(&self) -> bool {
        matches!(self, Self::Unit { session, .. } if session.has_out_of_sync_open_doc())
    }

    /// 检查参与 `config` 重载的打开文档（及当前单元会话中可能需脱离的打开文档）是否存在失步。
    /// 不属于新源集的 fallback 文档不参与本次分析，不应阻塞重载。
    pub(super) fn has_out_of_sync_open_doc_in(
        &self,
        config: &crate::source_set::SourceSetConfig,
    ) -> bool {
        let in_config = |uri: &str| {
            config
                .sources()
                .iter()
                .any(|source| source.uri().as_str() == uri)
        };
        match self {
            Self::SingleDocument(documents) => documents
                .iter()
                .any(|(uri, doc)| in_config(uri) && doc.open_text().sync_error().is_some()),
            Self::Unit { session, fallback } => {
                session.has_out_of_sync_open_doc()
                    || fallback
                        .iter()
                        .any(|(uri, doc)| in_config(uri) && doc.open_text().sync_error().is_some())
            }
        }
    }
}
