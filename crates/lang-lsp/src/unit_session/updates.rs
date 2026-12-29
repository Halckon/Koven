//! `UnitSession` 的状态推进：先算出下一份文本状态，再分析，最后提交快照。

use std::collections::BTreeMap;

use lsp_types::{TextDocumentContentChangeEvent, Uri};

use super::{Overlay, UnitPublication, UnitSession, UnitSessionError, UnitSnapshot};
use crate::{
    source_set::SourceSetConfig,
    unit_session_kernel::{
        OverlayChangeError, OverlayOpenError, check_overlay_change, check_overlay_open,
    },
};

/// 只查询请求文档自身、结果不携带其他文件位置的请求。
///
/// 某个文件分析失败后，其余文件的文本仍与 last-good 快照一致，这些请求可以继续作答；
/// 未列出的请求可能返回过期文件中的位置，一律拒绝。
const DOCUMENT_LOCAL_REQUESTS: [&str; 14] = [
    "textDocument/hover",
    "textDocument/completion",
    "textDocument/signatureHelp",
    "textDocument/documentSymbol",
    "textDocument/documentHighlight",
    "textDocument/foldingRange",
    "textDocument/selectionRange",
    "textDocument/inlayHint",
    "textDocument/linkedEditingRange",
    "textDocument/semanticTokens/full",
    "textDocument/semanticTokens/full/delta",
    "textDocument/semanticTokens/range",
    "textDocument/formatting",
    "textDocument/rangeFormatting",
];

/// 一次通知算出的下一份文本状态，尚未分析。
#[derive(Clone)]
pub(crate) struct TextUpdate {
    config: Option<SourceSetConfig>,
    overlays: BTreeMap<String, Overlay>,
    /// 关闭采纳的客户端 URI 后需要清空诊断的旧 URI 及恢复后的发现阶段 URI。
    restored_uri: Option<(Uri, Uri)>,
}

/// 一次 source-set 事件完整构造、尚未提交的状态。
pub(crate) struct UnitUpdate {
    config: Option<SourceSetConfig>,
    pub(super) overlays: BTreeMap<String, Overlay>,
    pub(super) snapshot: UnitSnapshot,
    publications: Vec<UnitPublication>,
    restored_uri: Option<(Uri, Uri)>,
}

impl UnitUpdate {
    /// 返回准备完成、按稳定 source key 排序的全部 publications。
    pub(crate) fn publications(&self) -> &[UnitPublication] {
        &self.publications
    }

    /// 若本次更新将采纳的客户端 URI 恢复为发现阶段 URI，返回需清空诊断的旧客户端 URI。
    pub(crate) fn cleared_uri(&self) -> Option<&Uri> {
        self.restored_uri.as_ref().map(|(old, _)| old)
    }
}

impl UnitSession {
    /// 为已知、尚未打开的 URI 建立 overlay。
    pub(crate) fn open_text(
        &self,
        uri: &Uri,
        version: i32,
        text: String,
    ) -> Result<TextUpdate, UnitSessionError> {
        let already_open = self.overlays.contains_key(uri.as_str());
        check_overlay_open(self.contains_uri(uri), already_open).map_err(|error| {
            UnitSessionError::Protocol(match error {
                OverlayOpenError::UnknownUri => {
                    format!(
                        "source-set didOpen references unknown URI {:?}",
                        uri.as_str()
                    )
                }
                OverlayOpenError::DuplicateOpen => {
                    format!("source-set didOpen duplicated URI {:?}", uri.as_str())
                }
            })
        })?;
        let mut overlays = self.overlays.clone();
        overlays.insert(uri.as_str().to_owned(), Overlay::new(version, text));
        Ok(TextUpdate {
            config: None,
            overlays,
            restored_uri: None,
        })
    }

    /// 对已打开 URI 应用一次严格递增版本的变更。
    pub(crate) fn change_text(
        &self,
        uri: &Uri,
        version: i32,
        changes: &[TextDocumentContentChangeEvent],
    ) -> Result<TextUpdate, UnitSessionError> {
        let current = self.overlays.get(uri.as_str()).map(|open| open.version);
        check_overlay_change(current, version).map_err(|error| {
            UnitSessionError::Protocol(match error {
                OverlayChangeError::Unopened => {
                    format!(
                        "source-set didChange references unopened URI {:?}",
                        uri.as_str()
                    )
                }
                OverlayChangeError::NonIncreasingVersion => format!(
                    "source-set didChange version {version} is not newer than {} for {:?}",
                    current.unwrap_or_default(),
                    uri.as_str()
                ),
            })
        })?;
        let mut overlays = self.overlays.clone();
        if let Some(open) = overlays.get_mut(uri.as_str()) {
            open.apply(version, changes);
        }
        Ok(TextUpdate {
            config: None,
            overlays,
            restored_uri: None,
        })
    }

