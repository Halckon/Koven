//! Kani 有界模型检验 harness：验证 `server_kernel` 的同步模式、全量变更守卫、通知路由与响应形态。

use lsp_types::TextDocumentSyncKind;

use super::server_kernel::{
    DefinitionResponseShape, UnitNotificationRoute, classify_definition_response,
    is_valid_single_full_change, route_unit_notification, text_document_sync_kind,
};

#[kani::proof]
fn verify_lsp_server_sync_kind_and_full_change_guard() {
    assert_eq!(
        text_document_sync_kind(true),
        TextDocumentSyncKind::INCREMENTAL
    );
    assert_eq!(text_document_sync_kind(false), TextDocumentSyncKind::FULL);

    let n: usize = kani::any();
    let has_range: bool = kani::any();
    let has_range_len: bool = kani::any();
    assert_eq!(
        is_valid_single_full_change(n, has_range, has_range_len),
        n == 1 && !has_range && !has_range_len
    );
}

#[kani::proof]
fn verify_lsp_server_unit_notification_route_exhaustive() {
    let manifest: bool = kani::any();
    let has_uri: bool = kani::any();
    let in_session: bool = kani::any();
    let route = route_unit_notification(manifest, has_uri, in_session);
    assert_eq!(
        route == UnitNotificationRoute::FallbackSingleDocument,
        manifest && has_uri && !in_session
    );
    if !manifest || in_session {
        assert_eq!(route, UnitNotificationRoute::SessionUnit);
    }
}

#[kani::proof]
fn verify_lsp_server_definition_response_shape_full_usize() {
    let n: usize = kani::any();
    let shape = classify_definition_response(n);
    assert_eq!(shape == DefinitionResponseShape::Empty, n == 0);
    assert_eq!(shape == DefinitionResponseShape::Scalar, n == 1);
    assert_eq!(shape == DefinitionResponseShape::Array, n >= 2);
}
