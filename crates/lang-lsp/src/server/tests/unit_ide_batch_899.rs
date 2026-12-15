//! SPEC-0392 §899–§901 端到端 LSP 集成测试：
//! - §899 `L0146` package 声明与逻辑路径不匹配 QuickFix（更新错误 package、补全缺失 package、移除根文件多余 package）
//! - §900 `L0088` 非 `Unit` 函数缺少返回 QuickFix（尾表达式类型匹配时 `Add 'return' keyword`，无值返回时 `Change return type to 'Unit'`，守护 `override` 与类型不匹配尾表达式）
//! - §901 `L0133`/`L0138` 借用参数移出或被 `move` 闭包拥有捕获 QuickFix（`Change parameter '<name>' to 'own'`，支持隐式借用与显式 `borrow`，守护 `override` 与 `this` 接收者）

use super::*;
use lsp_types::{
    ClientCapabilities, CodeActionClientCapabilities, CodeActionContext, CodeActionKind,
    CodeActionLiteralSupport, CodeActionOrCommand, CodeActionParams, CodeActionResponse,
    CodeActionTriggerKind, DidChangeTextDocumentParams, Range, TextDocumentClientCapabilities,
    TextDocumentContentChangeEvent, TextDocumentIdentifier, TextEdit, Uri,
    VersionedTextDocumentIdentifier, WorkspaceEdit, notification::DidChangeTextDocument,
    request::CodeActionRequest,
};

fn spawn_server() -> (Connection, thread::JoinHandle<()>) {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || {
        run(server).expect("server exit");
    });
    (client, handle)
}

fn shutdown_server(client: &Connection, handle: thread::JoinHandle<()>) {
    client
        .sender
        .send(Message::Request(Request {
            id: RequestId::from(999_i32),
            method: Shutdown::METHOD.to_owned(),
            params: serde_json::Value::Null,
        }))
        .expect("shutdown");
    let _ = client
        .receiver
        .recv_timeout(TIMEOUT)
        .expect("shutdown resp");
    send_notification(client, Exit::METHOD, serde_json::Value::Null);
    handle.join().expect("join");
}

fn test_uri(name: &str) -> Uri {
    format!("file:///batch899/{name}").parse().expect("uri")
}

fn initialize_server(client: &Connection) -> InitializeResult {
    let capabilities = ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
            code_action: Some(CodeActionClientCapabilities {
                code_action_literal_support: Some(CodeActionLiteralSupport::default()),
                ..CodeActionClientCapabilities::default()
            }),
            ..TextDocumentClientCapabilities::default()
        }),
        ..ClientCapabilities::default()
    };
    let params = serde_json::to_value(InitializeParams {
        capabilities,
        ..InitializeParams::default()
    })
    .expect("params");
    client
        .sender
        .send(Message::Request(Request {
            id: RequestId::from(1_i32),
            method: Initialize::METHOD.to_owned(),
            params,
        }))
        .expect("initialize request");
    let Message::Response(response) = client.receiver.recv_timeout(TIMEOUT).expect("response")
    else {
        panic!("expected initialize response");
    };
    let result: InitializeResult =
        serde_json::from_value(response.response_result.expect("initialize result"))
            .expect("typed initialize result");
    send_notification(
        client,
        Initialized::METHOD,
        serde_json::to_value(InitializedParams {}).expect("initialized params"),
    );
    result
}

fn open_doc(client: &Connection, uri: &Uri, text: &str) -> lsp_types::PublishDiagnosticsParams {
    send_notification(
        client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: uri.clone(),
                language_id: "koven".to_owned(),
                version: 1,
                text: text.to_owned(),
            },
        })
        .expect("didOpen"),
    );
    receive_diagnostics(client)
}

fn change_doc(
    client: &Connection,
    uri: &Uri,
    version: i32,
    text: &str,
) -> lsp_types::PublishDiagnosticsParams {
    send_notification(
        client,
        DidChangeTextDocument::METHOD,
        serde_json::to_value(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier {
                uri: uri.clone(),
                version,
            },
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: text.to_owned(),
            }],
        })
        .expect("didChange"),
    );
    receive_diagnostics(client)
}

