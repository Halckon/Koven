//! SPEC-0392 §839–§841 端到端 LSP 回归测试（表达式体/块体互转重构、`L0098` 补全方法体、`L0120` 具名实参纠错与去标签）。

use super::*;
use lsp_types::{
    ClientCapabilities, CodeActionClientCapabilities, CodeActionContext, CodeActionKind,
    CodeActionLiteralSupport, CodeActionOrCommand, CodeActionParams, NumberOrString, Range,
    TextDocumentClientCapabilities, TextDocumentIdentifier, TextEdit, WorkspaceEdit,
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

fn test_uri(name: &str) -> lsp_types::Uri {
    format!("file:///batch839/{name}").parse().expect("uri")
}

fn initialize_with_code_action_caps(client: &Connection) -> InitializeResult {
    let capabilities = ClientCapabilities {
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

fn open_doc(client: &Connection, uri: &lsp_types::Uri, text: &str) -> PublishDiagnosticsParams {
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
    uri: &lsp_types::Uri,
    version: i32,
    text: &str,
) -> PublishDiagnosticsParams {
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
    uri: &lsp_types::Uri,
    range: Range,
    only: Option<Vec<CodeActionKind>>,
) -> Vec<CodeActionOrCommand> {
    let params = CodeActionParams {
        text_document: TextDocumentIdentifier { uri: uri.clone() },
        range,
        context: CodeActionContext {
            diagnostics: vec![],
            only,
            trigger_kind: None,
        },
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
    };
    client
        .sender
        .send(Message::Request(Request {
            id: RequestId::from(id),
            method: CodeActionRequest::METHOD.to_owned(),
            params: serde_json::to_value(params).expect("codeAction params"),
        }))
        .expect("codeAction request");
    let Message::Response(resp) = client.receiver.recv_timeout(TIMEOUT).expect("response") else {
        panic!("expected codeAction response");
    };
    assert_eq!(resp.id, RequestId::from(id));
    serde_json::from_value(resp.response_result.expect("result")).expect("actions")
}

fn apply_workspace_edit(text: &str, uri: &lsp_types::Uri, edit: &WorkspaceEdit) -> String {
    let edits: Vec<TextEdit> = if let Some(changes) = &edit.changes {
        changes.get(uri).cloned().unwrap_or_default()
    } else if let Some(lsp_types::DocumentChanges::Edits(doc_edits)) = &edit.document_changes {
        doc_edits
            .iter()
            .filter(|de| &de.text_document.uri == uri)
            .flat_map(|de| {
                de.edits.iter().map(|e| match e {
                    lsp_types::OneOf::Left(te) => te.clone(),
                    lsp_types::OneOf::Right(ae) => ae.text_edit.clone(),
                })
            })
            .collect()
    } else {
        vec![]
    };
    let line_starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(idx, _)| idx + 1))
        .collect();
    let offset_of = |pos: Position| -> usize {
        let line_start = line_starts[pos.line as usize];
        let mut utf16 = 0u32;
        for (rel, ch) in text[line_start..].char_indices() {
            if utf16 == pos.character {
                return line_start + rel;
            }
            utf16 += ch.len_utf16() as u32;
        }
        line_start + text[line_start..].len()
    };
    let mut byte_edits: Vec<(usize, usize, &str)> = edits
        .iter()
        .map(|e| {
            (
                offset_of(e.range.start),
                offset_of(e.range.end),
                e.new_text.as_str(),
            )
        })
        .collect();
    byte_edits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let mut out = text.to_owned();
    for (start, end, new_text) in byte_edits {
        out.replace_range(start..end, new_text);
    }
    out
}

fn position_of(text: &str, needle: &str) -> Position {
    let idx = text
        .find(needle)
        .unwrap_or_else(|| panic!("missing needle `{needle}` in:\n{text}"));
    let prefix = &text[..idx];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() as u32;
    let line_start = prefix.rfind('\n').map_or(0, |i| i + 1);
    let character = text[line_start..idx]
        .chars()
        .map(|c| c.len_utf16() as u32)
        .sum();
    Position::new(line, character)
}

/// SPEC-0392 §839: 函数表达式体与块体双向重构（`Convert to block body` <-> `Convert to expression body`）。
#[test]
fn function_body_refactor_converts_expression_and_block_both_ways() {
    let (client, handle) = spawn_server();
    initialize_with_code_action_caps(&client);
    let uri = test_uri("body_refactor.ko");

    let src = "\
package demo

fun sink(x: Int) {}

fun double(x: Int): Int = x * 2

class Runner {
    fun log(x: Int): Unit = sink(x)
}

fun ping() {
    sink(1)
}

fun keepComment(x: Int): Int {
    // important comment
    return x + 1
}

fun multiStmt(x: Int): Int {
    val y = x + 1
    return y
}
";
    let init_diag = open_doc(&client, &uri, src);
    assert!(
        init_diag.diagnostics.is_empty(),
        "expected clean initial file, got {:?}",
        init_diag.diagnostics
    );

    // 1. Expression body -> Block body (non-Unit adds `return`).
    let dbl_pos = position_of(src, "double");
    let actions_1 = request_code_actions(
        &client,
        2,
        &uri,
        Range::new(dbl_pos, dbl_pos),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let to_block = actions_1
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Convert to block body" => Some(ca),
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected Convert to block body, got {actions_1:?}"));
    let after_1 = apply_workspace_edit(src, &uri, to_block.edit.as_ref().expect("edit"));
    assert!(
        after_1.contains("fun double(x: Int): Int {\n    return x * 2\n}\n"),
        "unexpected block body conversion:\n{after_1}"
    );
    let diag_1 = change_doc(&client, &uri, 2, &after_1);
    assert!(
        diag_1.diagnostics.is_empty(),
        "expected 0 diagnostics after expr->block, got {:?}",
        diag_1.diagnostics
    );

    // 2. Round-trip back: Block body -> Expression body.
    let dbl_pos_2 = position_of(&after_1, "return x * 2");
    let actions_2 = request_code_actions(
        &client,
        3,
        &uri,
        Range::new(dbl_pos_2, dbl_pos_2),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let to_expr = actions_2
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Convert to expression body" => {
                Some(ca)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected Convert to expression body, got {actions_2:?}"));
    let after_2 = apply_workspace_edit(&after_1, &uri, to_expr.edit.as_ref().expect("edit"));
    assert!(
        after_2.contains("fun double(x: Int): Int = x * 2\n"),
        "unexpected block->expr round-trip:\n{after_2}"
    );
    let diag_2 = change_doc(&client, &uri, 3, &after_2);
    assert!(
        diag_2.diagnostics.is_empty(),
        "got {:?}",
        diag_2.diagnostics
    );

    // 3. Indented Unit expression body -> Block body without `return`.
    let log_pos = position_of(&after_2, "fun log");
    let actions_3 = request_code_actions(
        &client,
        4,
        &uri,
        Range::new(log_pos, log_pos),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let log_to_block = actions_3
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Convert to block body" => Some(ca),
            _ => None,
        })
        .expect("Convert to block body on Unit method");
    let after_3 = apply_workspace_edit(&after_2, &uri, log_to_block.edit.as_ref().expect("edit"));
    assert!(
        after_3.contains("    fun log(x: Int): Unit {\n        sink(x)\n    }\n"),
        "expected indented Unit block without return, got:\n{after_3}"
    );
    let diag_3 = change_doc(&client, &uri, 4, &after_3);
    assert!(
        diag_3.diagnostics.is_empty(),
        "got {:?}",
        diag_3.diagnostics
    );

    // 4. Implicit-Unit block body -> Expression body adds `: Unit = ...`.
    let ping_pos = position_of(&after_3, "fun ping");
    let actions_4 = request_code_actions(
        &client,
        5,
        &uri,
        Range::new(ping_pos, ping_pos),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let ping_to_expr = actions_4
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Convert to expression body" => {
                Some(ca)
            }
            _ => None,
        })
        .expect("Convert to expression body on implicit Unit block");
    let after_4 = apply_workspace_edit(&after_3, &uri, ping_to_expr.edit.as_ref().expect("edit"));
    assert!(
        after_4.contains("fun ping(): Unit = sink(1)\n"),
        "expected `: Unit = sink(1)`, got:\n{after_4}"
    );
    let diag_4 = change_doc(&client, &uri, 5, &after_4);
    assert!(
        diag_4.diagnostics.is_empty(),
        "got {:?}",
        diag_4.diagnostics
    );

    // 5. Block containing a comment or multiple statements must NOT offer Convert to expression body.
    let comment_pos = position_of(&after_4, "keepComment");
    let actions_comment = request_code_actions(
        &client,
        6,
        &uri,
        Range::new(comment_pos, comment_pos),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    assert!(
        !actions_comment.iter().any(|a| matches!(
            a,
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Convert to expression body"
        )),
        "should not discard comments in block: {actions_comment:?}"
    );

    let multi_pos = position_of(&after_4, "multiStmt");
    let actions_multi = request_code_actions(
        &client,
        7,
        &uri,
        Range::new(multi_pos, multi_pos),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    assert!(
        !actions_multi.iter().any(|a| matches!(
            a,
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Convert to expression body"
        )),
        "should not convert multi-statement block: {actions_multi:?}"
    );

    shutdown_server(&client, handle);
}

/// SPEC-0392 §840: `L0098` (`CONCRETE_MEMBER_BODY`) QuickFix 为具体类无体方法补全方法体。
#[test]
fn concrete_member_body_quickfix_adds_stub_body() {
    let (client, handle) = spawn_server();
    initialize_with_code_action_caps(&client);
    let uri = test_uri("concrete_member_body.ko");

    let src = "\
package demo

interface Contract {
    fun abstractOp(): Int
}

class Service {
    fun ping()
    fun compute(x: Int): Int
}
";
    let diag = open_doc(&client, &uri, src);
    let l0098_count = diag
        .diagnostics
        .iter()
        .filter(|d| matches!(&d.code, Some(NumberOrString::String(c)) if c == "L0098"))
        .count();
    assert_eq!(
        l0098_count, 2,
        "expected 2 L0098 diagnostics, got {:?}",
        diag.diagnostics
    );

    // Interface abstract method must NOT get "Add method body".
    let abs_pos = position_of(src, "abstractOp");
    let abs_actions = request_code_actions(
        &client,
        2,
        &uri,
        Range::new(abs_pos, abs_pos),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    assert!(
        !abs_actions.iter().any(|a| matches!(
            a,
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Add method body"
        )),
        "interface method should not get Add method body: {abs_actions:?}"
    );

    // 1. Unit bodyless concrete method -> `fun ping() {}`.
    let ping_pos = position_of(src, "ping");
    let ping_actions = request_code_actions(
        &client,
        3,
        &uri,
        Range::new(ping_pos, ping_pos),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix_ping = ping_actions
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Add method body" => Some(ca),
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected Add method body on ping, got {ping_actions:?}"));
    assert_eq!(fix_ping.is_preferred, Some(true));
    let after_1 = apply_workspace_edit(src, &uri, fix_ping.edit.as_ref().expect("edit"));
    assert!(
        after_1.contains("    fun ping() {}\n"),
        "expected `fun ping() {{}}`, got:\n{after_1}"
    );
    let _ = change_doc(&client, &uri, 2, &after_1);

    // 2. Non-Unit bodyless concrete method -> `fun compute(x: Int): Int { error("TODO") }`.
    let compute_pos = position_of(&after_1, "compute");
    let compute_actions = request_code_actions(
        &client,
        4,
        &uri,
        Range::new(compute_pos, compute_pos),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix_compute = compute_actions
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Add method body" => Some(ca),
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected Add method body on compute, got {compute_actions:?}"));
    assert_eq!(fix_compute.is_preferred, Some(true));
    let after_2 = apply_workspace_edit(&after_1, &uri, fix_compute.edit.as_ref().expect("edit"));
    assert!(
        after_2.contains("    fun compute(x: Int): Int { error(\"TODO\") }\n"),
        "expected TODO stub body, got:\n{after_2}"
    );
    let final_diag = change_doc(&client, &uri, 3, &after_2);
    assert!(
        final_diag.diagnostics.is_empty(),
        "expected 0 diagnostics after adding both bodies, got {:?}",
        final_diag.diagnostics
    );

    shutdown_server(&client, handle);
}

/// SPEC-0392 §841: `L0120` (`INVALID_NAMED_ARGUMENT`) 拼写纠错建议与内建函数去标签 QuickFix。
#[test]
fn invalid_named_argument_quickfix_suggests_typo_and_removes_intrinsic_label() {
    let (client, handle) = spawn_server();
    initialize_with_code_action_caps(&client);
    let uri = test_uri("invalid_named_arg.ko");

    let src = "\
package demo

class Point(public val x: Int, public val y: Int)

fun connect(host: String, port: Int): Int = port

fun run(): Int {
    val p = Point(xx = 1, y = 2)
    val a = connect(hset = \"localhost\", port = 8080)
    var n = 1
    val prev = replace(target = &n, value = 9)
    return p.x + a + prev + n
}
";
    let diag = open_doc(&client, &uri, src);
    let l0120_count = diag
        .diagnostics
        .iter()
        .filter(|d| matches!(&d.code, Some(NumberOrString::String(c)) if c == "L0120"))
        .count();
    assert_eq!(
        l0120_count, 4,
        "expected 4 L0120 diagnostics (xx, hset, target, value), got {:?}",
        diag.diagnostics
    );

    // 1. Constructor typo `xx` -> suggest `x` (excluding already-used `y`).
    let xx_pos = position_of(src, "xx = 1");
    let xx_actions = request_code_actions(
        &client,
        2,
        &uri,
        Range::new(xx_pos, xx_pos),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix_xx = xx_actions
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Change named argument to 'x'" => {
                Some(ca)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected suggestion 'x', got {xx_actions:?}"));
    assert_eq!(fix_xx.is_preferred, Some(true));
    assert!(
        !xx_actions.iter().any(|a| matches!(
            a,
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Change named argument to 'y'"
        )),
        "already-used param 'y' must not be suggested: {xx_actions:?}"
    );
    let after_1 = apply_workspace_edit(src, &uri, fix_xx.edit.as_ref().expect("edit"));
    let _ = change_doc(&client, &uri, 2, &after_1);

    // 2. Function typo `hset` -> suggest `host`.
    let hset_pos = position_of(&after_1, "hset");
    let hset_actions = request_code_actions(
        &client,
        3,
        &uri,
        Range::new(hset_pos, hset_pos),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix_hset = hset_actions
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca)
                if ca.title == "Change named argument to 'host'" =>
            {
                Some(ca)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected suggestion 'host', got {hset_actions:?}"));
    assert_eq!(fix_hset.is_preferred, Some(true));
    let after_2 = apply_workspace_edit(&after_1, &uri, fix_hset.edit.as_ref().expect("edit"));
    let _ = change_doc(&client, &uri, 3, &after_2);

    // 3. Intrinsic `replace(target = &n, value = 9)` -> remove both labels cleanly.
    let target_pos = position_of(&after_2, "target =");
    let target_actions = request_code_actions(
        &client,
        4,
        &uri,
        Range::new(target_pos, target_pos),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix_target = target_actions
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Remove argument label 'target'" => {
                Some(ca)
            }
            _ => None,
        })
        .unwrap_or_else(|| {
            panic!("expected Remove argument label 'target', got {target_actions:?}")
        });
    assert_eq!(fix_target.is_preferred, Some(true));
    let after_3 = apply_workspace_edit(&after_2, &uri, fix_target.edit.as_ref().expect("edit"));
    let _ = change_doc(&client, &uri, 4, &after_3);

    let value_pos = position_of(&after_3, "value =");
    let value_actions = request_code_actions(
        &client,
        5,
        &uri,
        Range::new(value_pos, value_pos),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix_value = value_actions
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Remove argument label 'value'" => {
                Some(ca)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected Remove argument label 'value', got {value_actions:?}"));
    let after_4 = apply_workspace_edit(&after_3, &uri, fix_value.edit.as_ref().expect("edit"));
    assert!(
        after_4.contains("val prev = replace(&n, 9)\n"),
        "expected `replace(&n, 9)`, got:\n{after_4}"
    );
    let final_diag = change_doc(&client, &uri, 5, &after_4);
    assert!(
        final_diag.diagnostics.is_empty(),
        "expected 0 diagnostics after fixing all 4 L0120 errors, got {:?}",
        final_diag.diagnostics
    );

    shutdown_server(&client, handle);
}
