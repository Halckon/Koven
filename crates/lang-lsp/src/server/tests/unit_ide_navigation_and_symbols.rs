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

#[test]
fn hover_on_generic_field_projection_renders_substituted_concrete_type() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///generic_field_hover/main.ko".parse().expect("uri");

    let src = "\
class Boxed<U>(public val item: U)

fun run(b: Boxed<Int>): Int {
    return b.item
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

    let item_ref = position_of(src, "b.item", 0);
    let pos = Position::new(item_ref.line, item_ref.character + 2);
    send_request(
        &client,
        RequestId::from(907_i32),
        lsp_types::request::HoverRequest::METHOD,
        serde_json::to_value(lsp_types::HoverParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: pos,
            },
            work_done_progress_params: Default::default(),
        })
        .expect("hover"),
    );
    let hover: Option<lsp_types::Hover> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let hover_text = match hover.expect("hover").contents {
        lsp_types::HoverContents::Markup(m) => m.value,
        other => panic!("unexpected hover: {other:?}"),
    };
    assert!(
        hover_text.contains("field item: Int"),
        "expected substituted concrete type `field item: Int` in hover, got {hover_text:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn semantic_tokens_mark_companion_constants_with_static_and_readonly_modifiers() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///semtok_companion_const/main.ko"
        .parse()
        .expect("uri");

    let src = "\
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
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": src}
            ]
        }}})),
    );
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    send_request(
        &client,
        RequestId::from(908_i32),
        lsp_types::request::SemanticTokensFullRequest::METHOD,
        serde_json::to_value(lsp_types::SemanticTokensParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("semtok"),
    );
    let resp: Option<lsp_types::SemanticTokensResult> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let tokens = match resp.expect("semtok") {
        lsp_types::SemanticTokensResult::Tokens(t) => t.data,
        other => panic!("unexpected semtok: {other:?}"),
    };

    let mut decoded = Vec::new();
    let mut line = 0u32;
    let mut col = 0u32;
    for tok in tokens {
        line += tok.delta_line;
        col = if tok.delta_line == 0 {
            col + tok.delta_start
        } else {
            tok.delta_start
        };
        decoded.push((
            line,
            col,
            tok.length,
            tok.token_type,
            tok.token_modifiers_bitset,
        ));
    }

    let mod_readonly = 1u32 << 1;
    let mod_static = 1u32 << 3;
    let decl_pos = position_of(src, "MAX_RETRIES", 0);
    let ref_pos = position_of(src, "MAX_RETRIES", 1);

    let decl_tok = decoded
        .iter()
        .find(|&&(l, c, _, _, _)| l == decl_pos.line && c == decl_pos.character)
        .expect("decl token for MAX_RETRIES");
    assert_eq!(
        decl_tok.4 & (mod_readonly | mod_static),
        mod_readonly | mod_static,
        "expected both READONLY and STATIC on companion constant decl, got {decl_tok:?}"
    );

    let ref_tok = decoded
        .iter()
        .find(|&&(l, c, _, _, _)| l == ref_pos.line && c == ref_pos.character)
        .expect("ref token for MAX_RETRIES");
    assert_eq!(
        ref_tok.4 & (mod_readonly | mod_static),
        mod_readonly | mod_static,
        "expected both READONLY and STATIC on companion constant ref, got {ref_tok:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn rename_succeeds_in_file_using_builtin_display() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///rename_display/main.ko".parse().expect("uri");

    let src = "\
fun <T : Display> show(x: T): String = x.toString()

fun run(): String {
    val item = 42
    return show(item)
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

    let item_pos = position_of(src, "item = 42", 0);
    send_request(
        &client,
        RequestId::from(909_i32),
        lsp_types::request::Rename::METHOD,
        serde_json::to_value(lsp_types::RenameParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: item_pos,
            },
            new_name: "value".to_owned(),
            work_done_progress_params: Default::default(),
        })
        .expect("rename"),
    );
    let resp = receive_response(&client);
    let edit_val = resp
        .response_result
        .expect("expected rename to succeed in file using Display");
    let edit: Option<lsp_types::WorkspaceEdit> = serde_json::from_value(edit_val).expect("edit");
    #[allow(clippy::mutable_key_type)]
    let changes = edit.expect("workspace edit").changes.expect("changes");
    let file_edits = changes.get(&uri).expect("file edits");
    assert_eq!(file_edits.len(), 2, "expected 2 edits, got {file_edits:?}");

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn code_actions_interface_stub_preserves_generic_method_type_parameters() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///stub_generic_method/main.ko".parse().expect("uri");

    let src = "\
interface Mapper {
    fun <U> identity(x: U): U
}

