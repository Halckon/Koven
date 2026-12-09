use super::*;
use lsp_types::{
    CodeActionClientCapabilities, CodeActionContext, CodeActionKind, CodeActionLiteralSupport,
    CodeActionParams, CodeActionResponse, CompletionParams, CompletionResponse, DocumentHighlight,
    DocumentHighlightKind, DocumentHighlightParams, DocumentSymbolParams, DocumentSymbolResponse,
    GotoDefinitionResponse, Hover, HoverContents, HoverParams, Range, SemanticTokensParams,
    SemanticTokensResult, SignatureHelp, SignatureHelpParams, TextDocumentClientCapabilities,
    TextDocumentPositionParams,
    request::{
        CodeActionRequest, Completion, DocumentHighlightRequest, DocumentSymbolRequest,
        GotoImplementation, HoverRequest, SemanticTokensFullRequest, SignatureHelpRequest,
    },
};

#[test]
fn implementations_filters_interface_method_by_substituted_signature_and_excludes_unrelated_overloads()
 {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch724_impl_overload/main.ko"
        .parse()
        .expect("uri");

    let src = "\
interface Formatter {
    fun format(text: String): Int = 1
    fun format(number: Int): Int
}

class Impl : Formatter {
    public override fun format(number: Int): Int = number
}

interface Boxer<T> {
    fun put(value: T): Unit
}

class IntBox : Boxer<Int> {
    public override fun put(value: Int): Unit {}
    public fun put(label: String): Unit {}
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

    // 1. `Formatter.format(text: String)` is NOT overridden by `Impl.format(number: Int)`.
    let format_str_pos = position_of(src, "format", 0);
    send_request(
        &client,
        RequestId::from(950_i32),
        GotoImplementation::METHOD,
        serde_json::to_value(TextDocumentPositionParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            position: format_str_pos,
        })
        .expect("params"),
    );
    let resp: Option<GotoDefinitionResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    assert!(
        resp.is_none(),
        "expected no implementations for non-overridden `format(text: String)`, got {resp:?}"
    );

    // 2. `Formatter.format(number: Int)` jumps only to `Impl.format(number: Int)`.
    let format_int_pos = position_of(src, "format", 1);
    send_request(
        &client,
        RequestId::from(951_i32),
        GotoImplementation::METHOD,
        serde_json::to_value(TextDocumentPositionParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            position: format_int_pos,
        })
        .expect("params"),
    );
    let resp: Option<GotoDefinitionResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let expected_impl_format = position_of(src, "format", 2);
    let locs = match resp.expect("expected implementation") {
        GotoDefinitionResponse::Array(locs) => locs,
        GotoDefinitionResponse::Scalar(loc) => vec![loc],
        other => panic!("unexpected response: {other:?}"),
    };
    assert_eq!(locs.len(), 1);
    assert_eq!(locs[0].range.start, expected_impl_format);

    // 3. Generic `Boxer<T>.put(value: T)` jumps only to `IntBox.put(value: Int)`, NOT `IntBox.put(label: String)`.
    let boxer_put_pos = position_of(src, "put", 0);
    send_request(
        &client,
        RequestId::from(952_i32),
        GotoImplementation::METHOD,
        serde_json::to_value(TextDocumentPositionParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            position: boxer_put_pos,
        })
        .expect("params"),
    );
    let resp: Option<GotoDefinitionResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let expected_intbox_put = position_of(src, "put", 1);
    let locs = match resp.expect("expected implementation") {
        GotoDefinitionResponse::Array(locs) => locs,
        GotoDefinitionResponse::Scalar(loc) => vec![loc],
        other => panic!("unexpected response: {other:?}"),
    };
    assert_eq!(
        locs.len(),
        1,
        "expected only `put(value: Int)`, got {locs:?}"
    );
    assert_eq!(locs[0].range.start, expected_intbox_put);

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn document_symbol_populates_inferred_detail_for_unannotated_top_level_const_val() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch725_const_doc_sym/main.ko"
        .parse()
        .expect("uri");

    let src = "\
const val ANSWER = 42
const val GREETING = \"hi\"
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
        RequestId::from(953_i32),
        DocumentSymbolRequest::METHOD,
        serde_json::to_value(DocumentSymbolParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("params"),
    );
    let resp: Option<DocumentSymbolResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let DocumentSymbolResponse::Nested(syms) = resp.expect("nested symbols") else {
        panic!("expected nested document symbols");
    };
    let answer = syms.iter().find(|s| s.name == "ANSWER").expect("ANSWER");
    assert_eq!(answer.detail.as_deref(), Some("Int"));
    let greeting = syms
        .iter()
        .find(|s| s.name == "GREETING")
        .expect("GREETING");
    assert_eq!(greeting.detail.as_deref(), Some("String"));

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn completion_populates_inferred_detail_for_unannotated_top_level_const_val() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch726_const_comp/main.ko".parse().expect("uri");

    let src = "\
const val ANSWER = 42

fun main(): Int {
    val x = ANS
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
    let _ = receive_diagnostics(&client);

    let anchor = position_of(src, "= ANS", 0);
    let cursor = Position::new(anchor.line, anchor.character + 5);
    send_request(
        &client,
        RequestId::from(954_i32),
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
        .expect("params"),
    );
    let comp: Option<CompletionResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let items = match comp {
        Some(CompletionResponse::Array(items)) => items,
        Some(CompletionResponse::List(list)) => list.items,
        None => Vec::new(),
    };
    let answer = items.iter().find(|i| i.label == "ANSWER").expect("ANSWER");
    assert_eq!(answer.detail.as_deref(), Some("Int"));

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn code_actions_interface_stub_generates_missing_overloaded_methods() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch727_overload_stub/main.ko"
        .parse()
        .expect("uri");

    let src = "\
interface Formatter {
    fun format(text: String): Int
    fun format(number: Int): Int
}

