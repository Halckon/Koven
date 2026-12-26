use super::*;
use lsp_types::{
    CompletionParams, CompletionResponse, DocumentHighlight, DocumentHighlightKind,
    DocumentHighlightParams, GotoDefinitionResponse, Hover, HoverContents, HoverParams,
    SemanticTokensParams, SemanticTokensResult, SignatureHelp, SignatureHelpParams,
    TextDocumentPositionParams,
    request::{
        Completion, DocumentHighlightRequest, GotoImplementation, HoverRequest,
        SemanticTokensFullRequest, SignatureHelpRequest,
    },
};

#[test]
fn completion_in_for_iterable_excludes_loop_binding_and_resolves_outer_shadowed_receiver() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri_scope: lsp_types::Uri = "file:///batch738_for_scope/scope.ko".parse().expect("uri");

    let scope_src = "\
package p1
class SourceBox(public val count: Int)

fun run(entry: SourceBox): Unit {
    val entries = 0..3
    for (loopItem in loop) {
        val x = loopItem
    }
    for (entry in entr) {
        val y = entry
    }
}
";
    let dot_src = "\
package p1
class SourceBox(public val count: Int)

fun run(entry: SourceBox): Unit {
    for (entry in entry.) {
        val y = entry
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
                {"root": "src", "logicalPath": "p1/scope.ko", "uri": uri_scope.as_str(), "text": scope_src}
            ]
        }}})),
    );
    let _ = receive_diagnostics(&client);

    // 1. Inside `for (loopItem in loop|)`, `loopItem` must NOT be suggested as a completion candidate.
    let loop_anchor = position_of(scope_src, "in loop)", 0);
    let loop_cursor = Position::new(loop_anchor.line, loop_anchor.character + 7);
    send_request(
        &client,
        RequestId::from(1001_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri_scope.clone()),
                position: loop_cursor,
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
        !items.iter().any(|i| i.label == "loopItem"),
        "loop binding `loopItem` must not leak into its own `for` iterable expression, got {items:?}"
    );

    // 2. Inside `for (entry in entr|)`, `entries` must appear.
    let iter_anchor = position_of(scope_src, "in entr)", 0);
    let iter_cursor = Position::new(iter_anchor.line, iter_anchor.character + 7);
    send_request(
        &client,
        RequestId::from(1002_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri_scope.clone()),
                position: iter_cursor,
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
        items.iter().any(|i| i.label == "entries"),
        "expected `entries` in `for` iterable completion, got {items:?}"
    );

    // 3. Open `uri_scope` with `dot_src` overlay and verify `for (entry in entry.|)` resolves outer `SourceBox.count`.
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(
                uri_scope.clone(),
                "koven".to_owned(),
                1,
                dot_src.to_owned(),
            ),
        })
        .expect("open"),
    );
    let _ = receive_diagnostics(&client);

    let dot_anchor = position_of(dot_src, "in entry.)", 0);
    let dot_cursor = Position::new(dot_anchor.line, dot_anchor.character + 9);
    send_request(
        &client,
        RequestId::from(1003_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri_scope.clone()),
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
        items.iter().any(|i| i.label == "count"),
        "expected `SourceBox.count` on `for (entry in entry.|)`, got {items:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn implementation_on_interface_method_includes_by_delegation_clauses() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch739_impl_delegation/main.ko"
        .parse()
        .expect("uri");

    let src = "\
interface Greeter {
    fun greet(): String
}

class Base : Greeter {
    public override fun greet(): String = \"hi\"
}

class Wrapper(val inner: Base) : Greeter by inner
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

    let iface_greet = position_of(src, "greet()", 0);
    let base_greet = position_of(src, "greet()", 1);
    let wrapper_by = position_of(src, "by inner", 0);

    send_request(
        &client,
        RequestId::from(1004_i32),
        GotoImplementation::METHOD,
        serde_json::to_value(TextDocumentPositionParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            position: iface_greet,
        })
        .expect("impl"),
    );
    let resp: Option<GotoDefinitionResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let locs = match resp.expect("expected implementations for `Greeter.greet`") {
        GotoDefinitionResponse::Array(locs) => locs,
        GotoDefinitionResponse::Scalar(loc) => vec![loc],
        other => panic!("unexpected response: {other:?}"),
    };
    let starts: Vec<Position> = locs.iter().map(|l| l.range.start).collect();
    assert!(
        starts.contains(&base_greet),
        "expected `Base.greet` in implementations, got {starts:?}"
    );
    assert!(
        starts.contains(&wrapper_by),
        "expected `Wrapper` `by inner` delegation in implementations, got {starts:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn signature_help_after_qualified_super_interface_resolves_default_method() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch740_super_sig/main.ko".parse().expect("uri");

    let src = "\
interface Greeter {
    fun greet(name: String, count: Int): String = name
}

