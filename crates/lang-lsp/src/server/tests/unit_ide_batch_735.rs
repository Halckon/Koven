use super::*;
use lsp_types::{
    CodeActionClientCapabilities, CodeActionContext, CodeActionKind, CodeActionLiteralSupport,
    CodeActionParams, CodeActionResponse, CompletionParams, CompletionResponse,
    GotoDefinitionResponse, Range, SignatureHelp, SignatureHelpParams,
    TextDocumentClientCapabilities, TextDocumentPositionParams,
    request::{CodeActionRequest, Completion, GotoImplementation, SignatureHelpRequest},
};

#[test]
fn completion_prefers_prelude_builtins_over_unimported_cross_package_declarations() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let other_uri: lsp_types::Uri = "file:///batch735_builtin_shadow/other.ko"
        .parse()
        .expect("uri");
    let app_uri: lsp_types::Uri = "file:///batch735_builtin_shadow/app.ko"
        .parse()
        .expect("uri");

    let other_src = "\
package other
public class Box(public val code: Int)
public fun println(code: Int): Unit {}
";
    let app_src = "\
package app

fun main(): Int {
    val a = Box
    val b = print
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

    // 1. Typing `Box` must prefer builtin `Box`, NOT unimported `other.Box` with auto-import edit.
    let box_anchor = position_of(app_src, "= Box", 0);
    let box_cursor = Position::new(box_anchor.line, box_anchor.character + 5);
    send_request(
        &client,
        RequestId::from(990_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(app_uri.clone()),
                position: box_cursor,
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
    let box_item = items.iter().find(|i| i.label == "Box").expect("Box");
    assert!(
        box_item.additional_text_edits.is_none(),
        "builtin `Box` must not be shadowed by unimported `other.Box`, got {box_item:?}"
    );
    assert_eq!(box_item.detail.as_deref(), Some("builtin type"));

    // 2. Typing `print` must prefer builtin `println`, NOT unimported `other.println`.
    let print_anchor = position_of(app_src, "= print", 0);
    let print_cursor = Position::new(print_anchor.line, print_anchor.character + 7);
    send_request(
        &client,
        RequestId::from(991_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(app_uri.clone()),
                position: print_cursor,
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
    let println_item = items
        .iter()
        .find(|i| i.label == "println")
        .expect("println");
    assert!(
        println_item.additional_text_edits.is_none(),
        "builtin `println` must not be shadowed by unimported `other.println`, got {println_item:?}"
    );
    assert_eq!(
        println_item.detail.as_deref(),
        Some("(value: String) -> Unit")
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn renamed_method_type_parameter_matches_implementation_and_deduplicates_signature_help() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch736_alpha_equiv/main.ko".parse().expect("uri");

    let src = "\
interface Mapper {
    fun <U> map(own value: U): U
}

class Identity : Mapper {
    public override fun <V> map(own value: V): V = value
}

fun test(m: Identity): Int = m.map(1)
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

    // 1. `textDocument/implementation` on `Mapper.map` must find `Identity.map` despite `U` vs `V`.
    let iface_map = position_of(src, "map(", 0);
    let impl_map = position_of(src, "map(", 1);
    send_request(
        &client,
        RequestId::from(992_i32),
        GotoImplementation::METHOD,
        serde_json::to_value(TextDocumentPositionParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            position: iface_map,
        })
        .expect("impl"),
    );
    let resp: Option<GotoDefinitionResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let locs = match resp.expect("expected implementation for `Mapper.map`") {
        GotoDefinitionResponse::Array(locs) => locs,
        GotoDefinitionResponse::Scalar(loc) => vec![loc],
        other => panic!("unexpected response: {other:?}"),
    };
    assert_eq!(locs.len(), 1);
    assert_eq!(locs[0].range.start, impl_map);

    // 2. `signatureHelp` on `m.map(1)` must deduplicate `Identity.map` and `Mapper.map`.
    let call_anchor = position_of(src, "m.map(", 0);
    let call_pos = Position::new(
        call_anchor.line,
        call_anchor.character + "m.map(".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(993_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: call_pos,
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
    assert_eq!(
        sig.signatures.len(),
        1,
        "expected deduplicated generic override signature, got {:?}",
        sig.signatures
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn code_actions_interface_stub_skips_members_satisfied_by_delegation() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch737_delegation_stub/main.ko"
        .parse()
        .expect("uri");

    let src = "\
interface Alpha {
    fun alpha(): Int
}

interface Beta {
    fun beta(): Int
}

class AlphaImpl : Alpha {
    public override fun alpha(): Int = 1
}

class Wrapper(val inner: AlphaImpl) : Alpha by inner, Beta {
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

    let wrapper_pos = position_of(src, "Wrapper", 0);
    send_request(
        &client,
        RequestId::from(994_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            range: Range::new(wrapper_pos, wrapper_pos),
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
        json.contains("public override fun beta(): Int"),
        "expected missing stub for `Beta.beta()`, got {json}"
    );
    assert!(
        !json.contains("fun alpha()"),
        "must not generate duplicate stub for delegated `Alpha.alpha()`, got {json}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
