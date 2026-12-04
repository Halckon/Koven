use super::*;
use lsp_types::{
    CodeActionClientCapabilities, CodeActionContext, CodeActionKind, CodeActionLiteralSupport,
    CodeActionOrCommand, CodeActionParams, CodeActionResponse, Range,
    TextDocumentClientCapabilities, request::CodeActionRequest,
};

fn code_action_literal_caps() -> lsp_types::ClientCapabilities {
    lsp_types::ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
            code_action: Some(CodeActionClientCapabilities {
                code_action_literal_support: Some(CodeActionLiteralSupport {
                    code_action_kind: Default::default(),
                }),
                ..CodeActionClientCapabilities::default()
            }),
            ..TextDocumentClientCapabilities::default()
        }),
        ..lsp_types::ClientCapabilities::default()
    }
}

#[test]
fn code_actions_auto_imports_enum_class_for_value_reference() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let model_uri: lsp_types::Uri = "file:///enum_imp/model/color.ko".parse().expect("uri");
    let app_uri: lsp_types::Uri = "file:///enum_imp/app/main.ko".parse().expect("uri");

    let model_src = "package model\n\npublic enum class Color {\n    Red,\n    Blue\n}\n";
    let app_src = "\
package app

fun useMissing(): Int {
    val c = Color.Red
    return 0
}
";
    initialize_with_capabilities_and_options(
        &client,
        code_action_literal_caps(),
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "model/color.ko", "uri": model_uri.as_str(), "text": model_src},
                {"root": "src", "logicalPath": "app/main.ko", "uri": app_uri.as_str(), "text": app_src}
            ]
        }}})),
    );
    let _ = receive_diagnostics(&client);
    let _ = receive_diagnostics(&client);

    let missing_pos = position_of(app_src, "Color.Red", 0);
    send_request(
        &client,
        RequestId::from(801_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(app_uri.clone()),
            range: Range::new(missing_pos, missing_pos),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::QUICKFIX]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("enum import ca"),
    );
    let import_actions: CodeActionResponse =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    assert!(
        import_actions.iter().any(|item| matches!(
            item,
            CodeActionOrCommand::CodeAction(action) if action.title == "Import model.Color"
        )),
        "expected `Import model.Color` QuickFix for EnumClass value reference, got {import_actions:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn code_actions_formats_enum_case_type_and_skips_nothing_annotation() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let model_uri: lsp_types::Uri = "file:///enum_ref/model/color.ko".parse().expect("uri");
    let app_uri: lsp_types::Uri = "file:///enum_ref/app/main.ko".parse().expect("uri");

    let model_src = "package model\n\npublic enum class Color {\n    Red,\n    Blue\n}\n";
    let app_src = "\
package app

import model.Color as Palette

fun useImported(): Int {
    val c = Palette.Red
    return 0
}

fun diverging(): Int {
    val dead = return 0
    return 1
}
";
    initialize_with_capabilities_and_options(
        &client,
        code_action_literal_caps(),
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "model/color.ko", "uri": model_uri.as_str(), "text": model_src},
                {"root": "src", "logicalPath": "app/main.ko", "uri": app_uri.as_str(), "text": app_src}
            ]
        }}})),
    );
    let d1 = receive_diagnostics(&client);
    let d2 = receive_diagnostics(&client);
    assert!(d1.diagnostics.is_empty(), "d1: {:?}", d1.diagnostics);
    assert!(d2.diagnostics.is_empty(), "d2: {:?}", d2.diagnostics);

    // 1. Explicit type annotation Refactor on `val c = Palette.Pair(1)` (`EnumCase` -> `Palette`).
    let enum_val_pos = position_of(app_src, "val c = Palette.Red", 0);
    send_request(
        &client,
        RequestId::from(802_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(app_uri.clone()),
            range: Range::new(enum_val_pos, enum_val_pos),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::REFACTOR_REWRITE]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("enum refactor ca"),
    );
    let enum_refactors: CodeActionResponse =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    assert!(
        enum_refactors.iter().any(|item| matches!(
            item,
            CodeActionOrCommand::CodeAction(action) if action.title == "Add explicit type ': Palette'"
        )),
        "expected `Add explicit type ': Palette'` for EnumCase binding, got {enum_refactors:?}"
    );

    // 2. Explicit type annotation Refactor must NOT suggest `: Nothing` on `val dead = return 0`.
    let dead_pos = position_of(app_src, "val dead = return 0", 0);
    send_request(
        &client,
        RequestId::from(803_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(app_uri.clone()),
            range: Range::new(dead_pos, dead_pos),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::REFACTOR_REWRITE]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("dead refactor ca"),
    );
    let dead_refactors: CodeActionResponse =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    assert!(
        dead_refactors.is_empty(),
        "must not offer `: Nothing` type annotation refactor, got {dead_refactors:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