class Custom : Greeter {
    public override fun greet(name: String, count: Int): String {
        return super<Greeter>.greet(name, 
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
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": src}
            ]
        }}})),
    );
    let _ = receive_diagnostics(&client);

    let anchor = position_of(src, "super<Greeter>.greet(name, ", 0);
    let cursor = Position::new(
        anchor.line,
        anchor.character + "super<Greeter>.greet(name, ".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(1005_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: cursor,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sigHelp"),
    );
    let sig: Option<SignatureHelp> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let sig = sig.expect("expected signatureHelp for `super<Greeter>.greet(`");
    assert_eq!(sig.active_parameter, Some(1));
    assert!(
        sig.signatures[0]
            .label
            .contains("fun greet(name: String, count: Int): String"),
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
fn completion_after_qualified_super_interface_suggests_interface_default_methods() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch741_super_dot/main.ko".parse().expect("uri");

    let src = "\
interface Greeter {
    fun greet(name: String): String = name
    fun ping(): Int = 1
}

class Custom : Greeter {
    public override fun greet(name: String): String {
        return super<Greeter>.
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
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": src}
            ]
        }}})),
    );
    let _ = receive_diagnostics(&client);

    let super_anchor = position_of(src, "super<Greeter>.", 0);
    let cursor = Position::new(
        super_anchor.line,
        super_anchor.character + "super<Greeter>.".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(1009_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: cursor,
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
    let greet = items
        .iter()
        .find(|i| i.label == "greet")
        .unwrap_or_else(|| panic!("expected `greet` after `super<Greeter>.`, got {items:?}"));
    assert_eq!(greet.detail.as_deref(), Some("(name: String) -> String"));
    assert!(
        items.iter().any(|i| i.label == "ping"),
        "expected `ping` after `super<Greeter>.`, got {items:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn completion_and_signature_help_after_non_null_assert_receiver() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch741_nonnull/main.ko".parse().expect("uri");

    let dot_src = "\
class Counter(public val value: Int) {
    public fun add(delta: Int, scale: Int): Int = this.value + delta * scale
}

fun getCounter(): Counter? = Counter(1)

fun run(): Int {
    val x = getCounter()!!.
    return 0
}
";
    let sig_src = "\
class Counter(public val value: Int) {
    public fun add(delta: Int, scale: Int): Int = this.value + delta * scale
}

fun getCounter(): Counter? = Counter(1)

fun run(): Int {
    return getCounter()!!.add(1, 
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

    // 1. Dot completion on `getCounter()!!.|` must resolve `Counter` members (`value`, `add`).
    let dot_anchor = position_of(dot_src, "getCounter()!!.", 0);
    let dot_cursor = Position::new(
        dot_anchor.line,
        dot_anchor.character + "getCounter()!!.".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(1010_i32),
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
        "expected `Counter.add` after `getCounter()!!.`, got {items:?}"
    );
    assert!(
        items.iter().any(|i| i.label == "value"),
        "expected `Counter.value` after `getCounter()!!.`, got {items:?}"
    );

    // 2. Switch to `sig_src` and verify unclosed signatureHelp on `getCounter()!!.add(1, |`.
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

    let sig_anchor = position_of(sig_src, "getCounter()!!.add(1, ", 0);
    let sig_cursor = Position::new(
        sig_anchor.line,
        sig_anchor.character + "getCounter()!!.add(1, ".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(1011_i32),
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
    let sig = sig.expect("expected signatureHelp for `getCounter()!!.add(1, `");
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
fn document_highlight_and_semantic_tokens_mark_indexed_and_nonnull_writes() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch742_indexed_write/main.ko"
        .parse()
        .expect("uri");

    let src = "\
class Counter(public var value: Int) {
    public inout fun bump(): Unit {
        this.value = this.value + 1
    }
}

fun update(inout items: MutableList<Int>, inout counters: MutableList<Counter>): Int {
    items[0] = 42
    counters[0].bump()
    return items[0]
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

    // 1. `items[0] = 42` must classify `items` as WRITE in documentHighlight, while `return items[0]` stays READ.
    let items_write_pos = position_of(src, "items[0] = 42", 0);
    let items_read_pos = position_of(src, "return items[0]", 0);
    let items_read_pos = Position::new(items_read_pos.line, items_read_pos.character + 7);
    send_request(
        &client,
        RequestId::from(1012_i32),
        DocumentHighlightRequest::METHOD,
        serde_json::to_value(DocumentHighlightParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: items_write_pos,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("hl"),
    );
    let highlights: Option<Vec<DocumentHighlight>> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let highlights = highlights.expect("expected highlights for `items`");
    let write_hl = highlights
        .iter()
        .find(|h| h.range.start == items_write_pos)
        .expect("highlight for `items` in `items[0] = 42`");
    assert_eq!(
        write_hl.kind,
        Some(DocumentHighlightKind::WRITE),
        "expected WRITE for `items` in `items[0] = 42`, got {highlights:?}"
    );
    let read_hl = highlights
        .iter()
        .find(|h| h.range.start == items_read_pos)
        .expect("highlight for `items` in `return items[0]`");
    assert_eq!(read_hl.kind, Some(DocumentHighlightKind::READ));

    // 2. `counters[0].bump()` must classify `counters` as WRITE in documentHighlight.
    let counter_write_pos = position_of(src, "counters[0].bump()", 0);
    send_request(
        &client,
        RequestId::from(1013_i32),
        DocumentHighlightRequest::METHOD,
        serde_json::to_value(DocumentHighlightParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: counter_write_pos,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("hl"),
    );
    let highlights: Option<Vec<DocumentHighlight>> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let highlights = highlights.expect("expected highlights for `counters`");
    let counter_hl = highlights
        .iter()
        .find(|h| h.range.start == counter_write_pos)
        .expect("highlight for `counters` in `counters[0].bump()`");
    assert_eq!(
        counter_hl.kind,
        Some(DocumentHighlightKind::WRITE),
        "expected WRITE for `counters` in `counters[0].bump()`, got {highlights:?}"
    );

    // 3. Semantic tokens must also carry MOD_MODIFICATION (1 << 2) on both write sites.
    send_request(
        &client,
        RequestId::from(1014_i32),
        SemanticTokensFullRequest::METHOD,
        serde_json::to_value(SemanticTokensParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("sem"),
    );
    let sem: Option<SemanticTokensResult> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let SemanticTokensResult::Tokens(tokens) = sem.expect("semantic tokens") else {
        panic!("expected full semantic tokens");
    };
    let mut line = 0u32;
    let mut col = 0u32;
    let mut decoded = Vec::new();
    for tok in tokens.data {
        if tok.delta_line > 0 {
            line += tok.delta_line;
            col = tok.delta_start;
        } else {
            col += tok.delta_start;
        }
        decoded.push((Position::new(line, col), tok.token_modifiers_bitset));
    }
    let mod_modification = 1u32 << 2;
    let items_mods = decoded
        .iter()
        .find(|(p, _)| *p == items_write_pos)
        .map(|(_, m)| *m)
        .expect("semantic token for `items` in `items[0] = 42`");
    assert_ne!(
        items_mods & mod_modification,
        0,
        "expected MOD_MODIFICATION on `items` in `items[0] = 42`, got {items_mods:#b}"
    );
    let counter_mods = decoded
        .iter()
        .find(|(p, _)| *p == counter_write_pos)
        .map(|(_, m)| *m)
        .expect("semantic token for `counters` in `counters[0].bump()`");
    assert_ne!(
        counter_mods & mod_modification,
        0,
        "expected MOD_MODIFICATION on `counters` in `counters[0].bump()`, got {counter_mods:#b}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn hover_renders_the_declared_prefix_for_borrow_local_bindings() {
    for keywords in ["borrow val", "borrow var"] {
        assert_borrow_local_hover(keywords);
    }
}

fn assert_borrow_local_hover(keywords: &str) {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch743_borrow_val_hover/main.ko"
        .parse()
        .expect("uri");

    let src = &format!(
        "\
fun view(source: String): borrow String from source = source

fun run(): Unit {{
    val owner = \"kept\"
    {keywords} alias = view(owner)
    println(alias)
}}
"
    );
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

    let alias_use = position_of(src, "println(alias)", 0);
    let alias_pos = Position::new(alias_use.line, alias_use.character + 8);
    send_request(
        &client,
        RequestId::from(1015_i32),
        HoverRequest::METHOD,
        serde_json::to_value(HoverParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: alias_pos,
            },
            work_done_progress_params: Default::default(),
        })
        .expect("hover"),
    );
    let hover: Option<Hover> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let HoverContents::Markup(markup) = hover.expect("expected hover for `alias`").contents else {
        panic!("expected markdown hover");
    };
    assert!(
        markup.value.contains(&format!("{keywords} alias: String")),
        "expected `{keywords} alias: String` in hover, got: {}",
        markup.value
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
