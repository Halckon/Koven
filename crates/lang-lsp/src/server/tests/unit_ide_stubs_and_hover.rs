use super::*;
use lsp_types::{
    CodeActionClientCapabilities, CodeActionContext, CodeActionKind, CodeActionLiteralSupport,
    CodeActionParams, CodeActionResponse, Hover, HoverContents, HoverParams, Range,
    TextDocumentClientCapabilities, TextDocumentPositionParams,
    request::{CodeActionRequest, HoverRequest},
};

#[test]
fn code_actions_interface_stub_preserves_generic_method_bounds() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///stub_generic_bounds/main.ko".parse().expect("uri");

    let src = "\
interface Showable {
    fun <U : Display> show(x: U): String
}

class Impl : Showable {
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

    let impl_pos = position_of(src, "Impl", 0);
    send_request(
        &client,
        RequestId::from(920_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            range: Range::new(impl_pos, impl_pos),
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
        json.contains("public override fun <U : Display> show(x: U): String"),
        "expected `<U : Display>` bound in generated interface stub, got {json}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn hover_on_own_and_inout_parameters_renders_parameter_mode() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///hover_param_modes/main.ko".parse().expect("uri");

    let src = "\
fun transfer(own item: String, inout count: Int, tag: Int): Int {
    val _ = item
    count += tag
    return count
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

    for (req_id, needle, expected) in [
        (921_i32, "item", "param own item: String"),
        (922_i32, "count", "param inout count: Int"),
        (923_i32, "tag", "param tag: Int"),
    ] {
        let pos = position_of(src, needle, 1);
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
    }

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn unused_import_quickfix_flags_import_shadowed_by_alias_or_qualified_usage() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let lib_uri: lsp_types::Uri = "file:///unused_alias/lib.ko".parse().expect("uri");
    let app_uri: lsp_types::Uri = "file:///unused_alias/app.ko".parse().expect("uri");

    let lib_src = "package lib\npublic fun helper(): Int = 1\n";
    let app_src = "\
package app
import lib.helper as h
import lib.helper

fun main(): Int = h()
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
                {"root": "src", "logicalPath": "lib/lib.ko", "uri": lib_uri.as_str(), "text": lib_src},
                {"root": "src", "logicalPath": "app/app.ko", "uri": app_uri.as_str(), "text": app_src}
            ]
        }}})),
    );
    let _ = receive_publications(&client, 2);

    // 1. `import lib.helper` (line 2) is unused because only alias `h()` is called.
    let unused_pos = position_of(app_src, "import lib.helper\n", 0);
    send_request(
        &client,
        RequestId::from(924_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(app_uri.clone()),
            range: Range::new(unused_pos, unused_pos),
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
        json.contains("Remove unused import"),
        "expected `Remove unused import` for unreferenced `import lib.helper`, got {json}"
    );

    // 2. `import lib.helper as h` (line 1) IS used via `h()` and must NOT be flagged unused.
    let used_pos = position_of(app_src, "import lib.helper as h", 0);
    send_request(
        &client,
        RequestId::from(925_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(app_uri.clone()),
            range: Range::new(used_pos, used_pos),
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
    let used_actions: CodeActionResponse =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    assert!(
        used_actions.is_empty(),
        "must not flag used alias import `import lib.helper as h`, got {used_actions:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn completion_for_builtin_display_omits_redundant_auto_import_edit() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///display_comp/main.ko".parse().expect("uri");

    let src = "\
package app

fun main(): Int {
    val x = Disp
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
                {"root": "src", "logicalPath": "app/main.ko", "uri": uri.as_str(), "text": src}
            ]
        }}})),
    );
    let _ = receive_diagnostics(&client);

    let anchor = position_of(src, "Disp", 0);
    let cursor = Position::new(anchor.line, anchor.character + 4);
    send_request(
        &client,
        RequestId::from(926_i32),
        lsp_types::request::Completion::METHOD,
        serde_json::to_value(lsp_types::CompletionParams {
            text_document_position: TextDocumentPositionParams {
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
    let display = items
        .iter()
        .find(|i| i.label == "Display")
        .expect("expected `Display` completion item");
    assert!(
        display.additional_text_edits.is_none(),
        "builtin prelude `Display` must not attach auto-import edit, got {display:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn code_actions_refactor_adds_explicit_type_to_unannotated_const_val() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///const_type_refactor/main.ko".parse().expect("uri");

    let src = "\
const val LIMIT = 42

fun main(): Int = LIMIT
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
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    let pos = position_of(src, "LIMIT", 0);
    send_request(
        &client,
        RequestId::from(927_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            range: Range::new(pos, pos),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::REFACTOR_REWRITE]),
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
        json.contains("Add explicit type ': Int'"),
        "expected refactor action `Add explicit type ': Int'` on `const val LIMIT = 42`, got {json}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn inlay_hints_emit_inferred_type_for_unannotated_const_val() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///const_inlay_hint/main.ko".parse().expect("uri");

    let src = "\
const val LIMIT = 42
const val EXPLICIT: Int = 7

fun main(): Int = LIMIT + EXPLICIT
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

    send_request(
        &client,
        RequestId::from(928_i32),
        lsp_types::request::InlayHintRequest::METHOD,
        serde_json::to_value(lsp_types::InlayHintParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            range: Range::new(Position::new(0, 0), Position::new(4, 0)),
            work_done_progress_params: Default::default(),
        })
        .expect("inlay"),
    );
    let hints: Option<Vec<lsp_types::InlayHint>> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let hints = hints.expect("hints");
    assert_eq!(
        hints.len(),
        1,
        "expected exactly 1 inlay hint for unannotated `const val LIMIT`, got {hints:?}"
    );
    assert_eq!(hints[0].position.line, 0);
    assert!(
        matches!(&hints[0].label, lsp_types::InlayHintLabel::String(s) if s == ": Int"),
        "expected `: Int` inlay hint label, got {:?}",
        hints[0].label
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn type_definition_unwraps_function_return_type_to_nominal_declaration() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///typedef_fn_return/main.ko".parse().expect("uri");

    let src = "\
value class Point(public val x: Int)

fun makePoint(): Point = Point(1)

fun run(): Int {
    val p = makePoint()
    return p.x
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

    let point_decl_pos = position_of(src, "Point", 0);
    let call_pos = position_of(src, "makePoint()", 1);
    send_request(
        &client,
        RequestId::from(929_i32),
        lsp_types::request::GotoTypeDefinition::METHOD,
        serde_json::json!({
            "textDocument": { "uri": uri },
            "position": call_pos,
        }),
    );
    let td: Option<GotoDefinitionResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let Some(GotoDefinitionResponse::Scalar(loc)) = td else {
        panic!("expected scalar typeDefinition to Point on `makePoint()`, got {td:?}");
    };
    assert_eq!(loc.uri, uri);
    assert_eq!(loc.range.start, point_decl_pos);

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn hover_on_unannotated_top_level_const_and_val_includes_inferred_type() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///hover_top_level_inferred/main.ko"
        .parse()
        .expect("uri");

    let src = "\
const val LIMIT = 42
public const val LABEL = \"hi\"
fun main(): Int = LIMIT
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

    for (req_id, needle, expected) in [
        (930_i32, "LIMIT", "const val LIMIT: Int = 42"),
        (931_i32, "LABEL", "public const val LABEL: String = \"hi\""),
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
    }

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn hover_on_lambda_parameter_renders_adopted_own_and_inout_modes() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///hover_lambda_modes/main.ko".parse().expect("uri");

    let src = "\
fun run(): Int {
    val bump: (inout Int) -> Unit = { count -> count += 1 }
    val consume: (own String) -> Unit = { item -> val _ = item }
    var x = 1
    bump(&x)
    consume(\"ok\")
    return x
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

    for (req_id, needle, expected) in [
        (932_i32, "count", "lambda param inout count: Int"),
        (933_i32, "item", "lambda param own item: String"),
    ] {
        let pos = position_of(src, needle, 1);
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
    }

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
