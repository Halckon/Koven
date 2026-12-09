use super::*;
use lsp_types::{
    CompletionParams, CompletionResponse, DocumentSymbolParams, DocumentSymbolResponse,
    SignatureHelp, SignatureHelpParams, SymbolKind, TextDocumentPositionParams,
    request::{Completion, DocumentSymbolRequest, SignatureHelpRequest},
};

#[test]
fn completion_and_signature_help_after_parenthesized_receiver_following_keyword() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch744_paren_kw/main.ko".parse().expect("uri");

    let dot_src = "\
class Counter(public val value: Int) {
    public fun add(delta: Int, scale: Int): Int = this.value + delta * scale
}

fun run(box: Counter): Int {
    return (box).
}
";
    let sig_src = "\
class Counter(public val value: Int) {
    public fun add(delta: Int, scale: Int): Int = this.value + delta * scale
}

fun run(box: Counter): Int {
    return (box).add(1, 
}
";
    initialize_with_options(
        &client,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": dot_src}
            ]
        }}})),
    );
    let _ = receive_diagnostics(&client);

    // 1. `return (box).|` must not swallow `return` into the receiver span; must suggest `Counter.add` and `Counter.value`.
    let dot_anchor = position_of(dot_src, "return (box).", 0);
    let dot_cursor = Position::new(
        dot_anchor.line,
        dot_anchor.character + "return (box).".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(1020_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: dot_cursor,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("comp"),
    );
    let comp: Option<CompletionResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let items = match comp {
        Some(CompletionResponse::Array(items)) => items,
        Some(CompletionResponse::List(list)) => list.items,
        None => Vec::new(),
    };
    assert!(
        items.iter().any(|i| i.label == "add"),
        "expected `Counter.add` after `return (box).`, got {items:?}"
    );
    assert!(
        items.iter().any(|i| i.label == "value"),
        "expected `Counter.value` after `return (box).`, got {items:?}"
    );

    // 2. `return (box).add(1, |` must resolve `Counter.add` signatureHelp with active parameter 1.
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(
                uri.clone(),
                "koven".to_owned(),
                1,
                sig_src.to_owned(),
            ),
        })
        .expect("open"),
    );
    let _ = receive_diagnostics(&client);

    let sig_anchor = position_of(sig_src, "return (box).add(1, ", 0);
    let sig_cursor = Position::new(
        sig_anchor.line,
        sig_anchor.character + "return (box).add(1, ".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(1021_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: sig_cursor,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sigHelp"),
    );
    let sig: Option<SignatureHelp> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let sig = sig.expect("expected signatureHelp for `return (box).add(1, `");
    assert_eq!(sig.active_parameter, Some(1));
    assert!(
        sig.signatures[0]
            .label
            .contains("fun add(delta: Int, scale: Int): Int"),
        "unexpected signature: {:?}",
        sig.signatures
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn completion_and_signature_help_after_this_in_expected_type_position() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch745_this_ret/main.ko".parse().expect("uri");

    let dot_src = "\
class Boxed(public val count: Int) {
    private fun helper(delta: Int, scale: Int): Int = this.count + delta * scale

    public fun compute(): Int {
        return this.
    }
}
";
    let sig_src = "\
class Boxed(public val count: Int) {
    private fun helper(delta: Int, scale: Int): Int = this.count + delta * scale

    public fun compute(): Int {
        return this.helper(1, 
    }
}
";
    initialize_with_options(
        &client,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": dot_src}
            ]
        }}})),
    );
    let _ = receive_diagnostics(&client);

    // 1. `return this.|` inside `compute(): Int` must still suggest `Boxed` members including private `helper` and `count`.
    let dot_anchor = position_of(dot_src, "return this.", 0);
    let dot_cursor = Position::new(
        dot_anchor.line,
        dot_anchor.character + "return this.".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(1022_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: dot_cursor,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("comp"),
    );
    let comp: Option<CompletionResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let items = match comp {
        Some(CompletionResponse::Array(items)) => items,
        Some(CompletionResponse::List(list)) => list.items,
        None => Vec::new(),
    };
    assert!(
        items.iter().any(|i| i.label == "helper"),
        "expected `Boxed.helper` after `return this.`, got {items:?}"
    );
    assert!(
        items.iter().any(|i| i.label == "count"),
        "expected `Boxed.count` after `return this.`, got {items:?}"
    );

    // 2. `return this.helper(1, |` must resolve `Boxed.helper` signatureHelp with active parameter 1.
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(
                uri.clone(),
                "koven".to_owned(),
                1,
                sig_src.to_owned(),
            ),
        })
        .expect("open"),
    );
    let _ = receive_diagnostics(&client);

    let sig_anchor = position_of(sig_src, "return this.helper(1, ", 0);
    let sig_cursor = Position::new(
        sig_anchor.line,
        sig_anchor.character + "return this.helper(1, ".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(1023_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: sig_cursor,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sigHelp"),
    );
    let sig: Option<SignatureHelp> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let sig = sig.expect("expected signatureHelp for `return this.helper(1, `");
    assert_eq!(sig.active_parameter, Some(1));
    assert!(
        sig.signatures[0]
            .label
            .contains("fun helper(delta: Int, scale: Int): Int"),
        "unexpected signature: {:?}",
        sig.signatures
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn document_symbols_include_deinit_in_typed_and_fallback_modes() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch746_deinit_sym/main.ko".parse().expect("uri");

    let valid_src = "\
class Resource(public val id: Int) {
    deinit() {
        val _ = this.id
    }

    public fun touch(): Unit {}
}
";
    let fallback_src = "\
class Resource(public val id: Int) {
    deinit() {
        val _ = this.id
    }

    public fun touch(): Unit {
        missing_symbol()
    }
}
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
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": valid_src}
            ]
        }}})),
    );
    let _ = receive_diagnostics(&client);

    // 1. Typed mode: `deinit` must appear under `Resource` with `SymbolKind::METHOD` and `() -> Unit` detail.
    send_request(
        &client,
        RequestId::from(1024_i32),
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
    let DocumentSymbolResponse::Nested(syms) = resp.expect("symbols") else {
        panic!("expected nested DocumentSymbol response");
    };
    let resource = syms
        .iter()
        .find(|s| s.name == "Resource")
        .expect("Resource");
    let children = resource.children.as_deref().unwrap_or(&[]);
    let deinit = children
        .iter()
        .find(|c| c.name == "deinit")
        .unwrap_or_else(|| panic!("expected `deinit` in typed documentSymbol, got {children:?}"));
    assert_eq!(deinit.kind, SymbolKind::METHOD);
    assert_eq!(deinit.detail.as_deref(), Some("() -> Unit"));
    assert_eq!(
        deinit.selection_range.start,
        position_of(valid_src, "deinit", 0)
    );
    assert!(deinit.range.end.line > deinit.selection_range.start.line);

    // 2. AST fallback mode (name resolution error -> `typed` is `None`): `deinit` must still appear.
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(
                uri.clone(),
                "koven".to_owned(),
                1,
                fallback_src.to_owned(),
            ),
        })
        .expect("open"),
    );
    let _ = receive_diagnostics(&client);

    send_request(
        &client,
        RequestId::from(1025_i32),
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
    let DocumentSymbolResponse::Nested(syms) = resp.expect("symbols") else {
        panic!("expected nested DocumentSymbol response");
    };
    let resource = syms
        .iter()
        .find(|s| s.name == "Resource")
        .expect("Resource");
    let children = resource.children.as_deref().unwrap_or(&[]);
    let deinit = children
        .iter()
        .find(|c| c.name == "deinit")
        .unwrap_or_else(|| {
            panic!("expected `deinit` in AST fallback documentSymbol, got {children:?}")
        });
    assert_eq!(deinit.kind, SymbolKind::METHOD);
    assert_eq!(
        deinit.selection_range.start,
        position_of(fallback_src, "deinit", 0)
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn completion_and_signature_help_after_constructor_call_in_expected_type_position() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch747_ctor_ret/main.ko".parse().expect("uri");

    let dot_src = "\
class Counter(public val value: Int) {
    public fun add(delta: Int, scale: Int): Int = this.value + delta * scale
}

fun run(): Int {
    return Counter(1).
}
";
    let sig_src = "\
class Counter(public val value: Int) {
    public fun add(delta: Int, scale: Int): Int = this.value + delta * scale
}

