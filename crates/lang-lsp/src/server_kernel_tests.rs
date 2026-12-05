use lsp_types::TextDocumentSyncKind;

use super::server_kernel::{
    DefinitionResponseShape, UnitNotificationRoute, classify_definition_response,
    is_valid_single_full_change, route_unit_notification, text_document_sync_kind,
};

#[test]
fn server_kernel_rules_match_adr_0021_contract() {
    assert_eq!(text_document_sync_kind(false), TextDocumentSyncKind::FULL);
    assert_eq!(
        text_document_sync_kind(true),
        TextDocumentSyncKind::INCREMENTAL
    );

    assert!(is_valid_single_full_change(1, false, false));
    assert!(!is_valid_single_full_change(0, false, false));
    assert!(!is_valid_single_full_change(2, false, false));
    assert!(!is_valid_single_full_change(1, true, false));
    assert!(!is_valid_single_full_change(1, false, true));

    assert_eq!(
        route_unit_notification(true, true, false),
        UnitNotificationRoute::FallbackSingleDocument
    );
    assert_eq!(
        route_unit_notification(false, true, false),
        UnitNotificationRoute::SessionUnit
    );
    assert_eq!(
        route_unit_notification(true, true, true),
        UnitNotificationRoute::SessionUnit
    );

    assert_eq!(
        classify_definition_response(0),
        DefinitionResponseShape::Empty
    );
    assert_eq!(
        classify_definition_response(1),
        DefinitionResponseShape::Scalar
    );
    assert_eq!(
        classify_definition_response(3),
        DefinitionResponseShape::Array
    );
}
