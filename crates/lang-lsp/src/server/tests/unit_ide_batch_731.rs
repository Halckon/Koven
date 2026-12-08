use super::*;
use lsp_types::{
    DocumentSymbolParams, DocumentSymbolResponse, Hover, HoverContents, HoverParams,
    TextDocumentClientCapabilities, TextDocumentPositionParams,
    request::{DocumentSymbolRequest, HoverRequest},
};

#[test]
fn enum_payload_case_hover_and_document_symbol_include_payload_signature() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch731_enum_payload/main.ko"
        .parse()
        .expect("uri");

    let src = "\
enum class Palette {
    Solo,
    Pair(count: Int, tag: String)
}

fun make(): Palette = Palette.Pair(1, \"ok\")
";
    let caps = lsp_types::ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
            document_symbol: Some(lsp_types::DocumentSymbolClientCapabilities {
                hierarchical_document_symbol_support: Some(true),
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
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    // §731: Hover on `Palette.Pair` must include payload parameters `(count: Int, tag: String)`.
    let pair_use = position_of(src, "Palette.Pair", 0);
    let pair_pos = Position::new(pair_use.line, pair_use.character + "Palette.".len() as u32);
    send_request(
        &client,
        RequestId::from(980_i32),
        HoverRequest::METHOD,
        serde_json::to_value(HoverParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: pair_pos,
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
        text.contains("enum case Pair(count: Int, tag: String): Palette"),
        "expected payload fields in enum case hover, got {text:?}"
    );

    // §732: DocumentSymbol for enum cases must populate `detail` with payload signature / enum name.
    send_request(
        &client,
        RequestId::from(981_i32),
        DocumentSymbolRequest::METHOD,
        serde_json::to_value(DocumentSymbolParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("docSym"),
    );
    let resp: Option<DocumentSymbolResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let DocumentSymbolResponse::Nested(syms) = resp.expect("nested") else {
        panic!("expected nested symbols");
    };
    let palette = syms.iter().find(|s| s.name == "Palette").expect("Palette");
    let children = palette.children.as_ref().expect("children");
    let solo = children.iter().find(|c| c.name == "Solo").expect("Solo");
    assert_eq!(solo.detail.as_deref(), Some("Palette"));
    let pair = children.iter().find(|c| c.name == "Pair").expect("Pair");
    assert_eq!(
        pair.detail.as_deref(),
        Some("(count: Int, tag: String) -> Palette")
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
