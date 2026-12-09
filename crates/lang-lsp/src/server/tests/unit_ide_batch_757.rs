use super::*;
use crate::server::{ServerOptions, run_with_options};
use lsp_types::{
    NumberOrString, Range, RenameParams, TextDocumentPositionParams, WorkspaceEdit, request::Rename,
};

#[test]
fn rename_succeeds_when_preexisting_type_error_span_starts_at_renamed_identifier() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch757_preexisting_type_err/main.ko"
        .parse()
        .expect("uri");

    let src = "\
fun foo(): String = \"ok\"

fun broken(): Int = foo()
";
    initialize_with_options(
        &client,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": src}
            ]
        }}})),
    );
    let diag = receive_diagnostics(&client);
    assert!(
        !diag.diagnostics.is_empty(),
        "expected pre-existing type mismatch diagnostic on `foo()`"
    );

    // Rename `foo` -> `longerName` (different length) must succeed despite the pre-existing type error on `foo()`.
    let decl_pos = position_of(src, "foo", 0);
    send_request(
        &client,
        RequestId::from(1201_i32),
        Rename::METHOD,
        serde_json::to_value(RenameParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: decl_pos,
            },
            new_name: "longerName".to_owned(),
            work_done_progress_params: Default::default(),
        })
        .expect("rename"),
    );
    let rename_resp = receive_response(&client);
    let edit: Option<WorkspaceEdit> = serde_json::from_value(rename_resp.response_result.expect(
        "expected rename to succeed when pre-existing type error starts at renamed identifier",
    ))
    .expect("edit");
    #[allow(clippy::mutable_key_type)]
    let changes = edit.expect("workspace edit").changes.expect("changes");
    let doc_edits = changes.get(&uri).expect("doc edits");
    assert_eq!(
        doc_edits.len(),
        2,
        "expected 2 rename edits (`fun foo` and `foo()`), got {doc_edits:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn single_document_rename_succeeds_with_unrelated_preexisting_unresolved_name() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch758_recovery_rename/main.ko"
        .parse()
        .expect("uri");

    let src = "\
fun good(): Int {
    val count = 1
    val other = 2
    return count + other
}

fun wip(): Int = missingHelper()
";
    initialize(&client);
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(
                uri.clone(),
                "koven".to_owned(),
                1,
                src.to_owned(),
            ),
        })
        .expect("open"),
    );
    let diag = receive_diagnostics(&client);
    assert!(
        diag.diagnostics
            .iter()
            .any(|d| d.code == Some(NumberOrString::String("L0080".to_owned()))),
        "expected pre-existing L0080 on missingHelper, got {:?}",
        diag.diagnostics
    );

    // 1. Valid rename `count` -> `total` in `fun good()` must succeed despite `missingHelper()` in `fun wip()`.
    let count_pos = position_of(src, "count", 0);
    send_request(
        &client,
        RequestId::from(1202_i32),
        Rename::METHOD,
        serde_json::to_value(RenameParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: count_pos,
            },
            new_name: "total".to_owned(),
            work_done_progress_params: Default::default(),
        })
        .expect("rename"),
    );
    let rename_resp = receive_response(&client);
    let edit: Option<WorkspaceEdit> = serde_json::from_value(
        rename_resp
            .response_result
            .expect("expected valid local rename to succeed with unrelated L0080"),
    )
    .expect("edit");
    #[allow(clippy::mutable_key_type)]
    let changes = edit.expect("workspace edit").changes.expect("changes");
    let doc_edits = changes.get(&uri).expect("doc edits");
    assert_eq!(
        doc_edits.len(),
        2,
        "expected 2 rename edits (`val count` and `return count`), got {doc_edits:?}"
    );

    // 2. Conflicting rename `count` -> `other` in `fun good()` must still be rejected as BindingConflict.
    send_request(
        &client,
        RequestId::from(1203_i32),
        Rename::METHOD,
        serde_json::to_value(RenameParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: count_pos,
            },
            new_name: "other".to_owned(),
            work_done_progress_params: Default::default(),
        })
        .expect("conflict rename"),
    );
    let conflict_resp = receive_response(&client);
    assert!(
        conflict_resp.response_result.is_err(),
        "expected conflicting rename `count` -> `other` to be rejected"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn noop_same_name_rename_returns_none_without_emitting_redundant_edits() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch759_noop_rename/main.ko".parse().expect("uri");

    let src = "\
fun helper(value: Int): Int = value + 1
fun main(): Int = helper(2)
";
    initialize_with_options(
        &client,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": src}
            ]
        }}})),
    );
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    // Renaming `helper` to `"helper"` (same name) must return `Ok(None)` instead of redundant edits.
    let helper_pos = position_of(src, "helper", 0);
    send_request(
        &client,
        RequestId::from(1204_i32),
        Rename::METHOD,
        serde_json::to_value(RenameParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: helper_pos,
            },
            new_name: "helper".to_owned(),
            work_done_progress_params: Default::default(),
        })
        .expect("noop rename"),
    );
    let resp = receive_response(&client);
    let edit: Option<WorkspaceEdit> =
        serde_json::from_value(resp.response_result.expect("expected Ok(None)")).expect("edit");
    assert!(
        edit.is_none(),
        "expected same-name rename to return None instead of redundant edits, got {edit:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn incremental_did_change_invalid_range_logs_position_mapping_error() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| {
        run_with_options(
            server,
            ServerOptions {
                workspace_manifest: true,
                diagnostic_context: false,
            },
        )
    });
    let uri: lsp_types::Uri = "file:///batch760_incremental_err/main.ko"
        .parse()
        .expect("uri");
    let src = "val emoji = \"😀\"\n";

    client
        .sender
        .send(Message::Request(Request {
            id: RequestId::from(1_i32),
            method: Initialize::METHOD.to_owned(),
            params: serde_json::to_value(InitializeParams::default()).expect("params"),
        }))
        .expect("init");
    let _ = receive_response(&client);
    send_notification(
        &client,
        Initialized::METHOD,
        serde_json::to_value(InitializedParams {}).expect("initialized"),
    );
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(
                uri.clone(),
                "koven".to_owned(),
                1,
                src.to_owned(),
            ),
        })
        .expect("open"),
    );
    let _ = receive_diagnostics(&client);

    // 1. Out-of-bounds incremental change range must report the actual PositionMappingError.
    send_notification(
        &client,
        DidChangeTextDocument::METHOD,
        serde_json::to_value(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier::new(uri.clone(), 2),
            content_changes: vec![TextDocumentContentChangeEvent {
                range: Some(Range::new(Position::new(99, 0), Position::new(99, 1))),
                range_length: None,
                text: "x".to_owned(),
            }],
        })
        .expect("oob change"),
    );
    let oob_log = receive_log(&client);
    assert!(
        oob_log
            .message
            .contains("incremental change range is outside document bounds"),
        "expected out-of-bounds position mapping error, got: {}",
        oob_log.message
    );

    // 2. Surrogate-splitting incremental change range must report the surrogate-pair error.
    send_notification(
        &client,
        DidChangeTextDocument::METHOD,
        serde_json::to_value(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier::new(uri.clone(), 3),
            content_changes: vec![TextDocumentContentChangeEvent {
                range: Some(Range::new(Position::new(0, 14), Position::new(0, 15))),
                range_length: None,
                text: "a".to_owned(),
            }],
        })
        .expect("surrogate change"),
    );
    let surrogate_log = receive_log(&client);
    assert!(
        surrogate_log
            .message
            .contains("LSP position splits a UTF-16 surrogate pair"),
        "expected surrogate-pair position mapping error, got: {}",
        surrogate_log.message
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