fn request_code_actions(
    client: &Connection,
    id: i32,
    uri: &Uri,
    range: Range,
) -> Vec<lsp_types::CodeAction> {
    client
        .sender
        .send(Message::Request(Request {
            id: RequestId::from(id),
            method: CodeActionRequest::METHOD.to_owned(),
            params: serde_json::to_value(CodeActionParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                range,
                context: CodeActionContext {
                    diagnostics: Vec::new(),
                    only: None,
                    trigger_kind: Some(CodeActionTriggerKind::INVOKED),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .expect("code action params"),
        }))
        .expect("send codeAction");
    let Message::Response(response) = client
        .receiver
        .recv_timeout(TIMEOUT)
        .expect("codeAction resp")
    else {
        panic!("expected codeAction response");
    };
    let parsed: Option<CodeActionResponse> =
        serde_json::from_value(response.response_result.expect("codeAction result"))
            .expect("codeAction typed");
    parsed
        .unwrap_or_default()
        .into_iter()
        .filter_map(|item| match item {
            CodeActionOrCommand::CodeAction(ca) => Some(ca),
            CodeActionOrCommand::Command(_) => None,
        })
        .collect()
}

fn pos_of(text: &str, needle: &str, occurrence: usize) -> Position {
    let byte = text
        .match_indices(needle)
        .nth(occurrence)
        .map(|(i, _)| i)
        .unwrap_or_else(|| panic!("needle {needle:?} #{occurrence} not found in:\n{text}"));
    byte_to_position(text, byte)
}

fn byte_to_position(text: &str, byte_offset: usize) -> Position {
    let prefix = &text[..byte_offset];
    let line = prefix.matches('\n').count() as u32;
    let line_start = prefix.rfind('\n').map_or(0, |i| i + 1);
    let character = text[line_start..byte_offset].encode_utf16().count() as u32;
    Position::new(line, character)
}

fn position_to_byte(text: &str, pos: Position) -> usize {
    let mut line = 0u32;
    let mut line_start = 0usize;
    for (idx, ch) in text.char_indices() {
        if line == pos.line {
            break;
        }
        if ch == '\n' {
            line += 1;
            line_start = idx + 1;
        }
    }
    let rest = &text[line_start..];
    let mut utf16 = 0u32;
    for (rel, ch) in rest.char_indices() {
        if utf16 >= pos.character {
            return line_start + rel;
        }
        utf16 += ch.len_utf16() as u32;
    }
    line_start + rest.len()
}

fn apply_workspace_edit(text: &str, edit: &WorkspaceEdit) -> String {
    let mut edits: Vec<TextEdit> = Vec::new();
    if let Some(changes) = &edit.changes {
        for list in changes.values() {
            edits.extend(list.iter().cloned());
        }
    }
    if let Some(lsp_types::DocumentChanges::Edits(doc_edits)) = &edit.document_changes {
        for doc_edit in doc_edits {
            for e in &doc_edit.edits {
                if let lsp_types::OneOf::Left(te) = e {
                    edits.push(te.clone());
                }
            }
        }
    }
    let mut spans: Vec<(usize, usize, String)> = edits
        .into_iter()
        .map(|te| {
            (
                position_to_byte(text, te.range.start),
                position_to_byte(text, te.range.end),
                te.new_text,
            )
        })
        .collect();
    spans.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    let mut out = text.to_owned();
    for (start, end, new_text) in spans {
        out.replace_range(start..end, &new_text);
    }
    out
}

fn has_diag_code(diags: &lsp_types::PublishDiagnosticsParams, code: &str) -> bool {
    diags
        .diagnostics
        .iter()
        .any(|d| matches!(&d.code, Some(lsp_types::NumberOrString::String(s)) if s == code))
}

#[test]
fn spec_0392_899_package_path_mismatch_l0146_quickfix() {
    let (client, handle) = spawn_server();

    let uri_update = test_uri("app/models/User.ko");
    let src_update = "\
package wrong.pkg

class User(val id: Int)
";
    let uri_add = test_uri("app/util/Math.ko");
    let src_add = "\
fun add(a: Int, b: Int): Int = a + b
";
    let uri_remove = test_uri("Root.ko");
    let src_remove = "\
package stray.pkg

fun main(): Int = 1
";
    let caps = ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
            code_action: Some(CodeActionClientCapabilities {
                code_action_literal_support: Some(CodeActionLiteralSupport::default()),
                ..CodeActionClientCapabilities::default()
            }),
            ..TextDocumentClientCapabilities::default()
        }),
        ..ClientCapabilities::default()
    };
    initialize_with_capabilities_and_options(
        &client,
        caps,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "app/models/User.ko", "uri": uri_update.as_str(), "text": src_update},
                {"root": "src", "logicalPath": "app/util/Math.ko", "uri": uri_add.as_str(), "text": src_add},
                {"root": "src", "logicalPath": "Root.ko", "uri": uri_remove.as_str(), "text": src_remove}
            ]
        }}})),
    );
    let pubs = receive_publications(&client, 3);
    let d_update = pubs.iter().find(|p| p.uri == uri_update).expect("d_update");
    let d_add = pubs.iter().find(|p| p.uri == uri_add).expect("d_add");
    let d_remove = pubs.iter().find(|p| p.uri == uri_remove).expect("d_remove");

    // 1. Wrong package declaration -> `Update package directive to 'app.models'`.
    assert!(
        has_diag_code(d_update, "L0146"),
        "expected L0146 for mismatched package: {:?}",
        d_update.diagnostics
    );
    let pos_u = pos_of(src_update, "wrong.pkg", 0);
    let actions_u = request_code_actions(&client, 10, &uri_update, Range::new(pos_u, pos_u));
    let fix_u = actions_u
        .iter()
        .find(|a| a.title == "Update package directive to 'app.models'")
        .unwrap_or_else(|| {
            panic!(
                "expected Update package directive quickfix, got: {:?}",
                actions_u.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix_u.kind, Some(CodeActionKind::QUICKFIX));
    assert_eq!(fix_u.is_preferred, Some(true));
    let updated_u = apply_workspace_edit(src_update, fix_u.edit.as_ref().expect("edit"));
    assert!(
        updated_u.starts_with("package app.models\n"),
        "expected package updated to app.models:\n{updated_u}"
    );
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: uri_update.clone(),
                language_id: "koven".to_owned(),
                version: 1,
                text: updated_u.clone(),
            },
        })
        .expect("didOpen"),
    );
    let pubs_u = receive_publications(&client, 3);
    let after_u = pubs_u
        .iter()
        .find(|p| p.uri == uri_update)
        .expect("after_u");
    assert!(
        !has_diag_code(after_u, "L0146") && after_u.diagnostics.is_empty(),
        "expected 0 diagnostics after package update, got: {:?}\nsource:\n{updated_u}",
        after_u.diagnostics
    );

    // 2. Missing package declaration in nested directory -> `Add 'package app.util'`.
    assert!(
        has_diag_code(d_add, "L0146"),
        "expected L0146 for missing package: {:?}",
        d_add.diagnostics
    );
    let pos_a = Position::new(0, 0);
    let actions_a = request_code_actions(&client, 11, &uri_add, Range::new(pos_a, pos_a));
    let fix_a = actions_a
        .iter()
        .find(|a| a.title == "Add 'package app.util'")
        .unwrap_or_else(|| {
            panic!(
                "expected Add 'package app.util' quickfix, got: {:?}",
                actions_a.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix_a.kind, Some(CodeActionKind::QUICKFIX));
    assert_eq!(fix_a.is_preferred, Some(true));
    let updated_a = apply_workspace_edit(src_add, fix_a.edit.as_ref().expect("edit"));
    assert!(
        updated_a.starts_with("package app.util\n"),
        "expected package added:\n{updated_a}"
    );
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: uri_add.clone(),
                language_id: "koven".to_owned(),
                version: 1,
                text: updated_a.clone(),
            },
        })
        .expect("didOpen"),
    );
    let pubs_a = receive_publications(&client, 3);
    let after_a = pubs_a.iter().find(|p| p.uri == uri_add).expect("after_a");
    assert!(
        !has_diag_code(after_a, "L0146") && after_a.diagnostics.is_empty(),
        "expected 0 diagnostics after adding package, got: {:?}\nsource:\n{updated_a}",
        after_a.diagnostics
    );

    // 3. Unexpected package declaration at root -> `Remove package directive`.
    assert!(
        has_diag_code(d_remove, "L0146"),
        "expected L0146 for stray root package: {:?}",
        d_remove.diagnostics
    );
    let pos_r = pos_of(src_remove, "stray.pkg", 0);
    let actions_r = request_code_actions(&client, 12, &uri_remove, Range::new(pos_r, pos_r));
    let fix_r = actions_r
        .iter()
        .find(|a| a.title == "Remove package directive")
        .unwrap_or_else(|| {
            panic!(
                "expected Remove package directive quickfix, got: {:?}",
                actions_r.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix_r.kind, Some(CodeActionKind::QUICKFIX));
    assert_eq!(fix_r.is_preferred, Some(true));
    let updated_r = apply_workspace_edit(src_remove, fix_r.edit.as_ref().expect("edit"));
    assert!(
        !updated_r.contains("package "),
        "expected package directive removed:\n{updated_r}"
    );
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: uri_remove.clone(),
                language_id: "koven".to_owned(),
                version: 1,
                text: updated_r.clone(),
            },
        })
        .expect("didOpen"),
    );
    let pubs_r = receive_publications(&client, 3);
    let after_r = pubs_r
        .iter()
        .find(|p| p.uri == uri_remove)
        .expect("after_r");
    assert!(
        !has_diag_code(after_r, "L0146") && after_r.diagnostics.is_empty(),
        "expected 0 diagnostics after removing stray package, got: {:?}\nsource:\n{updated_r}",
        after_r.diagnostics
    );

    shutdown_server(&client, handle);
}

