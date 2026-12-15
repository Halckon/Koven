//! SPEC-0392 §908–§910 端到端 LSP 集成测试：
//! - §908 `L0026`/`L0036`/`L0044` 尾随逗号 QuickFix（函数参数、调用实参、解构绑定）
//! - §909 `L0022`（`const` 缺 `val` / 误写 `const var`）与 `L0077`（`companion object` 退役语法）QuickFix 及负向守卫
//! - §910 `Simplify boolean expression` 重构（`== true`/`== false`/`!!x`/`if (c) true else false`，并严格守护可空 `Boolean?`）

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
    format!("file:///batch908/{name}").parse().expect("uri")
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
fn spec_0392_908_trailing_comma_l0026_l0036_l0044_quickfix() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. L0026: trailing comma in parameter list.
    let src1 = "\
fun add(a: Int, b: Int,): Int = a + b
";
    let uri1 = test_uri("trailing_param.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(
        has_diag_code(&d1, "L0026"),
        "expected L0026 on param trailing comma: {:?}",
        d1.diagnostics
    );
    let pos1 = pos_of(src1, ",)", 0);
    let actions1 = request_code_actions(
        &client,
        10,
        &uri1,
        Range::new(pos1, pos1),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix1 = actions1
        .iter()
        .find(|a| a.title == "Remove trailing comma")
        .unwrap_or_else(|| {
            panic!(
                "expected L0026 Remove trailing comma quickfix, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix1.is_preferred, Some(true));
    let updated1 = apply_workspace_edit(src1, fix1.edit.as_ref().expect("edit"));
    assert_eq!(updated1, "fun add(a: Int, b: Int): Int = a + b\n");
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(
        after1.diagnostics.is_empty(),
        "expected 0 diagnostics after L0026 fix: {:?}",
        after1.diagnostics
    );

    // 2. L0036: trailing comma in call arguments.
    let src2 = "\
fun add(a: Int, b: Int): Int = a + b
fun main(): Int = add(1, 2,)
";
    let uri2 = test_uri("trailing_arg.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(
        has_diag_code(&d2, "L0036"),
        "expected L0036 on arg trailing comma: {:?}",
        d2.diagnostics
    );
    let pos2 = pos_of(src2, ",)", 0);
    let actions2 = request_code_actions(
        &client,
        11,
        &uri2,
        Range::new(pos2, pos2),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix2 = actions2
        .iter()
        .find(|a| a.title == "Remove trailing comma")
        .unwrap_or_else(|| {
            panic!(
                "expected L0036 Remove trailing comma quickfix, got: {:?}",
                actions2.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix2.is_preferred, Some(true));
    let updated2 = apply_workspace_edit(src2, fix2.edit.as_ref().expect("edit"));
    assert!(updated2.contains("add(1, 2)\n"), "updated:\n{updated2}");
    let after2 = change_doc(&client, &uri2, 2, &updated2);
    assert!(
        after2.diagnostics.is_empty(),
        "expected 0 diagnostics after L0036 fix: {:?}",
        after2.diagnostics
    );

    // 3. L0044: trailing comma in destructuring declaration.
    let src3 = "\
value class Pair2(val x: Int, val y: Int)
fun sum(p: Pair2): Int {
    val (x, y,) = p
    return x + y
}
";
    let uri3 = test_uri("trailing_destr.ko");
    let d3 = open_doc(&client, &uri3, src3);
    assert!(
        has_diag_code(&d3, "L0044"),
        "expected L0044 on destructuring trailing comma: {:?}",
        d3.diagnostics
    );
    let pos3 = pos_of(src3, ",)", 0);
    let actions3 = request_code_actions(
        &client,
        12,
        &uri3,
        Range::new(pos3, pos3),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix3 = actions3
        .iter()
        .find(|a| a.title == "Remove trailing comma")
        .unwrap_or_else(|| {
            panic!(
                "expected L0044 Remove trailing comma quickfix, got: {:?}",
                actions3.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix3.is_preferred, Some(true));
    let updated3 = apply_workspace_edit(src3, fix3.edit.as_ref().expect("edit"));
    assert!(updated3.contains("val (x, y) = p"), "updated:\n{updated3}");
    let after3 = change_doc(&client, &uri3, 2, &updated3);
    assert!(
        after3.diagnostics.is_empty(),
        "expected 0 diagnostics after L0044 fix: {:?}",
        after3.diagnostics
    );

    shutdown_server(&client, handle);
}

#[test]
fn spec_0392_909_const_val_l0022_and_companion_object_l0077_quickfix() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. L0022 missing `val`: `const LIMIT: Int = 10` -> `const val LIMIT: Int = 10`.
    let src1 = "\
const LIMIT: Int = 10
";
    let uri1 = test_uri("const_missing_val.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(
        has_diag_code(&d1, "L0022"),
        "expected L0022 on missing val after const: {:?}",
        d1.diagnostics
    );
    let pos1 = pos_of(src1, "LIMIT", 0);
    let actions1 = request_code_actions(
        &client,
        20,
        &uri1,
        Range::new(pos1, pos1),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix1 = actions1
        .iter()
        .find(|a| a.title == "Insert 'val' after 'const'")
        .unwrap_or_else(|| {
            panic!(
                "expected L0022 Insert 'val' quickfix, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix1.is_preferred, Some(true));
    let updated1 = apply_workspace_edit(src1, fix1.edit.as_ref().expect("edit"));
    assert_eq!(updated1, "const val LIMIT: Int = 10\n");
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(
        after1.diagnostics.is_empty(),
        "expected 0 diagnostics after L0022 insert fix: {:?}",
        after1.diagnostics
    );

    // 2. L0022 wrong `var`: `const var LIMIT: Int = 10` -> `const val LIMIT: Int = 10`.
    let src2 = "\
const var LIMIT: Int = 10
";
    let uri2 = test_uri("const_var.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(
        has_diag_code(&d2, "L0022"),
        "expected L0022 on const var: {:?}",
        d2.diagnostics
    );
    let pos2 = pos_of(src2, "var", 0);
    let actions2 = request_code_actions(
        &client,
        21,
        &uri2,
        Range::new(pos2, pos2),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix2 = actions2
        .iter()
        .find(|a| a.title == "Replace 'var' with 'val'")
        .unwrap_or_else(|| {
            panic!(
                "expected L0022 Replace 'var' quickfix, got: {:?}",
                actions2.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix2.is_preferred, Some(true));
    let updated2 = apply_workspace_edit(src2, fix2.edit.as_ref().expect("edit"));
    assert_eq!(updated2, "const val LIMIT: Int = 10\n");
    let after2 = change_doc(&client, &uri2, 2, &updated2);
    assert!(
        after2.diagnostics.is_empty(),
        "expected 0 diagnostics after L0022 replace fix: {:?}",
        after2.diagnostics
    );

    // 3. L0077 `companion object { ... }` -> `Remove 'object' from 'companion'`.
    let src3 = "\
class Box {
    companion object {
        fun zero(): Int = 0
    }
}
";
    let uri3 = test_uri("companion_obj.ko");
    let d3 = open_doc(&client, &uri3, src3);
    assert!(
        has_diag_code(&d3, "L0077"),
        "expected L0077 on companion object: {:?}",
        d3.diagnostics
    );
    let pos3 = pos_of(src3, "object", 0);
    let actions3 = request_code_actions(
        &client,
        22,
        &uri3,
        Range::new(pos3, pos3),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix3 = actions3
        .iter()
        .find(|a| a.title == "Remove 'object' from 'companion'")
        .unwrap_or_else(|| {
            panic!(
                "expected L0077 Remove 'object' quickfix, got: {:?}",
                actions3.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix3.is_preferred, Some(true));
    let updated3 = apply_workspace_edit(src3, fix3.edit.as_ref().expect("edit"));
    assert!(
        updated3.contains("    companion {\n"),
        "expected clean `companion {{`:\n{updated3}"
    );
    let after3 = change_doc(&client, &uri3, 2, &updated3);
    assert!(
        after3.diagnostics.is_empty(),
        "expected 0 diagnostics after L0077 fix: {:?}",
        after3.diagnostics
    );

    // 4. Negative guard: duplicate `companion` (also L0077) must NOT offer `Remove 'object' from 'companion'`.
    let src4 = "\
class Dup {
    companion {
        fun a(): Int = 1
    }
    companion {
        fun b(): Int = 2
    }
}
";
    let uri4 = test_uri("companion_dup.ko");
    let d4 = open_doc(&client, &uri4, src4);
    assert!(
        has_diag_code(&d4, "L0077"),
        "expected L0077 on duplicate companion: {:?}",
        d4.diagnostics
    );
    let pos4 = pos_of(src4, "companion", 1);
    let actions4 = request_code_actions(
        &client,
        23,
        &uri4,
        Range::new(pos4, pos4),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    assert!(
        !actions4
            .iter()
            .any(|a| a.title == "Remove 'object' from 'companion'"),
        "must not offer object removal on duplicate companion: {:?}",
        actions4.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    shutdown_server(&client, handle);
}

#[test]
fn spec_0392_910_simplify_boolean_expression_refactor() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. `flag == true` -> `flag` and `flag == false` -> `!flag`.
    let src1 = "\
fun check(flag: Boolean): Boolean {
    val a = flag == true
    val b = flag == false
    return a && b
}
";
    let uri1 = test_uri("bool_eq.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(d1.diagnostics.is_empty(), "diags: {:?}", d1.diagnostics);

    let pos1a = pos_of(src1, "==", 0);
    let acts1a = request_code_actions(
        &client,
        30,
        &uri1,
        Range::new(pos1a, pos1a),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let act1a = acts1a
        .iter()
        .find(|a| a.title == "Simplify boolean expression")
        .unwrap_or_else(|| {
            panic!(
                "expected Simplify boolean expression on flag == true, got: {:?}",
                acts1a.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let upd1a = apply_workspace_edit(src1, act1a.edit.as_ref().expect("edit"));
    assert!(upd1a.contains("val a = flag\n"), "upd1a:\n{upd1a}");

    let pos1b = pos_of(src1, "==", 1);
    let acts1b = request_code_actions(
        &client,
        31,
        &uri1,
        Range::new(pos1b, pos1b),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let act1b = acts1b
        .iter()
        .find(|a| a.title == "Simplify boolean expression")
        .unwrap_or_else(|| {
            panic!(
                "expected Simplify boolean expression on flag == false, got: {:?}",
                acts1b.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let upd1b = apply_workspace_edit(src1, act1b.edit.as_ref().expect("edit"));
    assert!(upd1b.contains("val b = !flag\n"), "upd1b:\n{upd1b}");
    let after1 = change_doc(&client, &uri1, 2, &upd1b);
    assert!(
        after1.diagnostics.is_empty(),
        "diags: {:?}",
        after1.diagnostics
    );

    // 2. Double negation `!(!flag)` -> `flag` (Koven lexes `!!` as postfix non-null assert).
    let src2 = "\
fun dbl(flag: Boolean): Boolean = !(!flag)
";
    let uri2 = test_uri("bool_double_not.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(d2.diagnostics.is_empty(), "diags: {:?}", d2.diagnostics);
    let pos2 = pos_of(src2, "!(!", 0);
    let acts2 = request_code_actions(
        &client,
        32,
        &uri2,
        Range::new(pos2, pos2),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let act2 = acts2
        .iter()
        .find(|a| a.title == "Simplify boolean expression")
        .unwrap_or_else(|| {
            panic!(
                "expected Simplify boolean expression on !(!flag), got: {:?}",
                acts2.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let upd2 = apply_workspace_edit(src2, act2.edit.as_ref().expect("edit"));
    assert_eq!(upd2, "fun dbl(flag: Boolean): Boolean = flag\n");
    let after2 = change_doc(&client, &uri2, 2, &upd2);
    assert!(
        after2.diagnostics.is_empty(),
        "diags: {:?}",
        after2.diagnostics
    );

    // 3. `if (a < b) false else true` -> `a >= b`.
    let src3 = "\
fun cmp(a: Int, b: Int): Boolean {
    return if (a < b) false else true
}
";
    let uri3 = test_uri("bool_if.ko");
    let d3 = open_doc(&client, &uri3, src3);
    assert!(d3.diagnostics.is_empty(), "diags: {:?}", d3.diagnostics);
    let pos3 = pos_of(src3, "if (a < b)", 0);
    let acts3 = request_code_actions(
        &client,
        33,
        &uri3,
        Range::new(pos3, pos3),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let act3 = acts3
        .iter()
        .find(|a| a.title == "Simplify boolean expression")
        .unwrap_or_else(|| {
            panic!(
                "expected Simplify boolean expression on if-bool, got: {:?}",
                acts3.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let upd3 = apply_workspace_edit(src3, act3.edit.as_ref().expect("edit"));
    assert!(upd3.contains("return a >= b\n"), "upd3:\n{upd3}");
    let after3 = change_doc(&client, &uri3, 2, &upd3);
    assert!(
        after3.diagnostics.is_empty(),
        "diags: {:?}",
        after3.diagnostics
    );

    // 4. Negative guard: nullable `Boolean?` comparison `maybe == true` MUST NOT simplify.
    let src4 = "\
fun nullableCheck(maybe: Boolean?): Boolean = maybe == true
";
    let uri4 = test_uri("bool_nullable_guard.ko");
    let d4 = open_doc(&client, &uri4, src4);
    assert!(d4.diagnostics.is_empty(), "diags: {:?}", d4.diagnostics);
    let pos4 = pos_of(src4, "==", 0);
    let acts4 = request_code_actions(
        &client,
        34,
        &uri4,
        Range::new(pos4, pos4),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    assert!(
        !acts4
            .iter()
            .any(|a| a.title == "Simplify boolean expression"),
        "must not simplify nullable Boolean? comparison: {:?}",
        acts4.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    shutdown_server(&client, handle);
}
