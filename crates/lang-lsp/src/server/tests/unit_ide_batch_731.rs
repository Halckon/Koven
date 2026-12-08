use super::*;
use lsp_types::{
    DocumentSymbolParams, DocumentSymbolResponse, Hover, HoverContents, HoverParams, SignatureHelp,
    SignatureHelpParams, TextDocumentClientCapabilities, TextDocumentPositionParams,
    request::{DocumentSymbolRequest, HoverRequest, SignatureHelpRequest},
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

#[test]
fn signature_help_resolves_package_qualified_companion_and_enum_payload_constructors() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let lib_uri: lsp_types::Uri = "file:///batch734_pkg_qual_sig/lib.ko".parse().expect("uri");
    let app_uri: lsp_types::Uri = "file:///batch734_pkg_qual_sig/app.ko".parse().expect("uri");

    let lib_src = "\
package lib

public class Greeter {
    companion {
        public fun create(name: String): Greeter = Greeter()
    }
}

public enum class Palette {
    Pair(count: Int, tag: String)
}
";
    let app_src = "\
package app

fun test(): Int {
    val g = lib.Greeter.create(
    return 0
}
";
    initialize_with_options(
        &client,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "lib/lib.ko", "uri": lib_uri.as_str(), "text": lib_src},
                {"root": "src", "logicalPath": "app/app.ko", "uri": app_uri.as_str(), "text": app_src}
            ]
        }}})),
    );
    let _ = receive_publications(&client, 2);

    let anchor = position_of(app_src, "lib.Greeter.create(", 0);
    let pos = Position::new(
        anchor.line,
        anchor.character + "lib.Greeter.create(".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(982_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(app_uri.clone()),
                position: pos,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sigHelp"),
    );
    let sig: Option<SignatureHelp> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let sig = sig.expect("expected signatureHelp for `lib.Greeter.create(`");
    assert_eq!(sig.signatures[0].label, "fun create(name: String): Greeter");

    // Also verify package-qualified enum payload constructor `lib.Palette.Pair(`.
    let enum_app_src = "\
package app

fun test(): Int {
    val p = lib.Palette.Pair(
    return 0
}
";
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(
                app_uri.clone(),
                "koven".to_owned(),
                1,
                enum_app_src.to_owned(),
            ),
        })
        .expect("didOpen"),
    );
    let _ = receive_publications(&client, 2);

    let anchor2 = position_of(enum_app_src, "lib.Palette.Pair(", 0);
    let pos2 = Position::new(
        anchor2.line,
        anchor2.character + "lib.Palette.Pair(".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(983_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(app_uri.clone()),
                position: pos2,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sigHelp"),
    );
    let sig2: Option<SignatureHelp> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let sig2 = sig2.expect("expected signatureHelp for `lib.Palette.Pair(`");
    assert_eq!(sig2.signatures[0].label, "Pair(count: Int, tag: String)");

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
