use super::*;
use lsp_types::{
    CompletionParams, CompletionResponse, GotoDefinitionResponse, SignatureHelp,
    SignatureHelpParams, TextDocumentPositionParams,
    request::{Completion, GotoTypeDefinition, GotoTypeDefinitionParams, SignatureHelpRequest},
};

#[test]
fn completion_and_signature_help_after_elvis_receiver_in_expected_type_position() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch750_elvis_ret/main.ko".parse().expect("uri");

    let dot_src = "\
class Counter(public val value: Int) {
    public fun add(delta: Int, scale: Int): Int = this.value + delta * scale
}

fun run(maybe: Counter?, fallback: Counter): Int {
    return (maybe ?: fallback).
}
";
    let sig_src = "\
class Counter(public val value: Int) {
    public fun add(delta: Int, scale: Int): Int = this.value + delta * scale
}

fun run(maybe: Counter?, fallback: Counter): Int {
    return (maybe ?: fallback).add(1, 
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

    // 1. `return (maybe ?: fallback).|` inside `fun run(...): Int` must recover `Counter`.
    let dot_anchor = position_of(dot_src, "return (maybe ?: fallback).", 0);
    let dot_cursor = Position::new(
        dot_anchor.line,
        dot_anchor.character + "return (maybe ?: fallback).".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(1033_i32),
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
        "expected `Counter.add` after `return (maybe ?: fallback).`, got {items:?}"
    );
    assert!(
        items.iter().any(|i| i.label == "value"),
        "expected `Counter.value` after `return (maybe ?: fallback).`, got {items:?}"
    );

    // 2. `return (maybe ?: fallback).add(1, |` must resolve `Counter.add` signatureHelp with active parameter 1.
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

    let sig_anchor = position_of(sig_src, "return (maybe ?: fallback).add(1, ", 0);
    let sig_cursor = Position::new(
        sig_anchor.line,
        sig_anchor.character + "return (maybe ?: fallback).add(1, ".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(1034_i32),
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
    let sig = sig.expect("expected signatureHelp for `return (maybe ?: fallback).add(1, `");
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
fn type_definition_unwraps_map_and_mutable_map_value_types() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch751_map_typedef/main.ko".parse().expect("uri");

    let src = "\
class Point(public val x: Int)
class Label(public val text: String)

fun inspect(byName: Map<String, Point>, buckets: MutableMap<Int, List<Label?>>): Unit {
    borrow val _a = byName
    borrow val _b = buckets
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

    // 1. `byName: Map<String, Point>` -> typeDefinition jumps to `Point`.
    send_request(
        &client,
        RequestId::from(1035_i32),
        GotoTypeDefinition::METHOD,
        serde_json::to_value(GotoTypeDefinitionParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: position_of(src, "byName", 1),
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("td1"),
    );
    let resp1: Option<GotoDefinitionResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp1");
    let GotoDefinitionResponse::Scalar(loc1) =
        resp1.expect("expected typeDefinition for `byName: Map<String, Point>`")
    else {
        panic!("expected scalar location");
    };
    assert_eq!(loc1.range.start, position_of(src, "Point", 0));

    // 2. `buckets: MutableMap<Int, List<Label?>>` -> unwraps `MutableMap` -> `List` -> `Nullable` -> `Label`.
    send_request(
        &client,
        RequestId::from(1036_i32),
        GotoTypeDefinition::METHOD,
        serde_json::to_value(GotoTypeDefinitionParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: position_of(src, "buckets", 1),
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("td2"),
    );
    let resp2: Option<GotoDefinitionResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp2");
    let GotoDefinitionResponse::Scalar(loc2) =
        resp2.expect("expected typeDefinition for `buckets: MutableMap<Int, List<Label?>>`")
    else {
        panic!("expected scalar location");
    };
    assert_eq!(loc2.range.start, position_of(src, "Label", 0));

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
