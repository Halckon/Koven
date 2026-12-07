use super::*;
use lsp_types::{
    DocumentHighlight, DocumentHighlightKind, DocumentHighlightParams, TextDocumentPositionParams,
    WorkspaceSymbolParams,
    request::{DocumentHighlightRequest, GotoTypeDefinition, WorkspaceSymbolRequest},
};

#[test]
fn document_highlight_marks_inout_call_arguments_as_write() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///inout_highlight/main.ko".parse().expect("uri");

    let src = "\
class Counter(public var count: Int)

fun bump(inout value: Int): Unit {
    value += 1
}

fun run(): Int {
    var x = 1
    bump(&x)
    var c = Counter(x)
    bump(&c.count)
    return c.count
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

    // 1. `&x` in `bump(&x)` should be highlighted as WRITE.
    let x_inout = position_of(src, "&x)", 0);
    let x_pos = Position::new(x_inout.line, x_inout.character + 1);
    send_request(
        &client,
        RequestId::from(901_i32),
        DocumentHighlightRequest::METHOD,
        serde_json::to_value(DocumentHighlightParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: x_pos,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("highlight x"),
    );
    let highlights: Option<Vec<DocumentHighlight>> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let highlights = highlights.expect("highlights x");
    assert!(
        highlights
            .iter()
            .any(|h| { h.range.start == x_pos && h.kind == Some(DocumentHighlightKind::WRITE) }),
        "expected WRITE highlight on `&x`, got {highlights:?}"
    );

    // 2. `&c.count` in `bump(&c.count)` should mark `count` as WRITE.
    let field_inout = position_of(src, "&c.count)", 0);
    let field_pos = Position::new(field_inout.line, field_inout.character + 3);
    send_request(
        &client,
        RequestId::from(902_i32),
        DocumentHighlightRequest::METHOD,
        serde_json::to_value(DocumentHighlightParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: field_pos,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("highlight count"),
    );
    let field_highlights: Option<Vec<DocumentHighlight>> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let field_highlights = field_highlights.expect("highlights count");
    assert!(
        field_highlights.iter().any(|h| {
            h.range.start == field_pos && h.kind == Some(DocumentHighlightKind::WRITE)
        }),
        "expected WRITE highlight on `&c.count`, got {field_highlights:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn type_definition_unwraps_intrinsic_box_and_rc_containers() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///type_def_intrinsic/main.ko".parse().expect("uri");

    let src = "\
value class Point(public val x: Int)

fun run(cond: Boolean): Int {
    val boxed: Box<Point> = Box(Point(1))
    val shared: Rc<Point>? = if (cond) { Rc(Point(2)) } else { null }
    val b2 = boxed
    val s2 = shared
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
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": src}
            ]
        }}})),
    );
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    let point_decl_pos = position_of(src, "Point", 0);

    for (req_id, needle) in [(903_i32, "val b2 = boxed"), (904_i32, "val s2 = shared")] {
        let anchor = position_of(src, needle, 0);
        let pos = Position::new(anchor.line, anchor.character + 9);
        send_request(
            &client,
            RequestId::from(req_id),
            GotoTypeDefinition::METHOD,
            serde_json::json!({
                "textDocument": { "uri": uri },
                "position": pos,
            }),
        );
        let resp: Option<GotoDefinitionResponse> =
            serde_json::from_value(receive_response(&client).response_result.expect("ok"))
                .expect("resp");
        let Some(GotoDefinitionResponse::Scalar(loc)) = resp else {
            panic!("expected scalar typeDefinition for `{needle}`, got {resp:?}");
        };
        assert_eq!(loc.uri, uri);
        assert_eq!(loc.range.start, point_decl_pos);
    }

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn workspace_symbol_includes_companion_constants_in_typed_and_fallback_modes() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///ws_companion_const/main.ko".parse().expect("uri");

    let valid_src = "\
class Config {
    companion {
        public const val MAX_RETRIES: Int = 3
    }
}

fun main(): Int = Config.MAX_RETRIES
";
    initialize_with_options(
        &client,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": valid_src}
            ]
        }}})),
    );
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    // 1. Typed mode: `workspace/symbol` query for `MAX_RETRIES` should find the companion constant.
    send_request(
        &client,
        RequestId::from(905_i32),
        WorkspaceSymbolRequest::METHOD,
        serde_json::to_value(WorkspaceSymbolParams {
            query: "MAX_RETRIES".to_owned(),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("ws"),
    );
    let ws: Option<Vec<lsp_types::SymbolInformation>> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let ws = ws.expect("ws typed");
    assert!(
        ws.iter().any(|s| {
            s.name == "MAX_RETRIES"
                && s.kind == lsp_types::SymbolKind::CONSTANT
                && s.container_name.as_deref() == Some("Config")
        }),
        "expected companion constant `MAX_RETRIES` in typed workspace/symbol, got {ws:?}"
    );

    // 2. Fallback mode (type error in body): `workspace/symbol` should still find `MAX_RETRIES`.
    let broken_src = valid_src.replace("Config.MAX_RETRIES", "unknownIdent");
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(uri.clone(), "koven".to_owned(), 1, broken_src),
        })
        .expect("didOpen"),
    );
    let _ = receive_diagnostics(&client);

    send_request(
        &client,
        RequestId::from(906_i32),
        WorkspaceSymbolRequest::METHOD,
        serde_json::to_value(WorkspaceSymbolParams {
            query: "MAX_RETRIES".to_owned(),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("ws fallback"),
    );
    let ws_fb: Option<Vec<lsp_types::SymbolInformation>> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let ws_fb = ws_fb.expect("ws fallback");
    assert!(
        ws_fb.iter().any(|s| {
            s.name == "MAX_RETRIES"
                && s.kind == lsp_types::SymbolKind::CONSTANT
                && s.container_name.as_deref() == Some("Config")
        }),
        "expected companion constant `MAX_RETRIES` in fallback workspace/symbol, got {ws_fb:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
