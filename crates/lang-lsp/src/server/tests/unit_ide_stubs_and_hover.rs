use super::*;
use lsp_types::{
    CodeActionClientCapabilities, CodeActionContext, CodeActionKind, CodeActionLiteralSupport,
    CodeActionParams, CodeActionResponse, Hover, HoverContents, HoverParams, Range,
    TextDocumentClientCapabilities, TextDocumentPositionParams,
    request::{CodeActionRequest, HoverRequest},
};

#[test]
fn code_actions_interface_stub_preserves_generic_method_bounds() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///stub_generic_bounds/main.ko".parse().expect("uri");

    let src = "\
interface Showable {
    fun <U : Display> show(x: U): String
}

class Impl : Showable {
}
";
    let caps = lsp_types::ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
            code_action: Some(CodeActionClientCapabilities {
                code_action_literal_support: Some(CodeActionLiteralSupport {
                    code_action_kind: Default::default(),
                }),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    initialize_with_capabilities_and_options(
        &client,
        caps,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": src}
            ]
        }}})),
    );
    let _ = receive_diagnostics(&client);

    let impl_pos = position_of(src, "Impl", 0);
    send_request(
        &client,
        RequestId::from(920_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            range: Range::new(impl_pos, impl_pos),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::QUICKFIX]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("ca"),
    );
    let actions: CodeActionResponse =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let json = serde_json::to_string(&actions).expect("json");
    assert!(
        json.contains("public override fun <U : Display> show(x: U): String"),
        "expected `<U : Display>` bound in generated interface stub, got {json}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn hover_on_own_and_inout_parameters_renders_parameter_mode() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///hover_param_modes/main.ko".parse().expect("uri");

    let src = "\
fun transfer(own item: String, inout count: Int, tag: Int): Int {
    val _ = item
    count += tag
    return count
}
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

    for (req_id, needle, expected) in [
        (921_i32, "item", "param own item: String"),
        (922_i32, "count", "param inout count: Int"),
        (923_i32, "tag", "param tag: Int"),
    ] {
        let pos = position_of(src, needle, 1);
        send_request(
            &client,
            RequestId::from(req_id),
            HoverRequest::METHOD,
            serde_json::to_value(HoverParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier::new(uri.clone()),
                    position: pos,
                },
                work_done_progress_params: Default::default(),
            })
            .expect("hover"),
        );
        let hover: Option<Hover> =
            serde_json::from_value(receive_response(&client).response_result.expect("ok"))
                .expect("resp");
        let text = match hover.expect("hover").contents {
            HoverContents::Markup(m) => m.value,
            other => panic!("unexpected hover: {other:?}"),
        };
        assert!(
            text.contains(expected),
            "expected `{expected}` in hover for `{needle}`, got {text:?}"
        );
    }

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
