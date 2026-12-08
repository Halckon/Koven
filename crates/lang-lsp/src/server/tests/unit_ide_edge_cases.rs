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

#[test]
fn enum_case_hover_formats_root_enum_and_destructuring_excludes_self_initializer() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///enum_hover_destr/main.ko".parse().expect("uri");

    let src = "\
enum class Palette {
    Gold,
    Silver
}

value class Pair(public val first: Int, public val second: Int)

fun run(own pair: Pair): Int {
    val p = Palette.Gold
    val (first, second) = pair
    val _ = p
    return first + second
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
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": src}
            ]
        }}})),
    );
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    // 1. Hover on `val p = Palette.Gold` should render `val p: Palette`, not `val p: Gold`.
    let p_pos = position_of(src, "val p =", 0);
    let p_pos = Position::new(p_pos.line, p_pos.character + 4);
    send_request(
        &client,
        RequestId::from(821_i32),
        lsp_types::request::HoverRequest::METHOD,
        serde_json::to_value(lsp_types::HoverParams {
            text_document_position_params: lsp_types::TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: p_pos,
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
        hover_text.contains("val p: Palette"),
        "expected `val p: Palette` in hover, got {hover_text:?}"
    );

    // 2. Completion inside `val (first, second) = |pair` must NOT suggest `first` or `second`.
    let anchor = position_of(src, "= pair", 0);
    let cursor = Position::new(anchor.line, anchor.character + 2);
    send_request(
        &client,
        RequestId::from(822_i32),
        lsp_types::request::Completion::METHOD,
        serde_json::to_value(lsp_types::CompletionParams {
            text_document_position: lsp_types::TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: cursor,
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
    let labels: Vec<String> = match comp {
        Some(lsp_types::CompletionResponse::Array(items)) => {
            items.into_iter().map(|i| i.label).collect()
        }
        Some(lsp_types::CompletionResponse::List(list)) => {
            list.items.into_iter().map(|i| i.label).collect()
        }
        None => Vec::new(),
    };
    assert!(
        labels.iter().any(|l| l == "pair"),
        "expected `pair` in scope completion, got {labels:?}"
    );
    assert!(
        !labels.iter().any(|l| l == "first" || l == "second"),
        "must not suggest destructuring bindings inside their own initializer, got {labels:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn completion_formats_enum_payload_constructor_detail_and_snippet() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///enum_payload_comp/main.ko".parse().expect("uri");

    let src = "\
enum class Palette {
    Solo,
    Pair(count: Int, tag: String)
}

fun test(): Int {
    val p = Palette.
    return 0
}
";
    let mut caps = code_action_literal_caps();
    caps.text_document.as_mut().expect("td").completion =
        Some(lsp_types::CompletionClientCapabilities {
            completion_item: Some(lsp_types::CompletionItemCapability {
                snippet_support: Some(true),
                ..Default::default()
            }),
            ..Default::default()
        });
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

    let dot = position_of(src, "Palette.", 0);
    let cursor = Position::new(dot.line, dot.character + 8);
    send_request(
        &client,
        RequestId::from(823_i32),
        lsp_types::request::Completion::METHOD,
        serde_json::to_value(lsp_types::CompletionParams {
            text_document_position: lsp_types::TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: cursor,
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
    let solo = items.iter().find(|i| i.label == "Solo").expect("Solo");
    assert_eq!(solo.detail.as_deref(), Some("Palette"));
    assert_eq!(solo.insert_text, None);

    let pair = items.iter().find(|i| i.label == "Pair").expect("Pair");
    assert_eq!(
        pair.detail.as_deref(),
        Some("(count: Int, tag: String) -> Palette")
    );
    assert_eq!(pair.insert_text.as_deref(), Some("Pair($1)"));
    assert_eq!(
        pair.insert_text_format,
        Some(lsp_types::InsertTextFormat::SNIPPET)
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn hover_renders_method_header_and_highlight_tracks_parenthesized_write() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///method_hover_write/main.ko".parse().expect("uri");

    let src = "\
class Counter(public var value: Int) {
    /// Increment counter by `delta`.
    public fun bump(delta: Int): Int = this.value + delta
}

fun run(): Int {
    var x = 1
    (x) = 2
    val c = Counter(x)
    return c.bump(3)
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
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": src}
            ]
        }}})),
    );
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    // 1. Hover on `c.bump(3)` should show full method header & doc comment, not bare `fun bump`.
    let bump_pos = position_of(src, "bump(3)", 0);
    send_request(
        &client,
        RequestId::from(824_i32),
        lsp_types::request::HoverRequest::METHOD,
        serde_json::to_value(lsp_types::HoverParams {
            text_document_position_params: lsp_types::TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: bump_pos,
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
        hover_text.contains("public fun bump(delta: Int): Int"),
        "expected full method signature in hover, got {hover_text:?}"
    );
    assert!(
        hover_text.contains("Increment counter by `delta`."),
        "expected doc comment in method hover, got {hover_text:?}"
    );

    // 2. DocumentHighlight on `(x) = 2` should classify `x` as WRITE.
    let x_write_pos = position_of(src, "(x) = 2", 0);
    let x_write_pos = Position::new(x_write_pos.line, x_write_pos.character + 1);
    send_request(
        &client,
        RequestId::from(825_i32),
        lsp_types::request::DocumentHighlightRequest::METHOD,
        serde_json::to_value(lsp_types::DocumentHighlightParams {
            text_document_position_params: lsp_types::TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: x_write_pos,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("highlight"),
    );
    let highlights: Option<Vec<lsp_types::DocumentHighlight>> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let highlights = highlights.expect("highlights");
    assert!(
        highlights.iter().any(|h| {
            h.range.start == x_write_pos && h.kind == Some(lsp_types::DocumentHighlightKind::WRITE)
        }),
        "expected WRITE highlight on parenthesized `(x) = 2`, got {highlights:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn completion_and_signature_help_preserve_own_and_inout_parameter_modes() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///param_modes_comp_sig/main.ko".parse().expect("uri");

    let src = "\
fun transfer(own item: String, inout count: Int, borrow tag: String): Int = count

fun test(): Int {
    val x = transfer(\"a\", 
    return 0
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
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": src}
            ]
        }}})),
    );
    let _ = receive_diagnostics(&client);

    // 1. SignatureHelp on `transfer("a", ` should show `own item: String, inout count: Int, tag: String`.
    let sig_anchor = position_of(src, "transfer(\"a\", ", 0);
    let sig_pos = Position::new(sig_anchor.line, sig_anchor.character + 14);
    send_request(
        &client,
        RequestId::from(826_i32),
        lsp_types::request::SignatureHelpRequest::METHOD,
        serde_json::to_value(lsp_types::SignatureHelpParams {
            text_document_position_params: lsp_types::TextDocumentPositionParams {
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
        sig.signatures[0].label,
        "fun transfer(own item: String, inout count: Int, tag: String): Int"
    );

    // 2. Completion detail for `transfer` in a valid file should include `own` and `inout`.
    let valid_src = "\
fun transfer(own item: String, inout count: Int, borrow tag: String): Int = count

fun test(): Int {
    val x = 0
    return x
}
";
    send_notification(
        &client,
        lsp_types::notification::DidOpenTextDocument::METHOD,
        serde_json::to_value(lsp_types::DidOpenTextDocumentParams {
            text_document: lsp_types::TextDocumentItem::new(
                uri.clone(),
                "koven".to_owned(),
                1,
                valid_src.to_owned(),
            ),
        })
        .expect("didOpen"),
    );
    let _ = receive_diagnostics(&client);

    let anchor = position_of(valid_src, "val x = 0", 0);
    let cursor = Position::new(anchor.line, anchor.character + 8);
    send_request(
        &client,
        RequestId::from(827_i32),
        lsp_types::request::Completion::METHOD,
        serde_json::to_value(lsp_types::CompletionParams {
            text_document_position: lsp_types::TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: cursor,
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
    let transfer = items
        .iter()
        .find(|i| i.label == "transfer")
        .expect("transfer");
    assert_eq!(
        transfer.detail.as_deref(),
        Some("(own item: String, inout count: Int, tag: String) -> Int")
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn code_actions_interface_stub_preserves_receiver_mode_and_substitutes_generic_args() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let doc_uri: lsp_types::Uri = "file:///stub_receiver_generic/main.ko"
        .parse()
        .expect("uri");

    let doc_src = "\
interface Boxed<T> {
    inout fun set(value: T): Unit
    own fun unwrap(): T
}

class IntBox : Boxed<Int> {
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

    let impl_pos = position_of(doc_src, "IntBox", 0);
    send_request(
        &client,
        RequestId::from(828_i32),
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
        stub_json.contains("public override inout fun set(value: Int): Unit"),
        "expected `inout` receiver mode and substituted `Int` in generated stub, got {stub_json}"
    );
    assert!(
        stub_json.contains("public override own fun unwrap(): Int"),
        "expected `own` receiver mode and substituted `Int` in generated stub, got {stub_json}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn nullable_function_type_parenthesizes_in_hover_and_skips_invalid_explicit_type_action() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///nullable_fn_type/main.ko".parse().expect("uri");

    let src = "\
fun run(cond: Boolean): Int {
    val f: (Int) -> Int = { x -> x + 1 }
    val cb = if (cond) { f } else { null }
    val _ = cb
    return 0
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
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": src}
            ]
        }}})),
    );
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    // 1. Hover on `cb` should render `((Int) -> Int)?`, not `(Int) -> Int?`.
    let cb_pos = position_of(src, "val cb =", 0);
    let cb_pos = Position::new(cb_pos.line, cb_pos.character + 4);
    send_request(
        &client,
        RequestId::from(829_i32),
        lsp_types::request::HoverRequest::METHOD,
        serde_json::to_value(lsp_types::HoverParams {
            text_document_position_params: lsp_types::TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: cb_pos,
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
        hover_text.contains("val cb: ((Int) -> Int)?"),
        "expected parenthesized nullable function type `((Int) -> Int)?` in hover, got {hover_text:?}"
    );

    // 2. Refactor code action must NOT offer invalid `: (Int) -> Int?` explicit type annotation.
    send_request(
        &client,
        RequestId::from(830_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            range: Range::new(cb_pos, cb_pos),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::REFACTOR_REWRITE]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("refactor ca"),
    );
    let actions: CodeActionResponse =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    assert!(
        actions.is_empty(),
        "must not emit invalid explicit type annotation for nullable function type, got {actions:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn generic_receiver_completion_and_signature_help_substitute_and_deduplicate() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///generic_recv_lsp/main.ko".parse().expect("uri");

    let src = "\
interface Reader<T> {
    fun read(): T
}

class Boxed<U>(public val item: U) : Reader<U> {
    public override fun read(): U = this.item
    public inout fun replaceWith(next: U): Unit {}
    public own fun take(): U = this.item
}

fun test(b: Boxed<Int>): Int {
    val x = b.
    return 0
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
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": src}
            ]
        }}})),
    );
    let _ = receive_diagnostics(&client);

    // 1. Member completion on `b: Boxed<Int>` should substitute `U -> Int` and `T -> Int`.
    let dot = position_of(src, "b.", 0);
    let cursor = Position::new(dot.line, dot.character + 2);
    send_request(
        &client,
        RequestId::from(831_i32),
        lsp_types::request::Completion::METHOD,
        serde_json::to_value(lsp_types::CompletionParams {
            text_document_position: lsp_types::TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: cursor,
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
    let item_field = items.iter().find(|i| i.label == "item").expect("item");
    assert_eq!(item_field.detail.as_deref(), Some("Int"));
    let read_method = items.iter().find(|i| i.label == "read").expect("read");
    assert_eq!(read_method.detail.as_deref(), Some("() -> Int"));
    let replace_method = items
        .iter()
        .find(|i| i.label == "replaceWith")
        .expect("replaceWith");
    assert_eq!(
        replace_method.detail.as_deref(),
        Some("(next: Int) -> Unit")
    );

    // 2. SignatureHelp on `b.replaceWith(`, `b.take(`, and `b.read(`.
    let sig_src = "\
interface Reader<T> {
    fun read(): T
}

class Boxed<U>(public val item: U) : Reader<U> {
    public override fun read(): U = this.item
    public inout fun replaceWith(next: U): Unit {}
    public own fun take(): U = this.item
}

fun test(inout b: Boxed<Int>): Int {
    b.replaceWith(
    return 0
}
";
    send_notification(
        &client,
        lsp_types::notification::DidOpenTextDocument::METHOD,
        serde_json::to_value(lsp_types::DidOpenTextDocumentParams {
            text_document: lsp_types::TextDocumentItem::new(
                uri.clone(),
                "koven".to_owned(),
                1,
                sig_src.to_owned(),
            ),
        })
        .expect("didOpen"),
    );
    let _ = receive_diagnostics(&client);

    let anchor = position_of(sig_src, "b.replaceWith(", 0);
    let pos = Position::new(
        anchor.line,
        anchor.character + "b.replaceWith(".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(832_i32),
        lsp_types::request::SignatureHelpRequest::METHOD,
        serde_json::to_value(lsp_types::SignatureHelpParams {
            text_document_position_params: lsp_types::TextDocumentPositionParams {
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
    let sig = sig.expect("signatureHelp replaceWith");
    assert_eq!(sig.signatures.len(), 1);
    assert_eq!(
        sig.signatures[0].label,
        "inout fun replaceWith(next: Int): Unit"
    );

    // 3. SignatureHelp on overridden interface method `b.read(` must deduplicate and substitute `Int`.
    let read_src = sig_src.replace("b.replaceWith(", "val r = b.read(");
    send_notification(
        &client,
        lsp_types::notification::DidChangeTextDocument::METHOD,
        serde_json::to_value(lsp_types::DidChangeTextDocumentParams {
            text_document: lsp_types::VersionedTextDocumentIdentifier::new(uri.clone(), 3),
            content_changes: vec![lsp_types::TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: read_src.to_owned(),
            }],
        })
        .expect("didChange"),
    );
    let _ = receive_diagnostics(&client);

    let read_anchor = position_of(&read_src, "b.read(", 0);
    let read_pos = Position::new(
        read_anchor.line,
        read_anchor.character + "b.read(".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(833_i32),
        lsp_types::request::SignatureHelpRequest::METHOD,
        serde_json::to_value(lsp_types::SignatureHelpParams {
            text_document_position_params: lsp_types::TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: read_pos,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sigHelp read"),
    );
    let read_sig: Option<lsp_types::SignatureHelp> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let read_sig = read_sig.expect("signatureHelp read");
    assert_eq!(
        read_sig.signatures.len(),
        1,
        "expected deduplicated override signature for `b.read(`, got {:?}",
        read_sig.signatures
    );
    assert_eq!(read_sig.signatures[0].label, "fun read(): Int");

    // 4. SignatureHelp on `own fun take()` should show `own fun take(): Int`.
    let take_src = sig_src.replace("b.replaceWith(", "val t = b.take(");
    send_notification(
        &client,
        lsp_types::notification::DidChangeTextDocument::METHOD,
        serde_json::to_value(lsp_types::DidChangeTextDocumentParams {
            text_document: lsp_types::VersionedTextDocumentIdentifier::new(uri.clone(), 4),
            content_changes: vec![lsp_types::TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: take_src.to_owned(),
            }],
        })
        .expect("didChange"),
    );
    let _ = receive_diagnostics(&client);

    let take_anchor = position_of(&take_src, "b.take(", 0);
    let take_pos = Position::new(
        take_anchor.line,
        take_anchor.character + "b.take(".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(834_i32),
        lsp_types::request::SignatureHelpRequest::METHOD,
        serde_json::to_value(lsp_types::SignatureHelpParams {
            text_document_position_params: lsp_types::TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: take_pos,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sigHelp take"),
    );
    let take_sig: Option<lsp_types::SignatureHelp> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let take_sig = take_sig.expect("signatureHelp take");
    assert_eq!(take_sig.signatures.len(), 1);
    assert_eq!(take_sig.signatures[0].label, "own fun take(): Int");

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
