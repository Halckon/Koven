use super::*;
use lsp_types::{
    CodeActionClientCapabilities, CodeActionContext, CodeActionKind, CodeActionLiteralSupport,
    CodeActionParams, CodeActionResponse, CompletionParams, CompletionResponse, Range,
    SignatureHelp, SignatureHelpParams, TextDocumentClientCapabilities, TextDocumentPositionParams,
    request::{CodeActionRequest, Completion, SignatureHelpRequest},
};

#[test]
fn generic_self_referential_receiver_preserves_type_param_without_depth_overflow() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///pr736_self_subst/main.ko".parse().expect("uri");

    let src = "\
class Boxed<T>(public val item: T) {
    public fun swap(next: T): T = next

    public fun inspect(other: Boxed<T>): T {
        val x = other.
        return other.item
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

    // 1. Completion on `other.` inside `Boxed<T>` must show `T` and `(next: T) -> T`, NOT `...`.
    let dot = position_of(src, "other.", 0);
    let cursor = Position::new(dot.line, dot.character + 6);
    send_request(
        &client,
        RequestId::from(940_i32),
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
    let item_field = items.iter().find(|i| i.label == "item").expect("item");
    assert_eq!(item_field.detail.as_deref(), Some("T"));
    let swap_method = items.iter().find(|i| i.label == "swap").expect("swap");
    assert_eq!(swap_method.detail.as_deref(), Some("(next: T) -> T"));

    // 2. SignatureHelp on `other.swap(this.item)` inside `Boxed<T>` must show `fun swap(next: T): T`.
    let sig_src = "\
class Boxed<T : Copyable>(public val item: T) {
    public fun swap(next: T): T = next

    public fun inspect(other: Boxed<T>): T {
        return other.swap(this.item)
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
                sig_src.to_owned(),
            ),
        })
        .expect("didOpen"),
    );
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    let anchor = position_of(sig_src, "other.swap(", 0);
    let sig_pos = Position::new(anchor.line, anchor.character + "other.swap(".len() as u32);
    send_request(
        &client,
        RequestId::from(941_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: sig_pos,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sigHelp"),
    );
    let sig: Option<SignatureHelp> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let sig = sig.expect("signatureHelp");
    assert_eq!(sig.signatures[0].label, "fun swap(next: T): T");

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn signature_help_keeps_non_overridden_interface_default_overloads() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///pr736_iface_overload/main.ko".parse().expect("uri");

    let src = "\
interface Formatter {
    fun format(text: String): Int = 1
}

class Impl : Formatter {
    public fun format(number: Int): Int = number
}

fun test(implObj: Impl): Int {
    val x = implObj.format(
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

    let anchor = position_of(src, "implObj.format(", 0);
    let pos = Position::new(
        anchor.line,
        anchor.character + "implObj.format(".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(942_i32),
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
fn code_actions_interface_stub_avoids_capturing_owner_type_parameter_name() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///pr736_stub_capture/main.ko".parse().expect("uri");

    let src = "\
interface Combiner<T> {
    fun <U> combine(left: T, right: U): U
}

class Holder<U> : Combiner<U> {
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

    let holder_pos = position_of(src, "Holder", 0);
    send_request(
        &client,
        RequestId::from(943_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            range: Range::new(holder_pos, holder_pos),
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
        json.contains("public override fun <U1> combine(left: U, right: U1): U1"),
        "expected fresh method type param `<U1>` so `left: U` keeps owner type param, got {json}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn completion_prefers_builtin_display_over_unimported_other_package_display() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let other_uri: lsp_types::Uri = "file:///pr736_display_shadow/other.ko"
        .parse()
        .expect("uri");
    let app_uri: lsp_types::Uri = "file:///pr736_display_shadow/app.ko".parse().expect("uri");

    let other_src = "package other\npublic class Display(public val code: Int)\n";
    let app_src = "\
package app

fun main(): Int {
    val x = Dis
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
                {"root": "src", "logicalPath": "other/other.ko", "uri": other_uri.as_str(), "text": other_src},
                {"root": "src", "logicalPath": "app/app.ko", "uri": app_uri.as_str(), "text": app_src}
            ]
        }}})),
    );
    let _ = receive_publications(&client, 2);

    let anchor = position_of(app_src, "Dis", 0);
    let cursor = Position::new(anchor.line, anchor.character + 3);
    send_request(
        &client,
        RequestId::from(944_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(app_uri.clone()),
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
    let display = items
        .iter()
        .find(|i| i.label == "Display")
        .expect("expected `Display` completion");
    assert!(
        display.additional_text_edits.is_none(),
        "builtin `Display` must not be shadowed by unimported `other.Display`, got {display:?}"
    );
    assert_eq!(display.kind, Some(lsp_types::CompletionItemKind::INTERFACE));

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
