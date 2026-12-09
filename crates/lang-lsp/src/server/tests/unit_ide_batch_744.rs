use super::*;
use lsp_types::{
    CompletionParams, CompletionResponse, SignatureHelp, SignatureHelpParams,
    TextDocumentPositionParams,
    request::{Completion, SignatureHelpRequest},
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
