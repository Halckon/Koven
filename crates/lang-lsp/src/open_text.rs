//! 客户端拥有的打开文档文本。文本按通知无条件前进，与可能失败的分析结果分开保存。

use lsp_types::TextDocumentContentChangeEvent;

use crate::position_adapter::apply_content_changes;

/// 一份打开文档的当前版本与文本。
#[derive(Clone)]
pub(crate) struct OpenText {
    pub(crate) version: i32,
    pub(crate) text: String,
    sync_error: Option<String>,
}

impl OpenText {
    pub(crate) fn new(version: i32, text: String) -> Self {
        Self {
            version,
            text,
            sync_error: None,
        }
    }

    /// 按顺序应用一次 `didChange`。
    ///
    /// 变更无法应用时客户端的真实文本未知：版本照常前进，但在收到全文替换之前都标记为失步，
    /// 避免后续增量在错误基准上拼出看似有效的文本。
    pub(crate) fn apply(&mut self, version: i32, changes: &[TextDocumentContentChangeEvent]) {
        self.version = version;
        // 最后一次全文替换之前的内容不影响结果。
        let full = changes.iter().rposition(|change| change.range.is_none());
        match apply_content_changes(&self.text, &changes[full.unwrap_or(0)..]) {
            Ok(text) if full.is_some() || self.sync_error.is_none() => {
                self.text = text;
                self.sync_error = None;
            }
            Ok(_) => {}
            Err(error) => self.sync_error = Some(error.to_string()),
        }
    }

    /// 文本与客户端失步的原因；`None` 表示一致。
    pub(crate) fn sync_error(&self) -> Option<&str> {
        self.sync_error.as_deref()
    }
}