    /// 关闭已打开 URI，回落到 base text；若该 URI 曾以客户端拼写采纳，则恢复发现阶段 URI。
    pub(crate) fn close_text(&self, uri: &Uri) -> Result<TextUpdate, UnitSessionError> {
        let mut overlays = self.overlays.clone();
        if overlays.remove(uri.as_str()).is_none() {
            return Err(UnitSessionError::Protocol(format!(
                "source-set didClose references unopened URI {:?}",
                uri.as_str()
            )));
        }
        let mut config = self.config.clone();
        let (config, restored_uri) = match config.restore_discovered_uri(uri) {
            Some(restored) => (Some(config), Some((uri.clone(), restored))),
            None => (None, None),
        };
        Ok(TextUpdate {
            config,
            overlays,
            restored_uri,
        })
    }

    /// 批量刷新 base 文本，避免多文件外部变更时出现中间态误报；没有已知 URI 时返回 `None`。
    pub(crate) fn base_text(&self, updates: Vec<(Uri, String)>) -> Option<TextUpdate> {
        let mut config = self.config.clone();
        let mut changed = false;
        for (uri, text) in updates {
            changed |= config.update_base_text(&uri, text);
        }
        changed.then(|| TextUpdate {
            config: Some(config),
            overlays: self.overlays.clone(),
            restored_uri: None,
        })
    }

    /// 增量同步下先提交文本：后续增量以此为基准，分析失败不得丢弃变更。
    /// 快照保持 last-good，在下一次 [`Self::commit`] 之前视为过期。
    pub(crate) fn stage(&mut self, update: &TextUpdate) {
        if let Some(config) = &update.config {
            self.config = config.clone();
        }
        if let Some((old, restored)) = &update.restored_uri
            && self.disk_backed_uris.remove(old.as_str())
        {
            self.disk_backed_uris.insert(restored.as_str().to_owned());
        }
        self.overlays = update.overlays.clone();
        self.current = false;
    }

    /// 分析候选文本并预计算全部 publication。
    pub(crate) fn analyze(&self, update: TextUpdate) -> Result<UnitUpdate, UnitSessionError> {
        let TextUpdate {
            config,
            overlays,
            restored_uri,
        } = update;
        let base = config.as_ref().unwrap_or(&self.config);
        let snapshot = UnitSnapshot::analyze(base, &overlays)?;
        let publications =
            snapshot.publications_with_options(base, &overlays, self.enrich_diagnostics)?;
        Ok(UnitUpdate {
            config,
            overlays,
            snapshot,
            publications,
            restored_uri,
        })
    }

    /// 在全部 publication 成功发送后提交候选状态。
    pub(crate) fn commit(&mut self, update: UnitUpdate) {
        if let Some(config) = update.config {
            self.config = config;
        }
        if let Some((old, restored)) = &update.restored_uri
            && self.disk_backed_uris.remove(old.as_str())
        {
            self.disk_backed_uris.insert(restored.as_str().to_owned());
        }
        self.overlays = update.overlays;
        self.snapshot = update.snapshot;
        self.current = true;
    }

    /// 快照是否不能用于回答针对 `uri` 的 `method`；`uri` 为空表示整个工作区。
    pub(crate) fn is_stale_for(&self, uri: Option<&str>, method: &str) -> bool {
        if self.current {
            return false;
        }
        match uri {
            Some(uri) if DOCUMENT_LOCAL_REQUESTS.contains(&method) => !self.snapshot_matches(uri),
            _ => true,
        }
    }

    /// 快照中的该文件文本是否仍等于当前文本。
    fn snapshot_matches(&self, uri: &str) -> bool {
        let Some(index) = self
            .config
            .sources()
            .iter()
            .position(|source| source.uri().as_str() == uri)
        else {
            return false;
        };
        let current = match self.overlays.get(uri) {
            Some(open) if open.sync_error().is_some() => return false,
            Some(open) => open.text.as_str(),
            None => self.config.sources()[index].text(),
        };
        let sources = self.snapshot.analysis.name_snapshot().sources();
        sources
            .source_text(self.snapshot.source_ids[index])
            .is_ok_and(|text| text == current)
    }

    #[cfg(test)]
    pub(crate) fn prepare_open(
        &self,
        uri: &Uri,
        version: i32,
        text: String,
    ) -> Result<UnitUpdate, UnitSessionError> {
        self.analyze(self.open_text(uri, version, text)?)
    }

    #[cfg(test)]
    pub(crate) fn prepare_change(
        &self,
        uri: &Uri,
        version: i32,
        text: String,
    ) -> Result<UnitUpdate, UnitSessionError> {
        let change = TextDocumentContentChangeEvent {
            range: None,
            range_length: None,
            text,
        };
        self.analyze(self.change_text(uri, version, &[change])?)
    }

    #[cfg(test)]
    pub(crate) fn prepare_close(&self, uri: &Uri) -> Result<UnitUpdate, UnitSessionError> {
        self.analyze(self.close_text(uri)?)
    }
}
