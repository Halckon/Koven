//! SPEC-0392 §893–§895 端到端 LSP 集成测试：
//! - §893 `Invert 'if' condition` 重构（智能条件取反与分支互换，守护无 `else` 与 `else if` 链）
//! - §894 `Flip '<op>'` 二元表达式翻转重构（关系运算符同步反转、数值 `+` 可翻，守护 `String` `+`、非交换运算符与相同操作数）
//! - §895 调用实参具名/位置互转重构（`Add argument names to call` 保留 `&`、`Remove argument names` 守护乱序具名实参与无名函数值调用）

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
    format!("file:///batch893/{name}").parse().expect("uri")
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

#[test]
fn spec_0392_893_invert_if_condition_refactor() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. Relational condition `<` -> `>=` and swapped block branches.
    let src1 = "\
fun pick(a: Int, b: Int): Int {
    if (a < b) {
        return 1
    } else {
        return 2
    }
}
";
    let uri1 = test_uri("invert_if_rel.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(d1.diagnostics.is_empty(), "{:?}", d1.diagnostics);
    let if_pos = pos_of(src1, "if (a < b)", 0);
    let actions1 = request_code_actions(&client, 10, &uri1, Range::new(if_pos, if_pos));
    let act1 = actions1
        .iter()
        .find(|a| a.title == "Invert 'if' condition")
        .unwrap_or_else(|| {
            panic!(
                "expected Invert 'if' condition refactor, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(act1.kind, Some(CodeActionKind::REFACTOR_REWRITE));
    let updated1 = apply_workspace_edit(src1, act1.edit.as_ref().expect("edit"));
    assert!(
        updated1.contains("if (a >= b)"),
        "expected inverted condition a >= b:\n{updated1}"
    );
    let idx_ret2 = updated1.find("return 2").expect("return 2");
    let idx_ret1 = updated1.find("return 1").expect("return 1");
    assert!(
        idx_ret2 < idx_ret1,
        "expected branches swapped:\n{updated1}"
    );
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(
        after1.diagnostics.is_empty(),
        "expected 0 diagnostics after invert if, got: {:?}\n{updated1}",
        after1.diagnostics
    );

    // 2. Negated condition `!ready` -> `ready` in inline expression `if`.
    let src2 = "\
fun label(ready: Boolean): String = if (!ready) \"wait\" else \"go\"
";
    let uri2 = test_uri("invert_if_not.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(d2.diagnostics.is_empty(), "{:?}", d2.diagnostics);
    let if2_pos = pos_of(src2, "if (!ready)", 0);
    let actions2 = request_code_actions(&client, 11, &uri2, Range::new(if2_pos, if2_pos));
    let act2 = actions2
        .iter()
        .find(|a| a.title == "Invert 'if' condition")
        .expect("expected Invert 'if' condition for !ready");
    let updated2 = apply_workspace_edit(src2, act2.edit.as_ref().expect("edit"));
    assert!(
        updated2.contains("if (ready) \"go\" else \"wait\""),
        "expected unwrapped ready & swapped branches:\n{updated2}"
    );
    let after2 = change_doc(&client, &uri2, 2, &updated2);
    assert!(after2.diagnostics.is_empty(), "{:?}", after2.diagnostics);

    // 3. Negative guards: `if` without `else` and `if ... else if ... else` must NOT offer invert.
    let src3 = "\
fun guards(a: Int): Int {
    if (a > 0) {
        return 1
    }
    if (a < 0) {
        return -1
    } else if (a == 0) {
        return 0
    } else {
        return 2
    }
}
";
    let uri3 = test_uri("invert_if_guards.ko");
    let d3 = open_doc(&client, &uri3, src3);
    assert!(d3.diagnostics.is_empty(), "{:?}", d3.diagnostics);
    let no_else_pos = pos_of(src3, "if (a > 0)", 0);
    let actions3a = request_code_actions(&client, 12, &uri3, Range::new(no_else_pos, no_else_pos));
    assert!(
        !actions3a.iter().any(|a| a.title == "Invert 'if' condition"),
        "must not invert if without else: {:?}",
        actions3a.iter().map(|a| &a.title).collect::<Vec<_>>()
    );
    let chain_pos = pos_of(src3, "if (a < 0)", 0);
    let actions3b = request_code_actions(&client, 13, &uri3, Range::new(chain_pos, chain_pos));
    assert!(
        !actions3b.iter().any(|a| a.title == "Invert 'if' condition"),
        "must not invert if-else-if chain: {:?}",
        actions3b.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    shutdown_server(&client, handle);
}

#[test]
fn spec_0392_894_flip_binary_expression_refactor() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. Relational `<` flips to `>` and swaps operands.
    let src1 = "\
fun less(a: Int, b: Int): Boolean = a < b
";
    let uri1 = test_uri("flip_lt.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(d1.diagnostics.is_empty(), "{:?}", d1.diagnostics);
    let op1_pos = pos_of(src1, "<", 0);
    let actions1 = request_code_actions(&client, 20, &uri1, Range::new(op1_pos, op1_pos));
    let act1 = actions1
        .iter()
        .find(|a| a.title == "Flip '<'")
        .unwrap_or_else(|| {
            panic!(
                "expected Flip '<' refactor, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(act1.kind, Some(CodeActionKind::REFACTOR_REWRITE));
    let updated1 = apply_workspace_edit(src1, act1.edit.as_ref().expect("edit"));
    assert!(updated1.contains("= b > a"), "expected b > a:\n{updated1}");
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(after1.diagnostics.is_empty(), "{:?}", after1.diagnostics);

    // 2. Numeric `+` flips cleanly, while String `+`, `-`, and identical `x == x` are guarded.
    let src2 = "\
fun ops(a: Int, b: Int, s1: String, s2: String): Unit {
    val sum = a + b
    val cat = s1 + s2
    val diff = a - b
    val same = a == a
}
";
    let uri2 = test_uri("flip_guards.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(d2.diagnostics.is_empty(), "{:?}", d2.diagnostics);

    let add_pos = pos_of(src2, "+ b", 0);
    let actions_add = request_code_actions(&client, 21, &uri2, Range::new(add_pos, add_pos));
    let act_add = actions_add
        .iter()
        .find(|a| a.title == "Flip '+'")
        .unwrap_or_else(|| {
            panic!(
                "expected Flip '+' on Int addition, got: {:?}",
                actions_add.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let updated_add = apply_workspace_edit(src2, act_add.edit.as_ref().expect("edit"));
    assert!(
        updated_add.contains("val sum = b + a"),
        "expected b + a:\n{updated_add}"
    );
    let after_add = change_doc(&client, &uri2, 2, &updated_add);
    assert!(
        after_add.diagnostics.is_empty(),
        "{:?}",
        after_add.diagnostics
    );

    // Reopen original for negative checks
    let _ = change_doc(&client, &uri2, 3, src2);
    let cat_pos = pos_of(src2, "+ s2", 0);
    let actions_cat = request_code_actions(&client, 22, &uri2, Range::new(cat_pos, cat_pos));
    assert!(
        !actions_cat.iter().any(|a| a.title == "Flip '+'"),
        "must not flip String concatenation: {:?}",
        actions_cat.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    let diff_pos = pos_of(src2, "- b", 0);
    let actions_diff = request_code_actions(&client, 23, &uri2, Range::new(diff_pos, diff_pos));
    assert!(
        !actions_diff.iter().any(|a| a.title.starts_with("Flip ")),
        "must not flip subtraction: {:?}",
        actions_diff.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    let same_pos = pos_of(src2, "== a", 0);
    let actions_same = request_code_actions(&client, 24, &uri2, Range::new(same_pos, same_pos));
    assert!(
        !actions_same.iter().any(|a| a.title.starts_with("Flip ")),
        "must not flip identical operands a == a: {:?}",
        actions_same.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    shutdown_server(&client, handle);
}

#[test]
fn spec_0392_895_call_argument_names_refactors() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. Add argument names to function call (preserving `&` inout marker) and constructor call.
    let src1 = "\
class Account(var balance: Int)
fun deposit(inout account: Account, amount: Int): Unit {
    account.balance = account.balance + amount
}
value class Point(val x: Int, val y: Int)
fun demo(): Point {
    var acc = Account(10)
    deposit(&acc, 5)
    return Point(1, 2)
}
";
    let uri1 = test_uri("call_args_add.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(d1.diagnostics.is_empty(), "{:?}", d1.diagnostics);

    let call_pos = pos_of(src1, "deposit(&acc", 0);
    let actions1 = request_code_actions(&client, 30, &uri1, Range::new(call_pos, call_pos));
    let add_fn = actions1
        .iter()
        .find(|a| a.title == "Add argument names to call")
        .unwrap_or_else(|| {
            panic!(
                "expected Add argument names to call, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(add_fn.kind, Some(CodeActionKind::REFACTOR_REWRITE));
    let updated1 = apply_workspace_edit(src1, add_fn.edit.as_ref().expect("edit"));
    assert!(
        updated1.contains("deposit(account = &acc, amount = 5)"),
        "expected inout & preserved with argument names:\n{updated1}"
    );
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(
        after1.diagnostics.is_empty(),
        "expected 0 diagnostics after adding call argument names: {:?}\n{updated1}",
        after1.diagnostics
    );

    let ctor_pos = pos_of(&updated1, "Point(1, 2)", 0);
    let actions1b = request_code_actions(&client, 31, &uri1, Range::new(ctor_pos, ctor_pos));
    let add_ctor = actions1b
        .iter()
        .find(|a| a.title == "Add argument names to call")
        .unwrap_or_else(|| {
            panic!(
                "expected Add argument names to constructor call, got: {:?}",
                actions1b.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let updated1b = apply_workspace_edit(&updated1, add_ctor.edit.as_ref().expect("edit"));
    assert!(
        updated1b.contains("Point(x = 1, y = 2)"),
        "expected constructor arg names added:\n{updated1b}"
    );
    let after1b = change_doc(&client, &uri1, 3, &updated1b);
    assert!(after1b.diagnostics.is_empty(), "{:?}", after1b.diagnostics);

    // 2. Remove argument names when named arguments are in declaration order;
    //    guard against removing reordered named arguments or adding names on function-value calls.
    let src2 = "\
value class Point(val x: Int, val y: Int)
fun useIt(f: (Int, Int) -> Int): Int {
    val p1 = Point(x = 1, y = 2)
    val p2 = Point(y = 2, x = 1)
    return f(p1.x, p2.y)
}
";
    let uri2 = test_uri("call_args_remove_and_guards.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(d2.diagnostics.is_empty(), "{:?}", d2.diagnostics);

    let p1_pos = pos_of(src2, "Point(x = 1, y = 2)", 0);
    let actions2 = request_code_actions(&client, 32, &uri2, Range::new(p1_pos, p1_pos));
    let rem = actions2
        .iter()
        .find(|a| a.title == "Remove argument names")
        .unwrap_or_else(|| {
            panic!(
                "expected Remove argument names refactor, got: {:?}",
                actions2.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(rem.kind, Some(CodeActionKind::REFACTOR_REWRITE));
    let updated2 = apply_workspace_edit(src2, rem.edit.as_ref().expect("edit"));
    assert!(
        updated2.contains("val p1 = Point(1, 2)"),
        "expected named prefixes removed:\n{updated2}"
    );
    let after2 = change_doc(&client, &uri2, 2, &updated2);
    assert!(after2.diagnostics.is_empty(), "{:?}", after2.diagnostics);

    // Guard 1: reordered named arguments `Point(y = 2, x = 1)` must NOT offer Remove argument names.
    let p2_pos = pos_of(&updated2, "Point(y = 2, x = 1)", 0);
    let actions_p2 = request_code_actions(&client, 33, &uri2, Range::new(p2_pos, p2_pos));
    assert!(
        !actions_p2
            .iter()
            .any(|a| a.title == "Remove argument names"),
        "must not remove names from reordered arguments: {:?}",
        actions_p2.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    // Guard 2: function-value call `f(p1.x, p2.y)` has unnamed parameter list -> must NOT offer Add argument names.
    let fnval_pos = pos_of(&updated2, "f(p1.x, p2.y)", 0);
    let actions_fnval = request_code_actions(&client, 34, &uri2, Range::new(fnval_pos, fnval_pos));
    assert!(
        !actions_fnval
            .iter()
            .any(|a| a.title == "Add argument names to call"),
        "must not add names to function-value call: {:?}",
        actions_fnval.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    shutdown_server(&client, handle);
}