fun run(): Int {
    return Counter(1).add(1, 
}
";
    initialize_with_options(
        &client,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": dot_src}
            ]
        }}})),
    );
    let _ = receive_diagnostics(&client);

    // 1. `return Counter(1).|` inside `fun run(): Int` must recover `Counter` from `typed.constructions()`.
    let dot_anchor = position_of(dot_src, "return Counter(1).", 0);
    let dot_cursor = Position::new(
        dot_anchor.line,
        dot_anchor.character + "return Counter(1).".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(1026_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: dot_cursor,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("comp"),
    );
    let comp: Option<CompletionResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let items = match comp {
        Some(CompletionResponse::Array(items)) => items,
        Some(CompletionResponse::List(list)) => list.items,
        None => Vec::new(),
    };
    assert!(
        items.iter().any(|i| i.label == "add"),
        "expected `Counter.add` after `return Counter(1).`, got {items:?}"
    );
    assert!(
        items.iter().any(|i| i.label == "value"),
        "expected `Counter.value` after `return Counter(1).`, got {items:?}"
    );

    // 2. `return Counter(1).add(1, |` must resolve `Counter.add` signatureHelp with active parameter 1.
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(
                uri.clone(),
                "koven".to_owned(),
                1,
                sig_src.to_owned(),
            ),
        })
        .expect("open"),
    );
    let _ = receive_diagnostics(&client);

    let sig_anchor = position_of(sig_src, "return Counter(1).add(1, ", 0);
    let sig_cursor = Position::new(
        sig_anchor.line,
        sig_anchor.character + "return Counter(1).add(1, ".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(1027_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: sig_cursor,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sigHelp"),
    );
    let sig: Option<SignatureHelp> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let sig = sig.expect("expected signatureHelp for `return Counter(1).add(1, `");
    assert_eq!(sig.active_parameter, Some(1));
    assert!(
        sig.signatures[0]
            .label
            .contains("fun add(delta: Int, scale: Int): Int"),
        "unexpected signature: {:?}",
        sig.signatures
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn signature_help_supports_function_typed_params_locals_and_fields() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch748_fn_val_sig/main.ko".parse().expect("uri");

    let complete_src = "\
class Holder<T>(public val handler: (Int, T) -> Boolean)

fun apply(f: (Int, String) -> Int): Int {
    return f(1, \"hi\")
}
";
    let local_incomplete_src = "\
class Holder<T>(public val handler: (Int, T) -> Boolean)

fun apply(f: (Int, String) -> Int): Int {
    val cb: (Int, String) -> Int = f
    return cb(1, 
}
";
    let field_incomplete_src = "\
class Holder<T>(public val handler: (Int, T) -> Boolean)

fun run(holder: Holder<String>): Boolean {
    return holder.handler(1, 
}
";
    initialize_with_options(
        &client,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": complete_src}
            ]
        }}})),
    );
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    // 1. Complete call `f(1, "hi")` on function-typed parameter `f`.
    let anchor1 = position_of(complete_src, "f(1, ", 0);
    let cursor1 = Position::new(anchor1.line, anchor1.character + "f(1, ".len() as u32);
    send_request(
        &client,
        RequestId::from(1028_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: cursor1,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sig1"),
    );
    let sig1: Option<SignatureHelp> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let sig1 = sig1.expect("expected signatureHelp for function-typed param `f(1, \"hi\")`");
    assert_eq!(sig1.active_parameter, Some(1));
    assert!(
        sig1.signatures[0].label.contains("(Int, String) -> Int"),
        "unexpected sig1: {:?}",
        sig1.signatures
    );

    // 2. Incomplete call `cb(1, |` on function-typed local `cb`.
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(
                uri.clone(),
                "koven".to_owned(),
                1,
                local_incomplete_src.to_owned(),
            ),
        })
        .expect("open1"),
    );
    let _ = receive_diagnostics(&client);

    let anchor2 = position_of(local_incomplete_src, "cb(1, ", 0);
    let cursor2 = Position::new(anchor2.line, anchor2.character + "cb(1, ".len() as u32);
    send_request(
        &client,
        RequestId::from(1029_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: cursor2,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sig2"),
    );
    let sig2: Option<SignatureHelp> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let sig2 = sig2.expect("expected signatureHelp for function-typed local `cb(1, `");
    assert_eq!(sig2.active_parameter, Some(1));
    assert!(
        sig2.signatures[0].label.contains("(Int, String) -> Int"),
        "unexpected sig2: {:?}",
        sig2.signatures
    );

    // 3. Incomplete dot-call `holder.handler(1, |` on generic field `handler: (Int, T) -> Boolean` with `T = String`.
    send_notification(
        &client,
        DidChangeTextDocument::METHOD,
        serde_json::to_value(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier::new(uri.clone(), 2),
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: field_incomplete_src.to_owned(),
            }],
        })
        .expect("change2"),
    );
    let _ = receive_diagnostics(&client);

    let anchor3 = position_of(field_incomplete_src, "holder.handler(1, ", 0);
    let cursor3 = Position::new(
        anchor3.line,
        anchor3.character + "holder.handler(1, ".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(1030_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: cursor3,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sig3"),
    );
    let sig3: Option<SignatureHelp> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let sig3 =
        sig3.expect("expected signatureHelp for generic function-typed field `holder.handler(1, `");
    assert_eq!(sig3.active_parameter, Some(1));
    assert!(
        sig3.signatures[0]
            .label
            .contains("(Int, String) -> Boolean"),
        "unexpected sig3: {:?}",
        sig3.signatures
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn completion_and_signature_help_after_indexed_receiver_in_expected_type_position() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch749_index_ret/main.ko".parse().expect("uri");

    let dot_src = "\
class Counter(public val value: Int) {
    public fun add(delta: Int, scale: Int): Int = this.value + delta * scale
}

fun run(items: List<Counter>): Int {
    return items[0].
}
";
    let sig_src = "\
class Counter(public val value: Int) {
    public fun add(delta: Int, scale: Int): Int = this.value + delta * scale
}

