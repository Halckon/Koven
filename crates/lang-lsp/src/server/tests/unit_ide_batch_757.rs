use super::*;
use lsp_types::{RenameParams, TextDocumentPositionParams, WorkspaceEdit, request::Rename};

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