class Impl : Mapper {
}
";
    let caps = lsp_types::ClientCapabilities {
        text_document: Some(lsp_types::TextDocumentClientCapabilities {
            code_action: Some(lsp_types::CodeActionClientCapabilities {
                code_action_literal_support: Some(lsp_types::CodeActionLiteralSupport {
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
        RequestId::from(910_i32),
        lsp_types::request::CodeActionRequest::METHOD,
        serde_json::to_value(lsp_types::CodeActionParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            range: lsp_types::Range::new(impl_pos, impl_pos),
            context: lsp_types::CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![lsp_types::CodeActionKind::QUICKFIX]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("ca"),
    );
    let actions: lsp_types::CodeActionResponse =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let json = serde_json::to_string(&actions).expect("json");
    assert!(
        json.contains("public override fun <U> identity(x: U): U"),
        "expected `<U>` type parameter list in generated interface stub, got {json}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn document_symbols_include_type_detail_for_companion_constants() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///doc_sym_companion_const/main.ko"
        .parse()
        .expect("uri");

    let src = "\
class Config {
    companion {
        public const val MAX_RETRIES: Int = 3
    }
}

fun main(): Int = Config.MAX_RETRIES
";
    let caps = lsp_types::ClientCapabilities {
        text_document: Some(lsp_types::TextDocumentClientCapabilities {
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

    send_request(
        &client,
        RequestId::from(911_i32),
        lsp_types::request::DocumentSymbolRequest::METHOD,
        serde_json::to_value(lsp_types::DocumentSymbolParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("docSym"),
    );
    let resp: Option<lsp_types::DocumentSymbolResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let nested = match resp.expect("docSym") {
        lsp_types::DocumentSymbolResponse::Nested(syms) => syms,
        other => panic!("expected nested DocumentSymbol, got {other:?}"),
    };
    let config = nested.iter().find(|s| s.name == "Config").expect("Config");
    let max_retries = config
        .children
        .as_ref()
        .expect("children")
        .iter()
        .find(|c| c.name == "MAX_RETRIES")
        .expect("MAX_RETRIES");
    assert_eq!(max_retries.kind, lsp_types::SymbolKind::CONSTANT);
    assert_eq!(
        max_retries.detail.as_deref(),
        Some("Int"),
        "expected type detail `Int` for companion constant, got {max_retries:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn signature_help_on_complete_generic_method_call_substitutes_type_arguments() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///sig_complete_generic/main.ko".parse().expect("uri");

    let src = "\
class Boxed<U>(public val item: U) {
    public inout fun replaceWith(next: U): Unit {}
}

fun test(inout b: Boxed<Int>): Int {
    b.replaceWith(42)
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

    let anchor = position_of(src, "b.replaceWith(42)", 0);
    let pos = Position::new(
        anchor.line,
        anchor.character + "b.replaceWith(".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(912_i32),
        lsp_types::request::SignatureHelpRequest::METHOD,
        serde_json::to_value(lsp_types::SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: pos,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sigHelp"),
    );
    let sig: Option<lsp_types::SignatureHelp> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let sig = sig.expect("signatureHelp");
    assert_eq!(
        sig.signatures[0].label, "inout fun replaceWith(next: Int): Unit",
        "expected substituted concrete type `Int` on complete generic method call, got {:?}",
        sig.signatures
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn bounded_type_parameter_supports_member_completion_signature_help_and_type_definition() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///bounded_tp_lsp/main.ko".parse().expect("uri");

    let valid_src = "\
interface Reader<T> {
    fun read(fallback: T): T
}

fun <R : Reader<Int>> useReader(r: R): Int {
    return r.read(1)
}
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

    // 1. Go-to-typeDefinition on `r` in `r.read(1)` should jump to `interface Reader`.
    let reader_decl_pos = position_of(valid_src, "Reader", 0);
    let r_pos = position_of(valid_src, "r.read(1)", 0);
    send_request(
        &client,
        RequestId::from(913_i32),
        GotoTypeDefinition::METHOD,
        serde_json::json!({
            "textDocument": { "uri": uri },
            "position": r_pos,
        }),
    );
    let td: Option<GotoDefinitionResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let Some(GotoDefinitionResponse::Scalar(loc)) = td else {
        panic!("expected scalar typeDefinition to Reader for bounded type param `r`, got {td:?}");
    };
    assert_eq!(loc.uri, uri);
    assert_eq!(loc.range.start, reader_decl_pos);

    // 2. SignatureHelp on complete `r.read(1)` should substitute `T -> Int`.
    let sig_pos = Position::new(r_pos.line, r_pos.character + "r.read(".len() as u32);
    send_request(
        &client,
        RequestId::from(914_i32),
        lsp_types::request::SignatureHelpRequest::METHOD,
        serde_json::to_value(lsp_types::SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: sig_pos,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sigHelp"),
    );
    let sig: Option<lsp_types::SignatureHelp> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let sig = sig.expect("signatureHelp");
    assert_eq!(
        sig.signatures[0].label, "fun read(fallback: Int): Int",
        "expected substituted interface bound signature on `r.read(1)`, got {:?}",
        sig.signatures
    );

    // 3. Dot-completion on `r.` should suggest `read` with substituted detail `(fallback: Int) -> Int`.
    let dot_src = valid_src.replace("return r.read(1)", "val x = r.\n    return 0");
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(
                uri.clone(),
                "koven".to_owned(),
                1,
                dot_src.clone(),
            ),
        })
        .expect("didOpen"),
    );
    let _ = receive_diagnostics(&client);

    let dot_anchor = position_of(&dot_src, "r.", 0);
    let dot_pos = Position::new(dot_anchor.line, dot_anchor.character + 2);
    send_request(
        &client,
        RequestId::from(915_i32),
        lsp_types::request::Completion::METHOD,
        serde_json::to_value(lsp_types::CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: dot_pos,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("completion"),
    );
    let comp: Option<lsp_types::CompletionResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let items = match comp {
        Some(lsp_types::CompletionResponse::Array(items)) => items,
        Some(lsp_types::CompletionResponse::List(list)) => list.items,
        None => Vec::new(),
    };
    let read_item = items
        .iter()
        .find(|i| i.label == "read")
        .expect("expected `read` completion on bounded type parameter `r.`");
    assert_eq!(
        read_item.detail.as_deref(),
        Some("(fallback: Int) -> Int"),
        "expected substituted detail on bounded type parameter method, got {read_item:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn code_actions_interface_stub_inserts_leading_newline_in_single_line_empty_body() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///stub_single_line_body/main.ko"
        .parse()
        .expect("uri");

    let src = "\
interface Greet {
    fun hello(): Int
}

class Impl : Greet {}
";
    let caps = lsp_types::ClientCapabilities {
        text_document: Some(lsp_types::TextDocumentClientCapabilities {
            code_action: Some(lsp_types::CodeActionClientCapabilities {
                code_action_literal_support: Some(lsp_types::CodeActionLiteralSupport {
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
        RequestId::from(916_i32),
        lsp_types::request::CodeActionRequest::METHOD,
        serde_json::to_value(lsp_types::CodeActionParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            range: lsp_types::Range::new(impl_pos, impl_pos),
            context: lsp_types::CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![lsp_types::CodeActionKind::QUICKFIX]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("ca"),
    );
    let actions: lsp_types::CodeActionResponse =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let json = serde_json::to_string(&actions).expect("json");
    assert!(
        json.contains("\\n    public override fun hello(): Int { error(\\\"TODO\\\") }\\n"),
        "expected leading and trailing newline when inserting stub into single-line `{{}}`, got {json}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