class Partial : Formatter {
    public override fun format(number: Int): Int = number
}

class Empty : Formatter {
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

    // 1. `Partial` already overrides `format(number: Int)` and only needs `format(text: String)`.
    let partial_pos = position_of(src, "Partial", 0);
    send_request(
        &client,
        RequestId::from(960_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            range: Range::new(partial_pos, partial_pos),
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
        json.contains("public override fun format(text: String): Int"),
        "expected missing overload stub `format(text: String)`, got {json}"
    );
    assert!(
        !json.contains("format(number: Int)"),
        "must not regenerate already implemented `format(number: Int)`, got {json}"
    );

    // 2. `Empty` needs BOTH overloads.
    let empty_pos = position_of(src, "Empty", 0);
    send_request(
        &client,
        RequestId::from(961_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            range: Range::new(empty_pos, empty_pos),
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
        json.contains("public override fun format(text: String): Int")
            && json.contains("public override fun format(number: Int): Int"),
        "expected both overload stubs for `Empty`, got {json}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn signature_help_complete_call_keeps_non_overridden_interface_default_overloads() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch729_complete_sig_overload/main.ko"
        .parse()
        .expect("uri");

    let src = "\
interface Formatter {
    fun format(text: String): Int = 1
}

class Impl : Formatter {
    public fun format(number: Int): Int = number
}

fun test(implObj: Impl): Int = implObj.format(42)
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

    let anchor = position_of(src, "implObj.format(", 0);
    let pos = Position::new(
        anchor.line,
        anchor.character + "implObj.format(".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(964_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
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
    let labels: Vec<String> = sig
        .expect("signatureHelp")
        .signatures
        .into_iter()
        .map(|s| s.label)
        .collect();
    assert!(
        labels.iter().any(|l| l == "fun format(number: Int): Int"),
        "expected class overload `format(number: Int)` in {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l == "fun format(text: String): Int"),
        "expected non-overridden interface overload `format(text: String)` in {labels:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn hover_on_type_parameter_renders_declared_bound_without_redundant_self_type() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch729_tp_hover/main.ko".parse().expect("uri");

    let src = "\
class Box<T : Display, U : Copyable, V>(public val a: T, public val b: U, public val c: V)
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

    for (req_id, needle, expected, forbidden) in [
        (970_i32, "T :", "type param T : Display", "type param T: T"),
        (971_i32, "U :", "type param U : Copyable", "type param U: U"),
        (972_i32, "V>", "type param V\n", "type param V: V"),
    ] {
        let pos = position_of(src, needle, 0);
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
        assert!(
            !text.contains(forbidden),
            "must not contain `{forbidden}` in hover for `{needle}`, got {text:?}"
        );
    }

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn inout_method_receiver_is_classified_as_write_in_document_highlight_and_semantic_tokens() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch730_inout_recv_write/main.ko"
        .parse()
        .expect("uri");

    let src = "\
class Counter(public var value: Int) {
    public inout fun bump(delta: Int): Unit {
        this.value = this.value + delta
    }
}

fun run(): Int {
    var c = Counter(1)
    c.bump(2)
    return c.value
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

    let bump_recv = position_of(src, "c.bump(2)", 0);
    let read_recv = position_of(src, "c.value", 0);
    send_request(
        &client,
        RequestId::from(973_i32),
        DocumentHighlightRequest::METHOD,
        serde_json::to_value(DocumentHighlightParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: bump_recv,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("hl"),
    );
    let highlights: Option<Vec<DocumentHighlight>> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let highlights = highlights.expect("highlights");
    assert!(
        highlights
            .iter()
            .any(|h| h.range.start == bump_recv && h.kind == Some(DocumentHighlightKind::WRITE)),
        "expected WRITE highlight on `c` in `c.bump(2)`, got {highlights:?}"
    );
    assert!(
        highlights
            .iter()
            .any(|h| h.range.start == read_recv && h.kind == Some(DocumentHighlightKind::READ)),
        "expected READ highlight on `c` in `c.value`, got {highlights:?}"
    );

    send_request(
        &client,
        RequestId::from(974_i32),
        SemanticTokensFullRequest::METHOD,
        serde_json::to_value(SemanticTokensParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("st"),
    );
    let resp: Option<SemanticTokensResult> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let SemanticTokensResult::Tokens(tokens) = resp.expect("tokens") else {
        panic!("expected full semantic tokens");
    };
    let mut line = 0u32;
    let mut col = 0u32;
    let mut bump_mods = None;
    for tok in tokens.data {
        line += tok.delta_line;
        col = if tok.delta_line == 0 {
            col + tok.delta_start
        } else {
            tok.delta_start
        };
        if line == bump_recv.line && col == bump_recv.character {
            bump_mods = Some(tok.token_modifiers_bitset);
        }
    }
    const MOD_MODIFICATION: u32 = 1 << 2;
    assert!(
        bump_mods.is_some_and(|m| m & MOD_MODIFICATION != 0),
        "expected MOD_MODIFICATION on `c` in `c.bump(2)`, got {bump_mods:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
