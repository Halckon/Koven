//! SPEC-0392 §809–§811 回归测试：
//! - §809: `textDocument/signatureHelp` 保留 `borrow T from ...` 返回来源契约（含泛型替换）
//! - §810: `textDocument/documentSymbol` 与 `textDocument/completion` 的函数/方法签名 detail 保留 `borrow`/`from` 返回来源契约
//! - §811: 实例方法体内的裸名补全（`scope_completions`）包含外层类型的字段与成员方法（含后置声明），同时排除 `companion` 块

use super::*;

#[test]
fn spec_0392_809_signature_help_preserves_borrow_return_contracts() {
    use lsp_types::{SignatureHelp, request::SignatureHelpRequest};

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch809_sig_help_borrow/main.ko"
        .parse()
        .expect("uri");
    let src = "\
class Box<T : Copyable>(val item: T) {
    fun choose(other: T): borrow T from other = other
}

fun passthrough(a: Int): borrow Int from a = a

fun demo(b: Box<Int>, n: Int) {
    borrow val y = b.choose(n)
    borrow val z = passthrough(n)
}
";
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(
                uri.clone(),
                "koven".to_owned(),
                1,
                src.to_owned(),
            ),
        })
        .expect("open"),
    );
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    let choose_pos = {
        let p = position_of(src, "b.choose(n)", 0);
        Position::new(p.line, p.character + 9)
    };
    send_request(
        &client,
        RequestId::from(1502_i32),
        SignatureHelpRequest::METHOD,
        serde_json::json!({ "textDocument": { "uri": uri }, "position": choose_pos }),
    );
    let choose_help: SignatureHelp =
        serde_json::from_value(receive_response(&client).response_result.expect("choose"))
            .expect("SignatureHelp");
    let choose_label = &choose_help.signatures[0].label;
    assert!(
        choose_label.contains("borrow Int from other"),
        "expected substituted borrow-from-param contract on signatureHelp, got: {choose_label}"
    );

    let top_pos = {
        let p = position_of(src, "passthrough(n)", 0);
        Position::new(p.line, p.character + 12)
    };
    send_request(
        &client,
        RequestId::from(1503_i32),
        SignatureHelpRequest::METHOD,
        serde_json::json!({ "textDocument": { "uri": uri }, "position": top_pos }),
    );
    let top_help: SignatureHelp =
        serde_json::from_value(receive_response(&client).response_result.expect("top"))
            .expect("SignatureHelp");
    let top_label = &top_help.signatures[0].label;
    assert!(
        top_label.contains("borrow Int from a"),
        "expected borrow return contract on top-level signatureHelp, got: {top_label}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_810_document_symbol_and_completion_detail_preserve_borrow_return_contract() {
    use lsp_types::{
        ClientCapabilities, CompletionResponse, DocumentSymbolClientCapabilities,
        DocumentSymbolResponse, TextDocumentClientCapabilities,
        request::{Completion, DocumentSymbolRequest},
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let caps = ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
            document_symbol: Some(DocumentSymbolClientCapabilities {
                hierarchical_document_symbol_support: Some(true),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    initialize_with_capabilities_and_options(&client, caps, None);

    let uri: lsp_types::Uri = "file:///batch810_detail_borrow/main.ko"
        .parse()
        .expect("uri");
    let src = "\
class Box<T : Copyable>(val item: T) {
    fun choose(other: T): borrow T from other = other
}

fun passthrough(a: Int): borrow Int from a = a

fun demo(b: Box<Int>, n: Int) {
    borrow val x = b.choose(n)
}
";
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(
                uri.clone(),
                "koven".to_owned(),
                1,
                src.to_owned(),
            ),
        })
        .expect("open"),
    );
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    send_request(
        &client,
        RequestId::from(1510_i32),
        DocumentSymbolRequest::METHOD,
        serde_json::json!({ "textDocument": { "uri": uri } }),
    );
    let syms: DocumentSymbolResponse =
        serde_json::from_value(receive_response(&client).response_result.expect("syms"))
            .expect("DocumentSymbolResponse");
    let DocumentSymbolResponse::Nested(nested) = syms else {
        panic!("expected nested document symbols");
    };
    let box_sym = nested.iter().find(|s| s.name == "Box").expect("Box symbol");
    let choose_sym = box_sym
        .children
        .as_ref()
        .expect("Box children")
        .iter()
        .find(|s| s.name == "choose")
        .expect("choose method");
    assert_eq!(
        choose_sym.detail.as_deref(),
        Some("(other: T) -> borrow T from other"),
        "expected documentSymbol detail to preserve borrow contract"
    );
    let pass_sym = nested
        .iter()
        .find(|s| s.name == "passthrough")
        .expect("passthrough symbol");
    assert_eq!(
        pass_sym.detail.as_deref(),
        Some("(a: Int) -> borrow Int from a"),
        "expected top-level documentSymbol detail to preserve borrow contract"
    );

    let comp_pos = {
        let p = position_of(src, "b.choose(n)", 0);
        Position::new(p.line, p.character + 5)
    };
    send_request(
        &client,
        RequestId::from(1511_i32),
        Completion::METHOD,
        serde_json::json!({ "textDocument": { "uri": uri }, "position": comp_pos }),
    );
    let comp: CompletionResponse =
        serde_json::from_value(receive_response(&client).response_result.expect("comp"))
            .expect("CompletionResponse");
    let items = match comp {
        CompletionResponse::Array(items) => items,
        CompletionResponse::List(list) => list.items,
    };
    let choose_item = items
        .iter()
        .find(|i| i.label == "choose")
        .expect("choose completion item");
    assert_eq!(
        choose_item.detail.as_deref(),
        Some("(other: Int) -> borrow Int from other"),
        "expected substituted dot-completion detail to preserve borrow contract"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_811_unqualified_completion_inside_instance_method_exposes_enclosing_members() {
    use lsp_types::{CompletionResponse, request::Completion};

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch811_instance_scope_completion/main.ko"
        .parse()
        .expect("uri");
    let src = "\
class Service(val base: Int) {
    fun run(): Int {
        val a = base
        val b = helper()
        return a + b
    }
    fun helper(): Int = base
    companion {
        fun build(): Int = 0
    }
}
";
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(
                uri.clone(),
                "koven".to_owned(),
                1,
                src.to_owned(),
            ),
        })
        .expect("open"),
    );
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    // 1. Inside `run()` on `base`: should complete field `base`.
    let base_pos = {
        let p = position_of(src, "val a = base", 0);
        Position::new(p.line, p.character + 10)
    };
    send_request(
        &client,
        RequestId::from(1520_i32),
        Completion::METHOD,
        serde_json::json!({ "textDocument": { "uri": uri }, "position": base_pos }),
    );
    let base_comp: CompletionResponse =
        serde_json::from_value(receive_response(&client).response_result.expect("base"))
            .expect("CompletionResponse");
    let base_items = match base_comp {
        CompletionResponse::Array(items) => items,
        CompletionResponse::List(list) => list.items,
    };
    assert!(
        base_items.iter().any(|i| i.label == "base"),
        "expected enclosing field `base` in unqualified completion, got: {:?}",
        base_items.iter().map(|i| &i.label).collect::<Vec<_>>()
    );

    // 2. Inside `run()` on `helper`: should complete forward-declared member method `helper`.
    let helper_pos = {
        let p = position_of(src, "val b = helper()", 0);
        Position::new(p.line, p.character + 11)
    };
    send_request(
        &client,
        RequestId::from(1521_i32),
        Completion::METHOD,
        serde_json::json!({ "textDocument": { "uri": uri }, "position": helper_pos }),
    );
    let helper_comp: CompletionResponse =
        serde_json::from_value(receive_response(&client).response_result.expect("helper"))
            .expect("CompletionResponse");
    let helper_items = match helper_comp {
        CompletionResponse::Array(items) => items,
        CompletionResponse::List(list) => list.items,
    };
    assert!(
        helper_items.iter().any(|i| i.label == "helper"),
        "expected sibling method `helper` in unqualified completion, got: {:?}",
        helper_items.iter().map(|i| &i.label).collect::<Vec<_>>()
    );

    // 3. Inside `companion { ... }` `build()`: must NOT expose instance field `base` or instance method `helper`.
    let comp_pos = {
        let p = position_of(src, "fun build(): Int = 0", 0);
        Position::new(p.line, p.character + 19)
    };
    send_request(
        &client,
        RequestId::from(1523_i32),
        Completion::METHOD,
        serde_json::json!({ "textDocument": { "uri": uri }, "position": comp_pos }),
    );
    let companion_comp: CompletionResponse = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("companion"),
    )
    .expect("CompletionResponse");
    let companion_items = match companion_comp {
        CompletionResponse::Array(items) => items,
        CompletionResponse::List(list) => list.items,
    };
    assert!(
        !companion_items
            .iter()
            .any(|i| i.label == "base" || i.label == "helper"),
        "companion block must not expose instance members in unqualified completion, got: {:?}",
        companion_items.iter().map(|i| &i.label).collect::<Vec<_>>()
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
