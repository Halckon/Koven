use super::*;
use lsp_types::{
    CodeActionClientCapabilities, CodeActionContext, CodeActionKind, CodeActionLiteralSupport,
    CodeActionParams, CodeActionResponse, Range, TextDocumentClientCapabilities,
    request::CodeActionRequest,
};

fn code_action_literal_caps() -> lsp_types::ClientCapabilities {
    lsp_types::ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
            code_action: Some(CodeActionClientCapabilities {
                code_action_literal_support: Some(CodeActionLiteralSupport {
                    code_action_kind: Default::default(),
                }),
                ..CodeActionClientCapabilities::default()
            }),
            ..TextDocumentClientCapabilities::default()
        }),
        ..lsp_types::ClientCapabilities::default()
    }
}

#[test]
fn code_actions_interface_stub_preserves_own_and_inout_parameter_modes() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let doc_uri: lsp_types::Uri = "file:///stub_modes/main.ko".parse().expect("uri");

    let doc_src = "\
interface Sink {
    fun accept(own item: String, inout count: Int, borrow tag: String): Int
}

class Impl : Sink {
}
";
    initialize_with_capabilities_and_options(
        &client,
        code_action_literal_caps(),
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "main.ko", "uri": doc_uri.as_str(), "text": doc_src}
            ]
        }}})),
    );
    let _ = receive_diagnostics(&client);

    let impl_pos = position_of(doc_src, "Impl", 0);
    send_request(
        &client,
        RequestId::from(820_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(doc_uri.clone()),
            range: Range::new(impl_pos, impl_pos),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::QUICKFIX]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("stub ca"),
    );
    let stub_actions: CodeActionResponse =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let stub_json = serde_json::to_string(&stub_actions).expect("json");
    assert!(
        stub_json.contains("fun accept(own item: String, inout count: Int, tag: String): Int"),
        "expected `own` and `inout` parameter modes in generated interface stub, got {stub_json}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
