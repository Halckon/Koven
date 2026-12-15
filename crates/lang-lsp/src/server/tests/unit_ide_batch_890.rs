//! SPEC-0392 §890–§892 端到端 LSP 集成测试：
//! - §890 `L0103` 无效委托目标 QuickFix（普通 `class` 主构造器 `var` 委托字段改为 `val`，守护 `value class` 与非构造器目标）
//! - §891 `L0137` 借用闭包逃逸 QuickFix（为可安全转为拥有的闭包补充 `move `，守护捕获 `this` 与借用非 `Copyable` 参数的 `L0138` 退化）
//! - §892 `L0142` 循环外 `break`/`continue` QuickFix（移除独立的非法跳转语句，守护嵌套在表达式中的子表达式不生成坏语法）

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
    format!("file:///batch890/{name}").parse().expect("uri")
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
fn spec_0392_890_delegation_target_l0103_quickfix() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. Ordinary class delegating to a primary-constructor `var` field -> Change field 'inner' from 'var' to 'val'.
    let src1 = "\
interface Greeter {
    fun greet(): String
}
class Impl : Greeter {
    override fun greet(): String = \"hi\"
}
class Wrapper(var inner: Impl) : Greeter by inner
";
    let uri1 = test_uri("l0103_var_field.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(
        has_diag_code(&d1, "L0103"),
        "expected L0103 for var delegation target: {:?}",
        d1.diagnostics
    );
    let target_pos = pos_of(src1, "by inner", 0);
    let target_pos = Position::new(target_pos.line, target_pos.character + 3);
    let actions1 = request_code_actions(&client, 10, &uri1, Range::new(target_pos, target_pos));
    let fix1 = actions1
        .iter()
        .find(|a| a.title == "Change field 'inner' from 'var' to 'val'")
        .unwrap_or_else(|| {
            panic!(
                "expected L0103 Change field quickfix, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix1.kind, Some(CodeActionKind::QUICKFIX));
    assert_eq!(fix1.is_preferred, Some(true));
    let updated1 = apply_workspace_edit(src1, fix1.edit.as_ref().expect("edit"));
    assert!(
        updated1.contains("class Wrapper(val inner: Impl) : Greeter by inner"),
        "expected var changed to val:\n{updated1}"
    );
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(
        after1.diagnostics.is_empty(),
        "expected 0 diagnostics after L0103 fix, got: {:?}\nsource:\n{updated1}",
        after1.diagnostics
    );

    // 2. Negative guard: `value class` delegation must NOT offer changing `var` to `val`
    //    because value classes cannot use interface delegation.
    let src2 = "\
interface Greeter {
    fun greet(): String
}
class Impl : Greeter {
    override fun greet(): String = \"hi\"
}
value class BadBox(var inner: Impl) : Greeter by inner
";
    let uri2 = test_uri("l0103_value_class.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(
        has_diag_code(&d2, "L0103"),
        "expected L0103 on value class delegation: {:?}",
        d2.diagnostics
    );
    let target2 = pos_of(src2, "by inner", 0);
    let target2 = Position::new(target2.line, target2.character + 3);
    let actions2 = request_code_actions(&client, 11, &uri2, Range::new(target2, target2));
    assert!(
        !actions2
            .iter()
            .any(|a| a.title.starts_with("Change field ") && a.title.ends_with("to 'val'")),
        "must not offer field var->val quickfix on value class: {:?}",
        actions2.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    shutdown_server(&client, handle);
}

#[test]
fn spec_0392_891_borrowed_closure_escape_l0137_quickfix() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. Direct escaping lambda capturing Copyable `Int` -> Add 'move' to closure.
    let src1 = "\
fun makeAdder(base: Int): (Int) -> Int = { x -> x + base }
";
    let uri1 = test_uri("l0137_copyable.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(
        has_diag_code(&d1, "L0137"),
        "expected L0137 for escaping borrowed lambda: {:?}",
        d1.diagnostics
    );
    let lambda_pos = pos_of(src1, "{ x ->", 0);
    let actions1 = request_code_actions(&client, 20, &uri1, Range::new(lambda_pos, lambda_pos));
    let fix1 = actions1
        .iter()
        .find(|a| a.title == "Add 'move' to closure")
        .unwrap_or_else(|| {
            panic!(
                "expected L0137 Add 'move' to closure quickfix, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix1.kind, Some(CodeActionKind::QUICKFIX));
    assert_eq!(fix1.is_preferred, Some(true));
    let updated1 = apply_workspace_edit(src1, fix1.edit.as_ref().expect("edit"));
    assert!(
        updated1.contains("= move { x -> x + base }"),
        "expected move inserted before lambda:\n{updated1}"
    );
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(
        after1.diagnostics.is_empty(),
        "expected 0 diagnostics after L0137 Copyable closure fix, got: {:?}\nsource:\n{updated1}",
        after1.diagnostics
    );

    // 2. Escaping local closure variable capturing an `own` MoveOnly parameter -> Add 'move' to closure
    //    inserts `move ` at the lambda formation site (not the `return closure` site!).
    let src2 = "\
class Resource {}
fun inspect(item: Resource): Unit {}
fun wrap(own item: Resource): () -> Unit {
    val closure: () -> Unit = { val ok = inspect(item) }
    return closure
}
";
    let uri2 = test_uri("l0137_local_own.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(
        has_diag_code(&d2, "L0137"),
        "expected L0137 on returned local closure: {:?}",
        d2.diagnostics
    );
    let ret_pos = pos_of(src2, "closure\n", 0);
    let actions2 = request_code_actions(&client, 21, &uri2, Range::new(ret_pos, ret_pos));
    let fix2 = actions2
        .iter()
        .find(|a| a.title == "Add 'move' to closure")
        .unwrap_or_else(|| {
            panic!(
                "expected L0137 Add 'move' quickfix on return site, got: {:?}",
                actions2.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let updated2 = apply_workspace_edit(src2, fix2.edit.as_ref().expect("edit"));
    assert!(
        updated2.contains("val closure: () -> Unit = move { val ok = inspect(item) }"),
        "expected move inserted at lambda literal:\n{updated2}"
    );
    let after2 = change_doc(&client, &uri2, 2, &updated2);
    assert!(
        after2.diagnostics.is_empty(),
        "expected 0 diagnostics after L0137 owned-param closure fix, got: {:?}\nsource:\n{updated2}",
        after2.diagnostics
    );

    // 3. Negative guard: lambda capturing a borrowed non-Copyable `String` parameter would fail
    //    with L0138 if `move` were added, so must NOT offer `Add 'move' to closure`.
    let src3 = "\
fun badBorrowed(label: String): (Int) -> Boolean = { idx -> label == \"a\" && idx == 0 }
";
    let uri3 = test_uri("l0137_borrowed_string_guard.ko");
    let d3 = open_doc(&client, &uri3, src3);
    assert!(
        has_diag_code(&d3, "L0137"),
        "expected L0137 for borrowed String capture: {:?}",
        d3.diagnostics
    );
    let lam3_pos = pos_of(src3, "{ idx ->", 0);
    let actions3 = request_code_actions(&client, 22, &uri3, Range::new(lam3_pos, lam3_pos));
    assert!(
        !actions3.iter().any(|a| a.title == "Add 'move' to closure"),
        "must not offer Add 'move' when capturing borrowed non-Copyable param: {:?}",
        actions3.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    // 4. Negative guard: lambda capturing `this` (implicit member call) would fail with L0138
    //    if `move` were added, so must NOT offer `Add 'move' to closure`.
    let src4 = "\
class Counter(val n: Int) {
    fun read(): Int = n
    fun leak(): () -> Int = { read() }
}
";
    let uri4 = test_uri("l0137_this_capture_guard.ko");
    let d4 = open_doc(&client, &uri4, src4);
    assert!(
        has_diag_code(&d4, "L0137"),
        "expected L0137 for escaping this-capturing closure: {:?}",
        d4.diagnostics
    );
    let lam4_pos = pos_of(src4, "{ read() }", 0);
    let actions4 = request_code_actions(&client, 23, &uri4, Range::new(lam4_pos, lam4_pos));
    assert!(
        !actions4.iter().any(|a| a.title == "Add 'move' to closure"),
        "must not offer Add 'move' when capturing this/member: {:?}",
        actions4.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    shutdown_server(&client, handle);
}

#[test]
fn spec_0392_892_loop_jump_outside_loop_l0142_quickfix() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. Standalone `break` outside a loop -> Remove invalid 'break'.
    let src1 = "\
fun check(flag: Boolean): Int {
    if (flag) {
        break
    }
    return 1
}
";
    let uri1 = test_uri("l0142_break.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(
        has_diag_code(&d1, "L0142"),
        "expected L0142 for break outside loop: {:?}",
        d1.diagnostics
    );
    let brk_pos = pos_of(src1, "break", 0);
    let actions1 = request_code_actions(&client, 30, &uri1, Range::new(brk_pos, brk_pos));
    let fix1 = actions1
        .iter()
        .find(|a| a.title == "Remove invalid 'break'")
        .unwrap_or_else(|| {
            panic!(
                "expected L0142 Remove invalid 'break' quickfix, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix1.kind, Some(CodeActionKind::QUICKFIX));
    assert_eq!(fix1.is_preferred, Some(true));
    let updated1 = apply_workspace_edit(src1, fix1.edit.as_ref().expect("edit"));
    assert!(
        !updated1.contains("break"),
        "expected break removed:\n{updated1}"
    );
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(
        after1.diagnostics.is_empty(),
        "expected 0 diagnostics after L0142 break removal, got: {:?}\nsource:\n{updated1}",
        after1.diagnostics
    );

    // 2. Standalone `continue` outside a loop -> Remove invalid 'continue'.
    let src2 = "\
fun step(): Unit {
    continue
}
";
    let uri2 = test_uri("l0142_continue.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(
        has_diag_code(&d2, "L0142"),
        "expected L0142 for continue outside loop: {:?}",
        d2.diagnostics
    );
    let cont_pos = pos_of(src2, "continue", 0);
    let actions2 = request_code_actions(&client, 31, &uri2, Range::new(cont_pos, cont_pos));
    let fix2 = actions2
        .iter()
        .find(|a| a.title == "Remove invalid 'continue'")
        .unwrap_or_else(|| {
            panic!(
                "expected L0142 Remove invalid 'continue' quickfix, got: {:?}",
                actions2.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let updated2 = apply_workspace_edit(src2, fix2.edit.as_ref().expect("edit"));
    assert!(
        !updated2.contains("continue"),
        "expected continue removed:\n{updated2}"
    );
    let after2 = change_doc(&client, &uri2, 2, &updated2);
    assert!(
        after2.diagnostics.is_empty(),
        "expected 0 diagnostics after L0142 continue removal, got: {:?}\nsource:\n{updated2}",
        after2.diagnostics
    );

    // 3. Negative guard: `break` embedded inside an expression (`val x: Int = break`) must NOT
    //    offer plain removal (deleting `break` would create invalid syntax `val x: Int = `).
    let src3 = "\
fun badExpr(): Unit {
    val x: Int = break
}
";
    let uri3 = test_uri("l0142_subexpr_guard.ko");
    let d3 = open_doc(&client, &uri3, src3);
    assert!(
        has_diag_code(&d3, "L0142"),
        "expected L0142 for break in initializer: {:?}",
        d3.diagnostics
    );
    let brk3_pos = pos_of(src3, "break", 0);
    let actions3 = request_code_actions(&client, 32, &uri3, Range::new(brk3_pos, brk3_pos));
    assert!(
        !actions3.iter().any(|a| a.title == "Remove invalid 'break'"),
        "must not offer Remove invalid 'break' when embedded in initializer expression: {:?}",
        actions3.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    shutdown_server(&client, handle);
}
