use super::*;

#[test]
fn interface_stub_quickfix_preserves_borrow_and_carrier_return_source_contracts() {
    use lsp_types::{
        ClientCapabilities, CodeActionClientCapabilities, CodeActionContext, CodeActionKind,
        CodeActionKindLiteralSupport, CodeActionLiteralSupport, CodeActionOrCommand,
        CodeActionParams, Range, TextDocumentClientCapabilities, request::CodeActionRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let caps = ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
            code_action: Some(CodeActionClientCapabilities {
                code_action_literal_support: Some(CodeActionLiteralSupport {
                    code_action_kind: CodeActionKindLiteralSupport {
                        value_set: vec![CodeActionKind::QUICKFIX.as_str().to_owned()],
                    },
                }),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    initialize_with_capabilities_and_options(&client, caps, None);

    let uri: lsp_types::Uri = "file:///batch808_borrow_stub/main.ko".parse().expect("uri");
    let src = "\
interface Store {
    public fun peek(): borrow String from this
    public fun choose(item: String): borrow String from item
}

class Impl(val text: String) : Store {}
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
    assert!(
        diag.diagnostics
            .iter()
            .any(|d| d.code == Some(lsp_types::NumberOrString::String("L0101".to_owned()))),
        "expected L0101 diagnostic, got: {:?}",
        diag.diagnostics
    );

    let impl_pos = position_of(src, "Impl", 0);
    send_request(
        &client,
        RequestId::from(1400_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(uri),
            range: Range::new(impl_pos, impl_pos),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::QUICKFIX]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("codeAction"),
    );
    let resp = receive_response(&client);
    let actions: Vec<CodeActionOrCommand> =
        serde_json::from_value(resp.response_result.expect("ok")).expect("actions");
    let stub_action = actions
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca)
                if ca.title == "Implement missing interface members" =>
            {
                Some(ca)
            }
            _ => None,
        })
        .expect("expected Implement missing interface members quickfix");
    #[allow(clippy::mutable_key_type)]
    let changes = stub_action
        .edit
        .as_ref()
        .and_then(|e| e.changes.as_ref())
        .expect("changes");
    let inserted = changes
        .values()
        .flat_map(|edits| edits.iter().map(|e| e.new_text.as_str()))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        inserted.contains("fun peek(): borrow String from this"),
        "expected `borrow String from this` in generated stub, got:\n{inserted}"
    );
    assert!(
        inserted.contains("fun choose(item: String): borrow String from item"),
        "expected `borrow String from item` in generated stub, got:\n{inserted}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn document_symbols_preserve_full_declaration_range_for_fields_and_enum_cases() {
    use lsp_types::{
        ClientCapabilities, DocumentSymbolClientCapabilities, DocumentSymbolParams,
        DocumentSymbolResponse, TextDocumentClientCapabilities, request::DocumentSymbolRequest,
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

    let uri: lsp_types::Uri = "file:///batch807_doc_symbol_ranges/main.ko"
        .parse()
        .expect("uri");
    let src = "\
class Point(public val x: Int, var y: Int)

enum class Outcome {
    Ok(value: Int),
    Empty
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
        RequestId::from(1410_i32),
        DocumentSymbolRequest::METHOD,
        serde_json::to_value(DocumentSymbolParams {
            text_document: TextDocumentIdentifier::new(uri),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("documentSymbol"),
    );
    let resp = receive_response(&client);
    let DocumentSymbolResponse::Nested(symbols) =
        serde_json::from_value(resp.response_result.expect("ok")).expect("doc symbols")
    else {
        panic!("expected nested document symbols");
    };

    let point = symbols
        .iter()
        .find(|s| s.name == "Point")
        .expect("Point symbol");
    let point_children = point.children.as_ref().expect("Point children");
    let x_sym = point_children
        .iter()
        .find(|c| c.name == "x")
        .expect("field x");
    let full_x_start = position_of(src, "public val x: Int", 0);
    let full_x_end = Position::new(
        full_x_start.line,
        full_x_start.character + "public val x: Int".len() as u32,
    );
    assert_eq!(x_sym.selection_range.start, position_of(src, "x: Int", 0));
    assert_eq!(
        x_sym.range.start, full_x_start,
        "field `x` range should start at `public val x: Int`, got: {x_sym:?}"
    );
    assert_eq!(
        x_sym.range.end, full_x_end,
        "field `x` range should end after `Int`, got: {x_sym:?}"
    );

    let outcome = symbols
        .iter()
        .find(|s| s.name == "Outcome")
        .expect("Outcome symbol");
    let outcome_children = outcome.children.as_ref().expect("Outcome children");
    let ok_sym = outcome_children
        .iter()
        .find(|c| c.name == "Ok")
        .expect("variant Ok");
    let full_ok_start = position_of(src, "Ok(value: Int)", 0);
    let full_ok_end = Position::new(
        full_ok_start.line,
        full_ok_start.character + "Ok(value: Int)".len() as u32,
    );
    assert_eq!(ok_sym.selection_range.start, full_ok_start);
    assert_eq!(
        ok_sym.selection_range.end,
        Position::new(full_ok_start.line, full_ok_start.character + 2)
    );
    assert_eq!(
        ok_sym.range.end, full_ok_end,
        "variant `Ok` range should cover full `Ok(value: Int)`, got: {ok_sym:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn hover_on_generic_member_method_call_substitutes_receiver_type_arguments() {
    use lsp_types::{
        Hover, HoverContents, HoverParams, TextDocumentPositionParams, request::HoverRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch808_generic_method_hover/main.ko"
        .parse()
        .expect("uri");
    let src = "\
interface Repo<E : Copyable> {
    public fun fetch(): E
}

class Box<T : Copyable>(val value: T) : Repo<T> {
    public fun get(): T = this.value
    public fun pair(other: T): T = other
    public override fun fetch(): T = this.value
}

fun main(): Int {
    val b = Box<Int>(42)
    val x = b.get()
    val y = b.pair(7)
    val z = b.fetch()
    return x + y + z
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

    // 1. Hovering `get` in `b.get()` should substitute `T -> Int`.
    let get_pos = position_of(src, "b.get()", 0);
    send_request(
        &client,
        RequestId::from(1420_i32),
        HoverRequest::METHOD,
        serde_json::to_value(HoverParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: Position::new(get_pos.line, get_pos.character + 2),
            },
            work_done_progress_params: Default::default(),
        })
        .expect("hover get"),
    );
    let resp1 = receive_response(&client);
    let hover1: Hover = serde_json::from_value(resp1.response_result.expect("ok")).expect("hover1");
    let HoverContents::Markup(m1) = hover1.contents else {
        panic!("expected markup");
    };
    assert!(
        m1.value.contains("fun get(): Int"),
        "expected substituted `fun get(): Int` on `b.get()`, got:\n{}",
        m1.value
    );

    // 2. Hovering `pair` in `b.pair(7)` should substitute both parameter and return type `T -> Int`.
    let pair_pos = position_of(src, "b.pair(7)", 0);
    send_request(
        &client,
        RequestId::from(1421_i32),
        HoverRequest::METHOD,
        serde_json::to_value(HoverParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: Position::new(pair_pos.line, pair_pos.character + 2),
            },
            work_done_progress_params: Default::default(),
        })
        .expect("hover pair"),
    );
    let resp2 = receive_response(&client);
    let hover2: Hover = serde_json::from_value(resp2.response_result.expect("ok")).expect("hover2");
    let HoverContents::Markup(m2) = hover2.contents else {
        panic!("expected markup");
    };
    assert!(
        m2.value.contains("fun pair(other: Int): Int"),
        "expected substituted `fun pair(other: Int): Int` on `b.pair(7)`, got:\n{}",
        m2.value
    );

    // 3. Hovering `get` at its declaration site still shows the generic `T`.
    let decl_pos = position_of(src, "fun get(): T", 0);
    send_request(
        &client,
        RequestId::from(1422_i32),
        HoverRequest::METHOD,
        serde_json::to_value(HoverParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri),
                position: Position::new(decl_pos.line, decl_pos.character + 4),
            },
            work_done_progress_params: Default::default(),
        })
        .expect("hover decl"),
    );
    let resp3 = receive_response(&client);
    let hover3: Hover = serde_json::from_value(resp3.response_result.expect("ok")).expect("hover3");
    let HoverContents::Markup(m3) = hover3.contents else {
        panic!("expected markup");
    };
    assert!(
        m3.value.contains("fun get(): T"),
        "declaration hover should keep generic `fun get(): T`, got:\n{}",
        m3.value
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