#[test]
fn spec_0392_900_missing_return_l0088_quickfix() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. Trailing expression matches declared return type -> `Add 'return' keyword`.
    let src1 = "\
fun compute(x: Int): Int {
    val y = x + 1
    y * 2
}
";
    let uri1 = test_uri("l0088_add_return.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(
        has_diag_code(&d1, "L0088"),
        "expected L0088 for missing return: {:?}",
        d1.diagnostics
    );
    let brace_pos = pos_of(src1, "}", 0);
    let actions1 = request_code_actions(&client, 20, &uri1, Range::new(brace_pos, brace_pos));
    let fix1 = actions1
        .iter()
        .find(|a| a.title == "Add 'return' keyword")
        .unwrap_or_else(|| {
            panic!(
                "expected Add 'return' keyword quickfix, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix1.kind, Some(CodeActionKind::QUICKFIX));
    assert_eq!(fix1.is_preferred, Some(true));
    let updated1 = apply_workspace_edit(src1, fix1.edit.as_ref().expect("edit"));
    assert!(
        updated1.contains("    return y * 2\n"),
        "expected return keyword inserted:\n{updated1}"
    );
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(
        after1.diagnostics.is_empty(),
        "expected 0 diagnostics after adding return, got: {:?}\nsource:\n{updated1}",
        after1.diagnostics
    );

    // 2. Non-expression final statement and no valued returns -> `Change return type to 'Unit'`.
    let src2 = "\
fun logOnly(x: Int): Int {
    val y = x + 1
}
";
    let uri2 = test_uri("l0088_to_unit.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(
        has_diag_code(&d2, "L0088"),
        "expected L0088 for non-returning Int function: {:?}",
        d2.diagnostics
    );
    let brace2 = pos_of(src2, "}", 0);
    let actions2 = request_code_actions(&client, 21, &uri2, Range::new(brace2, brace2));
    assert!(
        !actions2.iter().any(|a| a.title == "Add 'return' keyword"),
        "must not offer Add 'return' when last stmt is val: {:?}",
        actions2.iter().map(|a| &a.title).collect::<Vec<_>>()
    );
    let fix2 = actions2
        .iter()
        .find(|a| a.title == "Change return type to 'Unit'")
        .unwrap_or_else(|| {
            panic!(
                "expected Change return type to 'Unit' quickfix, got: {:?}",
                actions2.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix2.is_preferred, Some(true));
    let updated2 = apply_workspace_edit(src2, fix2.edit.as_ref().expect("edit"));
    assert!(
        updated2.contains("fun logOnly(x: Int): Unit {"),
        "expected return type updated to Unit:\n{updated2}"
    );
    let after2 = change_doc(&client, &uri2, 2, &updated2);
    assert!(
        after2.diagnostics.is_empty(),
        "expected 0 diagnostics after changing return type to Unit, got: {:?}\nsource:\n{updated2}",
        after2.diagnostics
    );

    // 3. Negative guards:
    //    (a) mismatched trailing expression type must NOT offer `Add 'return' keyword`
    //    (b) `override` method must NOT offer `Change return type to 'Unit'`.
    let src3 = "\
interface Calc {
    fun value(): Int
}
class BadCalc : Calc {
    override fun value(): Int {
        \"wrong\"
    }
}
";
    let uri3 = test_uri("l0088_guards.ko");
    let d3 = open_doc(&client, &uri3, src3);
    assert!(
        has_diag_code(&d3, "L0088"),
        "expected L0088 on BadCalc.value: {:?}",
        d3.diagnostics
    );
    let brace3 = pos_of(src3, "    }", 0);
    let brace3 = Position::new(brace3.line, brace3.character + 4);
    let actions3 = request_code_actions(&client, 22, &uri3, Range::new(brace3, brace3));
    assert!(
        !actions3.iter().any(|a| a.title == "Add 'return' keyword"),
        "must not offer Add 'return' when trailing expr type mismatches: {:?}",
        actions3.iter().map(|a| &a.title).collect::<Vec<_>>()
    );
    assert!(
        !actions3
            .iter()
            .any(|a| a.title == "Change return type to 'Unit'"),
        "must not offer Change return type to 'Unit' on override method: {:?}",
        actions3.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    shutdown_server(&client, handle);
}

#[test]
fn spec_0392_901_move_from_borrowed_binding_l0133_quickfix() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. Implicit borrowed parameter moved into `own` parameter -> `Change parameter 't' to 'own'`.
    let src1 = "\
class Token {}
fun consume(own t: Token): Unit {}
fun forward(t: Token): Unit {
    consume(t)
}
";
    let uri1 = test_uri("l0133_implicit_borrow.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(
        has_diag_code(&d1, "L0133"),
        "expected L0133 when moving borrowed param: {:?}",
        d1.diagnostics
    );
    let pos1 = pos_of(src1, "consume(t)", 0);
    let pos1 = Position::new(pos1.line, pos1.character + 8);
    let actions1 = request_code_actions(&client, 30, &uri1, Range::new(pos1, pos1));
    let fix1 = actions1
        .iter()
        .find(|a| a.title == "Change parameter 't' to 'own'")
        .unwrap_or_else(|| {
            panic!(
                "expected Change parameter 't' to 'own' quickfix, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix1.kind, Some(CodeActionKind::QUICKFIX));
    assert_eq!(fix1.is_preferred, Some(true));
    let updated1 = apply_workspace_edit(src1, fix1.edit.as_ref().expect("edit"));
    assert!(
        updated1.contains("fun forward(own t: Token): Unit {"),
        "expected own added to parameter:\n{updated1}"
    );
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(
        after1.diagnostics.is_empty(),
        "expected 0 diagnostics after adding own to param, got: {:?}\nsource:\n{updated1}",
        after1.diagnostics
    );

    // 2. Explicit `borrow` modifier -> replaces `borrow` with `own`.
    let src2 = "\
class Token {}
fun bounce(borrow item: Token): Token {
    return item
}
";
    let uri2 = test_uri("l0133_explicit_borrow.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(
        has_diag_code(&d2, "L0133"),
        "expected L0133 when returning explicit borrow param: {:?}",
        d2.diagnostics
    );
    let pos2 = pos_of(src2, "return item", 0);
    let pos2 = Position::new(pos2.line, pos2.character + 7);
    let actions2 = request_code_actions(&client, 31, &uri2, Range::new(pos2, pos2));
    let fix2 = actions2
        .iter()
        .find(|a| a.title == "Change parameter 'item' to 'own'")
        .unwrap_or_else(|| {
            panic!(
                "expected Change parameter 'item' to 'own' quickfix, got: {:?}",
                actions2.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let updated2 = apply_workspace_edit(src2, fix2.edit.as_ref().expect("edit"));
    assert!(
        updated2.contains("fun bounce(own item: Token): Token {"),
        "expected borrow replaced with own:\n{updated2}"
    );
    let after2 = change_doc(&client, &uri2, 2, &updated2);
    assert!(
        after2.diagnostics.is_empty(),
        "expected 0 diagnostics after borrow->own fix, got: {:?}\nsource:\n{updated2}",
        after2.diagnostics
    );

    // 3. Negative guard: `override` method must NOT offer changing parameter to `own`.
    let src3 = "\
class Token {}
fun consume(own t: Token): Unit {}
interface Sink {
    fun accept(t: Token): Unit
}
class BadSink : Sink {
    override fun accept(t: Token): Unit {
        consume(t)
    }
}
";
    let uri3 = test_uri("l0133_override_guard.ko");
    let d3 = open_doc(&client, &uri3, src3);
    assert!(
        has_diag_code(&d3, "L0133"),
        "expected L0133 on override method param move: {:?}",
        d3.diagnostics
    );
    let pos3 = pos_of(src3, "consume(t)", 0);
    let pos3 = Position::new(pos3.line, pos3.character + 8);
    let actions3 = request_code_actions(&client, 32, &uri3, Range::new(pos3, pos3));
    assert!(
        !actions3
            .iter()
            .any(|a| a.title.starts_with("Change parameter ")),
        "must not offer parameter mode change on override method: {:?}",
        actions3.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    // 4. Negative guard: moving `this` from a non-owning method must NOT offer `Change parameter ...`.
    let src4 = "\
class Box {
    fun take(): Box {
        return this
    }
}
";
    let uri4 = test_uri("l0133_this_guard.ko");
    let d4 = open_doc(&client, &uri4, src4);
    assert!(
        has_diag_code(&d4, "L0133"),
        "expected L0133 when moving this from non-owning method: {:?}",
        d4.diagnostics
    );
    let pos4 = pos_of(src4, "return this", 0);
    let pos4 = Position::new(pos4.line, pos4.character + 7);
    let actions4 = request_code_actions(&client, 33, &uri4, Range::new(pos4, pos4));
    assert!(
        !actions4
            .iter()
            .any(|a| a.title.starts_with("Change parameter ")),
        "must not offer parameter mode change for this receiver: {:?}",
        actions4.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    // 5. L0138: `move` closure capturing a borrowed non-Copyable parameter -> `Change parameter 'label' to 'own'`.
    let src5 = "\
fun makePrinter(label: String): () -> Unit = move { println(label) }
";
    let uri5 = test_uri("l0138_move_capture.ko");
    let d5 = open_doc(&client, &uri5, src5);
    assert!(
        has_diag_code(&d5, "L0138"),
        "expected L0138 when move closure captures borrowed String: {:?}",
        d5.diagnostics
    );
    let pos5 = pos_of(src5, "println(label)", 0);
    let pos5 = Position::new(pos5.line, pos5.character + 8);
    let actions5 = request_code_actions(&client, 34, &uri5, Range::new(pos5, pos5));
    let fix5 = actions5
        .iter()
        .find(|a| a.title == "Change parameter 'label' to 'own'")
        .unwrap_or_else(|| {
            panic!(
                "expected Change parameter 'label' to 'own' quickfix for L0138, got: {:?}",
                actions5.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix5.kind, Some(CodeActionKind::QUICKFIX));
    assert_eq!(fix5.is_preferred, Some(true));
    let updated5 = apply_workspace_edit(src5, fix5.edit.as_ref().expect("edit"));
    assert!(
        updated5
            .contains("fun makePrinter(own label: String): () -> Unit = move { println(label) }"),
        "expected own added to move-captured param:\n{updated5}"
    );
    let after5 = change_doc(&client, &uri5, 2, &updated5);
    assert!(
        after5.diagnostics.is_empty(),
        "expected 0 diagnostics after L0138 param->own fix, got: {:?}\nsource:\n{updated5}",
        after5.diagnostics
    );

    shutdown_server(&client, handle);
}
