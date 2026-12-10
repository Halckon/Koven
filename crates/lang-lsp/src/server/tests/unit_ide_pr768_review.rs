use super::*;

#[test]
fn pr768_p2_1_rename_and_references_coordinate_base_and_sub_interface_overrides() {
    use lsp_types::{
        Location, ReferenceContext, ReferenceParams, RenameParams, TextDocumentPositionParams,
        WorkspaceEdit,
        request::{References, Rename},
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///pr768_p2_1/main.ko".parse().expect("uri");
    let src = "\
interface Base {
    fun ping(): Int = 1
}

interface Sub : Base {
    fun ping(): Int = 2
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

    // 1. Find references on `Base.ping` must include `Sub.ping`.
    let base_ping = position_of(src, "ping", 0);
    let sub_ping = position_of(src, "ping", 1);
    send_request(
        &client,
        RequestId::from(1400_i32),
        References::METHOD,
        serde_json::to_value(ReferenceParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: base_ping,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: ReferenceContext {
                include_declaration: true,
            },
        })
        .expect("references"),
    );
    let resp1 = receive_response(&client);
    let refs: Vec<Location> =
        serde_json::from_value(resp1.response_result.expect("ok")).expect("refs");
    assert!(
        refs.iter().any(|l| l.range.start == base_ping)
            && refs.iter().any(|l| l.range.start == sub_ping),
        "references on Base.ping must include Sub.ping, got: {refs:?}"
    );

    // 2. Renaming `Base.ping` -> `pong` must rewrite both `Base.ping` and `Sub.ping`.
    send_request(
        &client,
        RequestId::from(1401_i32),
        Rename::METHOD,
        serde_json::to_value(RenameParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: base_ping,
            },
            new_name: "pong".to_owned(),
            work_done_progress_params: Default::default(),
        })
        .expect("rename"),
    );
    let resp2 = receive_response(&client);
    let edit: WorkspaceEdit =
        serde_json::from_value(resp2.response_result.expect("ok")).expect("edit");
    let edits = edit
        .changes
        .as_ref()
        .and_then(|c| c.get(&uri))
        .expect("changes for uri");
    assert!(
        edits
            .iter()
            .any(|e| e.range.start == base_ping && e.new_text == "pong")
            && edits
                .iter()
                .any(|e| e.range.start == sub_ping && e.new_text == "pong"),
        "rename of Base.ping must update both Base.ping and Sub.ping, got: {edits:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn pr768_p2_2_same_package_type_does_not_shadow_wildcard_imported_value_function() {
    use lsp_types::{
        SignatureHelp, SignatureHelpParams, TextDocumentPositionParams,
        request::SignatureHelpRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let lib_uri: lsp_types::Uri = "file:///pr768_p2_2/lib/render.ko".parse().expect("lib");
    let type_uri: lsp_types::Uri = "file:///pr768_p2_2/app/iface.ko".parse().expect("iface");
    let main_uri: lsp_types::Uri = "file:///pr768_p2_2/app/main.ko".parse().expect("main");

    let lib_src = "\
package lib

public fun Render(value: Int): Int = value
";
    let type_src = "\
package app

public interface Render {
    fun draw(): Int
}
";
    let main_src = "\
package app

import lib.*

fun main(): Int {
    val x = Render(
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
                {"root": "src", "logicalPath": "lib/render.ko", "uri": lib_uri.as_str(), "text": lib_src},
                {"root": "src", "logicalPath": "app/iface.ko", "uri": type_uri.as_str(), "text": type_src},
                {"root": "src", "logicalPath": "app/main.ko", "uri": main_uri.as_str(), "text": main_src}
            ]
        }}})),
    );
    let _ = receive_publications(&client, 3);

    let call_anchor = position_of(main_src, "Render(", 0);
    let pos = Position::new(call_anchor.line, call_anchor.character + 7);
    send_request(
        &client,
        RequestId::from(1402_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(main_uri),
                position: pos,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sigHelp"),
    );
    let resp = receive_response(&client);
    let sig: Option<SignatureHelp> =
        serde_json::from_value(resp.response_result.expect("ok")).expect("sig");
    let sig = sig.expect("expected signatureHelp for wildcard-imported fun Render");
    assert!(
        sig.signatures
            .iter()
            .any(|s| s.label.contains("fun Render(value: Int): Int")),
        "expected fun Render signature despite same-package interface Render, got: {sig:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn pr768_p2_3_signature_help_checks_all_preceding_named_arguments_when_selecting_overload() {
    use lsp_types::{
        SignatureHelp, SignatureHelpParams, TextDocumentPositionParams,
        request::SignatureHelpRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///pr768_p2_3/main.ko".parse().expect("uri");
    let src = "\
fun pick(other: String, tail: Int): Int = tail
fun pick(first: Int, tail: Int): Int = first + tail

fun main() {
    val x = pick(first = 1, tail = 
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
    let _ = receive_diagnostics(&client);

    let anchor = position_of(src, "pick(first = 1, tail = ", 0);
    let pos = Position::new(
        anchor.line,
        anchor.character + "pick(first = 1, tail = ".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(1403_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri),
                position: pos,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sigHelp"),
    );
    let resp = receive_response(&client);
    let sig: SignatureHelp =
        serde_json::from_value(resp.response_result.expect("ok")).expect("sig");
    let active = sig.active_signature.expect("active_signature") as usize;
    assert_eq!(
        sig.signatures[active].label, "fun pick(first: Int, tail: Int): Int",
        "must select overload containing both `first` and `tail`, got: {sig:?}"
    );
    assert_eq!(sig.active_parameter, Some(1));

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn pr768_p2_4_l0101_quickfix_generates_stub_when_sub_interface_redeclares_default_as_abstract() {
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

    let uri: lsp_types::Uri = "file:///pr768_p2_4/main.ko".parse().expect("uri");
    let src = "\
interface Base {
    fun ping(): Int = 1
}

interface Sub : Base {
    fun ping(): Int
}

class Impl : Sub {}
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
        "expected L0101 on Impl, got: {:?}",
        diag.diagnostics
    );

    let impl_pos = position_of(src, "Impl", 0);
    send_request(
        &client,
        RequestId::from(1404_i32),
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
        .expect("expected L0101 stub QuickFix for abstract redeclaration in Sub");
    let edit_text = stub_action
        .edit
        .as_ref()
        .and_then(|e| e.changes.as_ref())
        .and_then(|c| c.get(&uri))
        .map(|edits| {
            edits
                .iter()
                .map(|e| e.new_text.as_str())
                .collect::<String>()
        })
        .unwrap_or_default();
    assert!(
        edit_text.contains("fun ping(): Int"),
        "expected generated stub for `ping()`, got: {edit_text:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn pr768_p2_5_auto_import_quickfix_rejects_bare_companion_interface_value_position() {
    use lsp_types::{
        ClientCapabilities, CodeActionClientCapabilities, CodeActionContext, CodeActionKind,
        CodeActionKindLiteralSupport, CodeActionLiteralSupport, CodeActionOrCommand,
        CodeActionParams, Range, TextDocumentClientCapabilities, request::CodeActionRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let lib_uri: lsp_types::Uri = "file:///pr768_p2_5/lib/service.ko".parse().expect("lib");
    let app_uri: lsp_types::Uri = "file:///pr768_p2_5/app/main.ko".parse().expect("app");

    let lib_src = "\
package lib

public interface Service {
    companion {
        public fun create(): Int = 42
    }
}
";
    let app_src = "\
package app

fun main(): Int {
    val a = Service
    val b = Service.create()
    return b
}
";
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
    initialize_with_capabilities_and_options(
        &client,
        caps,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "lib/service.ko", "uri": lib_uri.as_str(), "text": lib_src},
                {"root": "src", "logicalPath": "app/main.ko", "uri": app_uri.as_str(), "text": app_src}
            ]
        }}})),
    );
    let _ = receive_publications(&client, 2);

    // 1. Bare `val a = Service` (no `.` member access) must NOT offer `Import lib.Service`.
    let bare_pos = position_of(app_src, "Service", 0);
    send_request(
        &client,
        RequestId::from(1405_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(app_uri.clone()),
            range: Range::new(bare_pos, bare_pos),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::QUICKFIX]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("codeAction bare"),
    );
    let resp1 = receive_response(&client);
    let actions1: Vec<CodeActionOrCommand> =
        serde_json::from_value(resp1.response_result.expect("ok")).expect("actions1");
    assert!(
        !actions1.iter().any(|a| matches!(
            a,
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Import lib.Service"
        )),
        "must not offer `Import lib.Service` for bare `val a = Service`, got: {actions1:?}"
    );

    // 2. Qualified `Service.create()` still offers `Import lib.Service`.
    let qualified_pos = position_of(app_src, "Service", 1);
    send_request(
        &client,
        RequestId::from(1406_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(app_uri),
            range: Range::new(qualified_pos, qualified_pos),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::QUICKFIX]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("codeAction qualified"),
    );
    let resp2 = receive_response(&client);
    let actions2: Vec<CodeActionOrCommand> =
        serde_json::from_value(resp2.response_result.expect("ok")).expect("actions2");
    assert!(
        actions2.iter().any(|a| matches!(
            a,
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Import lib.Service"
        )),
        "expected `Import lib.Service` for `Service.create()`, got: {actions2:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn pr768_p2_6_completion_suppresses_call_snippet_across_block_comment_before_parens() {
    use lsp_types::{
        ClientCapabilities, CompletionClientCapabilities, CompletionItemCapability,
        CompletionParams, CompletionResponse, InsertTextFormat, TextDocumentClientCapabilities,
        TextDocumentPositionParams, request::Completion,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let caps = ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
            completion: Some(CompletionClientCapabilities {
                completion_item: Some(CompletionItemCapability {
                    snippet_support: Some(true),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    initialize_with_capabilities_and_options(&client, caps, None);

    let uri: lsp_types::Uri = "file:///pr768_p2_6/main.ko".parse().expect("uri");
    let src = "\
fun foobar(): Int = 1

fun main(): Int {
    val a = foo/* separator */()
    return 0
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
    let _ = receive_diagnostics(&client);

    let anchor = position_of(src, "foo/* separator */()", 0);
    let pos = Position::new(anchor.line, anchor.character + 3);
    send_request(
        &client,
        RequestId::from(1407_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri),
                position: pos,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("completion"),
    );
    let resp = receive_response(&client);
    let CompletionResponse::Array(items) =
        serde_json::from_value(resp.response_result.expect("ok")).expect("items")
    else {
        panic!("expected array");
    };
    let item = items
        .iter()
        .find(|i| i.label == "foobar")
        .expect("foobar item");
    assert_eq!(
        item.insert_text, None,
        "must suppress call snippet before `/* separator */()`, got: {item:?}"
    );
    assert_ne!(item.insert_text_format, Some(InsertTextFormat::SNIPPET));

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
