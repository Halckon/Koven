//! SPEC-0392 §905–§907 端到端 LSP 集成测试：
//! - §905 `L0054`/`L0148`/`L0149` 导入卫生 QuickFix（移除通配符导入别名、移除未解析/不可见导入，守护表达式中 `L0149` 不误触发）
//! - §906 `Lift assignment out of 'if'` 重构（统一 `if`-`else if`-`else` 同目标简单赋值 `=`，守护不同目标与复合赋值 `+=`）
//! - §907 `Remove redundant parentheses` 重构（高优先级子式与根/分隔上下文去冗余括号，守护 `(a + b) * c` 与 `a - (b - c)` 优先级安全）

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
    format!("file:///batch905/{name}").parse().expect("uri")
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
    only: Option<Vec<CodeActionKind>>,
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
                    only,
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
fn spec_0392_905_import_hygiene_l0054_l0148_l0149_quickfix() {
    let (client, handle) = spawn_server();

    let lib_uri = test_uri("lib/Lib.ko");
    let lib_src = "\
package lib

public fun helper(): Int = 1
private fun secret(): Int = 2
";
    let w_uri = test_uri("app/Wildcard.ko");
    let w_src = "\
package app
import lib.* as l

fun main(): Int = helper()
";
    let u_uri = test_uri("app/Unresolved.ko");
    let u_src = "\
package app
import missing.Ghost

fun run(): Int = 1
";
    let inv_uri = test_uri("app/Invisible.ko");
    let inv_src = "\
package app
import lib.secret

fun runInv(): Int = 1
";
    let guard_uri = test_uri("app/Guard.ko");
    let guard_src = "\
package app

fun callSecret(): Int = lib.secret()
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
                {"root": "src", "logicalPath": "lib/Lib.ko", "uri": lib_uri.as_str(), "text": lib_src},
                {"root": "src", "logicalPath": "app/Wildcard.ko", "uri": w_uri.as_str(), "text": w_src},
                {"root": "src", "logicalPath": "app/Unresolved.ko", "uri": u_uri.as_str(), "text": u_src},
                {"root": "src", "logicalPath": "app/Invisible.ko", "uri": inv_uri.as_str(), "text": inv_src},
                {"root": "src", "logicalPath": "app/Guard.ko", "uri": guard_uri.as_str(), "text": guard_src}
            ]
        }}})),
    );
    let pubs = receive_publications(&client, 5);
    let d_w = pubs.iter().find(|p| p.uri == w_uri).expect("d_w");
    let d_u = pubs.iter().find(|p| p.uri == u_uri).expect("d_u");
    let d_inv = pubs.iter().find(|p| p.uri == inv_uri).expect("d_inv");
    let d_guard = pubs.iter().find(|p| p.uri == guard_uri).expect("d_guard");

    // 1. L0054: wildcard import alias -> `Remove alias from wildcard import`.
    assert!(
        has_diag_code(d_w, "L0054"),
        "expected L0054 on wildcard alias: {:?}",
        d_w.diagnostics
    );
    let pos_w = pos_of(w_src, "as l", 0);
    let actions_w = request_code_actions(
        &client,
        10,
        &w_uri,
        Range::new(pos_w, pos_w),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix_w = actions_w
        .iter()
        .find(|a| a.title == "Remove alias from wildcard import")
        .unwrap_or_else(|| {
            panic!(
                "expected L0054 Remove alias quickfix, got: {:?}",
                actions_w.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix_w.is_preferred, Some(true));
    let updated_w = apply_workspace_edit(w_src, fix_w.edit.as_ref().expect("edit"));
    assert!(
        updated_w.contains("import lib.*\n"),
        "expected alias stripped from wildcard import:\n{updated_w}"
    );
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: w_uri.clone(),
                language_id: "koven".to_owned(),
                version: 1,
                text: updated_w.clone(),
            },
        })
        .expect("didOpen"),
    );
    let pubs_w = receive_publications(&client, 5);
    let after_w = pubs_w.iter().find(|p| p.uri == w_uri).expect("after_w");
    assert!(
        after_w.diagnostics.is_empty(),
        "expected 0 diagnostics after L0054 fix, got: {:?}\nsource:\n{updated_w}",
        after_w.diagnostics
    );

    // 2. L0148: unresolved import target -> `Remove unresolved import`.
    assert!(
        has_diag_code(d_u, "L0148"),
        "expected L0148 on unresolved import: {:?}",
        d_u.diagnostics
    );
    let pos_u = pos_of(u_src, "missing", 0);
    let actions_u = request_code_actions(
        &client,
        11,
        &u_uri,
        Range::new(pos_u, pos_u),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix_u = actions_u
        .iter()
        .find(|a| a.title == "Remove unresolved import")
        .unwrap_or_else(|| {
            panic!(
                "expected L0148 Remove unresolved import quickfix, got: {:?}",
                actions_u.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix_u.is_preferred, Some(true));
    let updated_u = apply_workspace_edit(u_src, fix_u.edit.as_ref().expect("edit"));
    assert!(
        !updated_u.contains("missing.Ghost"),
        "expected unresolved import removed:\n{updated_u}"
    );
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: u_uri.clone(),
                language_id: "koven".to_owned(),
                version: 1,
                text: updated_u.clone(),
            },
        })
        .expect("didOpen"),
    );
    let pubs_u = receive_publications(&client, 5);
    let after_u = pubs_u.iter().find(|p| p.uri == u_uri).expect("after_u");
    assert!(
        after_u.diagnostics.is_empty(),
        "expected 0 diagnostics after L0148 fix, got: {:?}\nsource:\n{updated_u}",
        after_u.diagnostics
    );

    // 3. L0149: inaccessible import target -> `Remove inaccessible import`.
    assert!(
        has_diag_code(d_inv, "L0149"),
        "expected L0149 on private import: {:?}",
        d_inv.diagnostics
    );
    let pos_inv = pos_of(inv_src, "secret", 0);
    let actions_inv = request_code_actions(
        &client,
        12,
        &inv_uri,
        Range::new(pos_inv, pos_inv),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix_inv = actions_inv
        .iter()
        .find(|a| a.title == "Remove inaccessible import")
        .unwrap_or_else(|| {
            panic!(
                "expected L0149 Remove inaccessible import quickfix, got: {:?}",
                actions_inv.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix_inv.is_preferred, Some(true));
    let updated_inv = apply_workspace_edit(inv_src, fix_inv.edit.as_ref().expect("edit"));
    assert!(
        !updated_inv.contains("import lib.secret"),
        "expected inaccessible import removed:\n{updated_inv}"
    );
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: inv_uri.clone(),
                language_id: "koven".to_owned(),
                version: 1,
                text: updated_inv.clone(),
            },
        })
        .expect("didOpen"),
    );
    let pubs_inv = receive_publications(&client, 5);
    let after_inv = pubs_inv
        .iter()
        .find(|p| p.uri == inv_uri)
        .expect("after_inv");
    assert!(
        after_inv.diagnostics.is_empty(),
        "expected 0 diagnostics after L0149 fix, got: {:?}\nsource:\n{updated_inv}",
        after_inv.diagnostics
    );

    // 4. Negative guard: qualified `lib.secret()` in expression body (also L0149) must NOT
    //    offer `Remove inaccessible import`.
    assert!(
        has_diag_code(d_guard, "L0149"),
        "expected L0149 on qualified private call: {:?}",
        d_guard.diagnostics
    );
    let pos_g = pos_of(guard_src, "secret()", 0);
    let actions_g = request_code_actions(
        &client,
        13,
        &guard_uri,
        Range::new(pos_g, pos_g),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    assert!(
        !actions_g
            .iter()
            .any(|a| a.title == "Remove inaccessible import"),
        "must not offer import removal for qualified expression L0149: {:?}",
        actions_g.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    shutdown_server(&client, handle);
}

#[test]
fn spec_0392_906_lift_assignment_out_of_if_refactor() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. Lift plain `=` assignment out of `if` - `else if` - `else`.
    let src1 = "\
fun pick(a: Boolean, b: Boolean): Int {
    var out = 0
    if (a) {
        out = 1
    } else if (b) {
        out = 2
    } else {
        out = 3
    }
    return out
}
";
    let uri1 = test_uri("lift_assign.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(d1.diagnostics.is_empty(), "diags: {:?}", d1.diagnostics);
    let pos1 = pos_of(src1, "if (a)", 0);
    let actions1 = request_code_actions(
        &client,
        20,
        &uri1,
        Range::new(pos1, pos1),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let act1 = actions1
        .iter()
        .find(|a| a.title == "Lift assignment out of 'if'")
        .unwrap_or_else(|| {
            panic!(
                "expected Lift assignment out of 'if' refactor, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(act1.kind, Some(CodeActionKind::REFACTOR_REWRITE));
    let updated1 = apply_workspace_edit(src1, act1.edit.as_ref().expect("edit"));
    assert!(
        updated1.contains("    out = if (a)")
            && !updated1.contains("out = 1")
            && !updated1.contains("out = 3"),
        "expected assignment lifted out of if:\n{updated1}"
    );
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(
        after1.diagnostics.is_empty(),
        "expected 0 diagnostics after lifting assignment, got: {:?}\nsource:\n{updated1}",
        after1.diagnostics
    );

    // 2. Negative guard: mismatched targets must NOT offer lifting.
    let src2 = "\
fun split(flag: Boolean): Int {
    var a = 0
    var b = 0
    if (flag) {
        a = 1
    } else {
        b = 2
    }
    return a + b
}
";
    let uri2 = test_uri("lift_assign_mismatch.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(d2.diagnostics.is_empty(), "diags: {:?}", d2.diagnostics);
    let pos2 = pos_of(src2, "if (flag)", 0);
    let actions2 = request_code_actions(
        &client,
        21,
        &uri2,
        Range::new(pos2, pos2),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    assert!(
        !actions2
            .iter()
            .any(|a| a.title == "Lift assignment out of 'if'"),
        "must not lift assignment when targets differ: {:?}",
        actions2.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    // 3. Negative guard: compound assignment `+=` must NOT offer plain lifting.
    let src3 = "\
fun bump(flag: Boolean): Int {
    var total = 0
    if (flag) {
        total += 1
    } else {
        total += 2
    }
    return total
}
";
    let uri3 = test_uri("lift_assign_compound.ko");
    let d3 = open_doc(&client, &uri3, src3);
    assert!(d3.diagnostics.is_empty(), "diags: {:?}", d3.diagnostics);
    let pos3 = pos_of(src3, "if (flag)", 0);
    let actions3 = request_code_actions(
        &client,
        22,
        &uri3,
        Range::new(pos3, pos3),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    assert!(
        !actions3
            .iter()
            .any(|a| a.title == "Lift assignment out of 'if'"),
        "must not lift compound += assignment: {:?}",
        actions3.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    shutdown_server(&client, handle);
}

#[test]
fn spec_0392_907_remove_redundant_parentheses_refactor() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. Higher-precedence inner binary expression: `(a * b) + c` -> `a * b + c`.
    let src1 = "\
fun calc(a: Int, b: Int, c: Int): Int {
    val v = (a * b) + c
    return v
}
";
    let uri1 = test_uri("parens_prec.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(d1.diagnostics.is_empty(), "diags: {:?}", d1.diagnostics);
    let pos1 = pos_of(src1, "(a * b)", 0);
    let actions1 = request_code_actions(
        &client,
        30,
        &uri1,
        Range::new(pos1, pos1),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let act1 = actions1
        .iter()
        .find(|a| a.title == "Remove redundant parentheses")
        .unwrap_or_else(|| {
            panic!(
                "expected Remove redundant parentheses on (a * b) + c, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(act1.kind, Some(CodeActionKind::REFACTOR_REWRITE));
    let updated1 = apply_workspace_edit(src1, act1.edit.as_ref().expect("edit"));
    assert!(
        updated1.contains("val v = a * b + c"),
        "expected redundant parens removed:\n{updated1}"
    );
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(
        after1.diagnostics.is_empty(),
        "expected 0 diagnostics after removing parens, got: {:?}\nsource:\n{updated1}",
        after1.diagnostics
    );

    // 2. Root/delimiter context: `return (a + b)` -> `return a + b`.
    let src2 = "\
fun sum(a: Int, b: Int): Int {
    return (a + b)
}
";
    let uri2 = test_uri("parens_return.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(d2.diagnostics.is_empty(), "diags: {:?}", d2.diagnostics);
    let pos2 = pos_of(src2, "(a + b)", 0);
    let actions2 = request_code_actions(
        &client,
        31,
        &uri2,
        Range::new(pos2, pos2),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let act2 = actions2
        .iter()
        .find(|a| a.title == "Remove redundant parentheses")
        .unwrap_or_else(|| {
            panic!(
                "expected Remove redundant parentheses on return (a + b), got: {:?}",
                actions2.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let updated2 = apply_workspace_edit(src2, act2.edit.as_ref().expect("edit"));
    assert!(
        updated2.contains("return a + b"),
        "expected parens removed in return:\n{updated2}"
    );
    let after2 = change_doc(&client, &uri2, 2, &updated2);
    assert!(
        after2.diagnostics.is_empty(),
        "expected 0 diagnostics after removing return parens, got: {:?}\nsource:\n{updated2}",
        after2.diagnostics
    );

    // 3. Negative guard: lower-precedence child `(a + b) * c` must NOT offer removal.
    let src3 = "\
fun scaled(a: Int, b: Int, c: Int): Int {
    return (a + b) * c
}
";
    let uri3 = test_uri("parens_needed_prec.ko");
    let d3 = open_doc(&client, &uri3, src3);
    assert!(d3.diagnostics.is_empty(), "diags: {:?}", d3.diagnostics);
    let pos3 = pos_of(src3, "(a + b)", 0);
    let actions3 = request_code_actions(
        &client,
        32,
        &uri3,
        Range::new(pos3, pos3),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    assert!(
        !actions3
            .iter()
            .any(|a| a.title == "Remove redundant parentheses"),
        "must not remove necessary parens in (a + b) * c: {:?}",
        actions3.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    // 4. Negative guard: right child of non-associative subtraction `a - (b - c)` must NOT offer removal.
    let src4 = "\
fun diff(a: Int, b: Int, c: Int): Int {
    return a - (b - c)
}
";
    let uri4 = test_uri("parens_needed_assoc.ko");
    let d4 = open_doc(&client, &uri4, src4);
    assert!(d4.diagnostics.is_empty(), "diags: {:?}", d4.diagnostics);
    let pos4 = pos_of(src4, "(b - c)", 0);
    let actions4 = request_code_actions(
        &client,
        33,
        &uri4,
        Range::new(pos4, pos4),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    assert!(
        !actions4
            .iter()
            .any(|a| a.title == "Remove redundant parentheses"),
        "must not remove necessary parens in a - (b - c): {:?}",
        actions4.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    shutdown_server(&client, handle);
}
