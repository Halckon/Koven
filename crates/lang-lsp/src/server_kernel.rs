//! `server` 共享纯内核：文档同步能力选择、单次全量变更校验、单元通知路由与定义响应形态归类。
//!
//! 本模块仅包含零堆分配纯函数，供 `server.rs` 生产路径、单元测试与 Kani 有界验证共享。

use lsp_types::TextDocumentSyncKind;

/// 根据是否启用 `--workspace-manifest` 选择 LSP 文档同步模式。
#[inline]
pub(crate) const fn text_document_sync_kind(workspace_manifest: bool) -> TextDocumentSyncKind {
    if workspace_manifest {
        TextDocumentSyncKind::INCREMENTAL
    } else {
        TextDocumentSyncKind::FULL
    }
}

/// 校验非增量模式下 `didChange` 是否满足 ADR-0021 合同：恰含 1 条且无 `range` / `range_length`。
#[inline]
pub(crate) const fn is_valid_single_full_change(
    change_count: usize,
    has_range: bool,
    has_range_length: bool,
) -> bool {
    change_count == 1 && !has_range && !has_range_length
}

/// `SessionState::Unit` 下的通知路由目标。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UnitNotificationRoute {
    /// `--workspace-manifest` 下不属于当前 source-set 的外部文档走单文档回退。
    FallbackSingleDocument,
    /// 走多文件 `UnitSession`。
    SessionUnit,
}

#[inline]
pub(crate) const fn route_unit_notification(
    workspace_manifest: bool,
    has_doc_uri: bool,
    in_session: bool,
) -> UnitNotificationRoute {
    if workspace_manifest && has_doc_uri && !in_session {
        UnitNotificationRoute::FallbackSingleDocument
    } else {
        UnitNotificationRoute::SessionUnit
    }
}

/// `textDocument/definition` 响应形态（0 -> None，1 -> Scalar，>= 2 -> Array）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DefinitionResponseShape {
    Empty,
    Scalar,
    Array,
}

#[inline]
pub(crate) const fn classify_definition_response(location_count: usize) -> DefinitionResponseShape {
    match location_count {
        0 => DefinitionResponseShape::Empty,
        1 => DefinitionResponseShape::Scalar,
        _ => DefinitionResponseShape::Array,
    }
}