fun run(items: List<Counter>): Int {
    return items[0].add(1, 
}
";
    initialize_with_options(
        &client,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": dot_src}
            ]
        }}})),
    );
    let _ = receive_diagnostics(&client);

    // 1. `return items[0].|` inside `fun run(items: List<Counter>): Int` must recover `Counter`.
    let dot_anchor = position_of(dot_src, "return items[0].", 0);
    let dot_cursor = Position::new(
        dot_anchor.line,
        dot_anchor.character + "return items[0].".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(1031_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: dot_cursor,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("comp"),
    );
    let comp: Option<CompletionResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let items = match comp {
        Some(CompletionResponse::Array(items)) => items,
        Some(CompletionResponse::List(list)) => list.items,
        None => Vec::new(),
    };
    assert!(
        items.iter().any(|i| i.label == "add"),
        "expected `Counter.add` after `return items[0].`, got {items:?}"
    );
    assert!(
        items.iter().any(|i| i.label == "value"),
        "expected `Counter.value` after `return items[0].`, got {items:?}"
    );

    // 2. `return items[0].add(1, |` must resolve `Counter.add` signatureHelp with active parameter 1.
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(
                uri.clone(),
                "koven".to_owned(),
                1,
                sig_src.to_owned(),
            ),
        })
        .expect("open"),
    );
    let _ = receive_diagnostics(&client);

    let sig_anchor = position_of(sig_src, "return items[0].add(1, ", 0);
    let sig_cursor = Position::new(
        sig_anchor.line,
        sig_anchor.character + "return items[0].add(1, ".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(1032_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: sig_cursor,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sigHelp"),
    );
    let sig: Option<SignatureHelp> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let sig = sig.expect("expected signatureHelp for `return items[0].add(1, `");
    assert_eq!(sig.active_parameter, Some(1));
    assert!(
        sig.signatures[0]
            .label
            .contains("fun add(delta: Int, scale: Int): Int"),
        "unexpected signature: {:?}",
        sig.signatures
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
