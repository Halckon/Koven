//! SPEC-0392 §887–§889 端到端 LSP 集成测试：
//! - §887 `L0167` 顶层运行时值 QuickFix（`val` 补 `const`、`var` 改 `const val`，守护非常量类型与运行时调用初始化器）
//! - §888 `L0118` `value class` 解构元数 QuickFix（补齐缺失字段、移除重复字段，守护未知字段与不可见私有字段）
//! - §889 `L0087` 返回形态不匹配 QuickFix（`Unit` 函数补/改返回类型、移除多余返回值、裸 `return` 改 `Unit`，守护 `override` 与冲突返回）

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
    format!("file:///batch887/{name}").parse().expect("uri")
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
fn spec_0392_887_top_level_const_l0167_quickfixes() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. Top-level `val` with constant expression -> Add 'const' modifier.
    let src1 = "\
public val MAX_ITEMS: Int = 64 + 8
fun limit(): Int = MAX_ITEMS
";
    let uri1 = test_uri("l0167_val.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(
        has_diag_code(&d1, "L0167"),
        "expected L0167 for top-level val: {:?}",
        d1.diagnostics
    );
    let val_pos = pos_of(src1, "val", 0);
    let actions1 = request_code_actions(&client, 10, &uri1, Range::new(val_pos, val_pos));
    let fix1 = actions1
        .iter()
        .find(|a| a.title == "Add 'const' modifier")
        .unwrap_or_else(|| {
            panic!(
                "expected L0167 Add 'const' modifier quickfix, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix1.kind, Some(CodeActionKind::QUICKFIX));
    assert_eq!(fix1.is_preferred, Some(true));
    let updated1 = apply_workspace_edit(src1, fix1.edit.as_ref().expect("edit"));
    assert!(
        updated1.contains("public const val MAX_ITEMS: Int = 64 + 8"),
        "expected const val:\n{updated1}"
    );
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(
        after1.diagnostics.is_empty(),
        "expected 0 diagnostics after L0167 val fix, got: {:?}\nsource:\n{updated1}",
        after1.diagnostics
    );

    // 2. Top-level `var` with constant literal -> Change to 'const val'.
    let src2 = "\
var GREETING = \"hello\"
fun hi(): String = GREETING
";
    let uri2 = test_uri("l0167_var.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(
        has_diag_code(&d2, "L0167"),
        "expected L0167 for top-level var: {:?}",
        d2.diagnostics
    );
    let var_pos = pos_of(src2, "var", 0);
    let actions2 = request_code_actions(&client, 11, &uri2, Range::new(var_pos, var_pos));
    let fix2 = actions2
        .iter()
        .find(|a| a.title == "Change to 'const val'")
        .unwrap_or_else(|| {
            panic!(
                "expected L0167 Change to 'const val' quickfix, got: {:?}",
                actions2.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix2.is_preferred, Some(true));
    let updated2 = apply_workspace_edit(src2, fix2.edit.as_ref().expect("edit"));
    assert!(
        updated2.contains("const val GREETING = \"hello\""),
        "expected const val:\n{updated2}"
    );
    let after2 = change_doc(&client, &uri2, 2, &updated2);
    assert!(
        after2.diagnostics.is_empty(),
        "expected 0 diagnostics after L0167 var fix, got: {:?}\nsource:\n{updated2}",
        after2.diagnostics
    );

    // 3. Negative guard: non-constant runtime initializer (`fun make(): Int = 1; val X = make()`)
    // and non-constant nominal type (`class Box(val n: Int); val B = Box(1)`) must NOT offer const val.
    let src3 = "\
fun make(): Int = 1
class Box(val n: Int)
val X = make()
val B = Box(1)
";
    let uri3 = test_uri("l0167_non_const.ko");
    let d3 = open_doc(&client, &uri3, src3);
    assert!(
        has_diag_code(&d3, "L0167"),
        "expected L0167 on runtime top-level vals: {:?}",
        d3.diagnostics
    );
    let x_val_pos = pos_of(src3, "val X", 0);
    let actions3a = request_code_actions(&client, 12, &uri3, Range::new(x_val_pos, x_val_pos));
    assert!(
        !actions3a
            .iter()
            .any(|a| a.title == "Add 'const' modifier" || a.title == "Change to 'const val'"),
        "must not offer const quickfix for runtime call initializer: {:?}",
        actions3a.iter().map(|a| &a.title).collect::<Vec<_>>()
    );
    let b_val_pos = pos_of(src3, "val B", 0);
    let actions3b = request_code_actions(&client, 13, &uri3, Range::new(b_val_pos, b_val_pos));
    assert!(
        !actions3b
            .iter()
            .any(|a| a.title == "Add 'const' modifier" || a.title == "Change to 'const val'"),
        "must not offer const quickfix for nominal class type: {:?}",
        actions3b.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    shutdown_server(&client, handle);
}

#[test]
fn spec_0392_888_destructuring_arity_l0118_quickfixes() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. Missing single field in value-class destructuring -> Add missing field 'y'.
    let src1 = "\
value class Point(val x: Int, val y: Int)
fun sum(p: Point): Int {
    val (x) = p
    return x
}
";
    let uri1 = test_uri("l0118_missing_one.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(
        has_diag_code(&d1, "L0118"),
        "expected L0118 for missing destructuring field: {:?}",
        d1.diagnostics
    );
    let pat1_pos = pos_of(src1, "(x)", 0);
    let actions1 = request_code_actions(&client, 20, &uri1, Range::new(pat1_pos, pat1_pos));
    let fix1 = actions1
        .iter()
        .find(|a| a.title == "Add missing field 'y'")
        .unwrap_or_else(|| {
            panic!(
                "expected L0118 add missing field quickfix, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix1.kind, Some(CodeActionKind::QUICKFIX));
    assert_eq!(fix1.is_preferred, Some(true));
    let updated1 = apply_workspace_edit(src1, fix1.edit.as_ref().expect("edit"));
    assert!(
        updated1.contains("val (x, y) = p"),
        "expected y field added:\n{updated1}"
    );
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(
        after1.diagnostics.is_empty(),
        "expected 0 diagnostics after L0118 single missing field fix, got: {:?}\nsource:\n{updated1}",
        after1.diagnostics
    );

    // 2. Missing multiple fields -> Add missing fields 'y, z'.
    let src2 = "\
value class Vec3(val x: Int, val y: Int, val z: Int)
fun first(v: Vec3): Int {
    val (x) = v
    return x
}
";
    let uri2 = test_uri("l0118_missing_multi.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(
        has_diag_code(&d2, "L0118"),
        "expected L0118 for missing multiple fields: {:?}",
        d2.diagnostics
    );
    let pat2_pos = pos_of(src2, "(x)", 0);
    let actions2 = request_code_actions(&client, 21, &uri2, Range::new(pat2_pos, pat2_pos));
    let fix2 = actions2
        .iter()
        .find(|a| a.title == "Add missing fields 'y, z'")
        .unwrap_or_else(|| {
            panic!(
                "expected L0118 add missing fields quickfix, got: {:?}",
                actions2.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let updated2 = apply_workspace_edit(src2, fix2.edit.as_ref().expect("edit"));
    assert!(
        updated2.contains("val (x, y, z) = v"),
        "expected y, z fields added:\n{updated2}"
    );
    let after2 = change_doc(&client, &uri2, 2, &updated2);
    assert!(
        after2.diagnostics.is_empty(),
        "expected 0 diagnostics after L0118 multi missing fields fix, got: {:?}\nsource:\n{updated2}",
        after2.diagnostics
    );

    // 3. Duplicate binding causing extra arity -> Remove duplicate destructuring bindings.
    let src3 = "\
value class Pair(val left: Int, val right: Int)
fun total(p: Pair): Int {
    val (left, right, left) = p
    return left + right
}
";
    let uri3 = test_uri("l0118_dup_binding.ko");
    let d3 = open_doc(&client, &uri3, src3);
    assert!(
        has_diag_code(&d3, "L0118"),
        "expected L0118 for duplicate destructuring binding: {:?}",
        d3.diagnostics
    );
    let pat3_pos = pos_of(src3, "(left, right, left)", 0);
    let actions3 = request_code_actions(&client, 22, &uri3, Range::new(pat3_pos, pat3_pos));
    let fix3 = actions3
        .iter()
        .find(|a| a.title == "Remove duplicate destructuring bindings")
        .unwrap_or_else(|| {
            panic!(
                "expected L0118 remove duplicate bindings quickfix, got: {:?}",
                actions3.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let updated3 = apply_workspace_edit(src3, fix3.edit.as_ref().expect("edit"));
    assert!(
        updated3.contains("val (left, right) = p"),
        "expected duplicate binding removed:\n{updated3}"
    );
    let after3 = change_doc(&client, &uri3, 2, &updated3);
    assert!(
        after3.diagnostics.is_empty(),
        "expected 0 diagnostics after L0118 duplicate removal fix, got: {:?}\nsource:\n{updated3}",
        after3.diagnostics
    );

    // 4. Negative guard: unknown binding name (`val (nope) = p`) must NOT append fields onto an invalid binding.
    let src4 = "\
value class Point(val x: Int, val y: Int)
fun bad(p: Point) {
    val (nope) = p
}
";
    let uri4 = test_uri("l0118_unknown_guard.ko");
    let d4 = open_doc(&client, &uri4, src4);
    assert!(
        has_diag_code(&d4, "L0118"),
        "expected L0118 on unknown-field destructuring: {:?}",
        d4.diagnostics
    );
    let pat4_pos = pos_of(src4, "(nope)", 0);
    let actions4 = request_code_actions(&client, 23, &uri4, Range::new(pat4_pos, pat4_pos));
    assert!(
        !actions4
            .iter()
            .any(|a| a.title.starts_with("Add missing field")),
        "must not add fields when pattern contains an unknown field: {:?}",
        actions4.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    shutdown_server(&client, handle);
}

#[test]
fn spec_0392_889_return_shape_l0087_quickfixes() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. Implicit-Unit function returning an `Int` -> Change return type to 'Int' & Remove return value.
    let src1 = "\
fun double(x: Int) {
    return x * 2
}
";
    let uri1 = test_uri("l0087_implicit_unit.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(
        has_diag_code(&d1, "L0087"),
        "expected L0087 for value return in implicit-Unit fn: {:?}",
        d1.diagnostics
    );
    let ret1_pos = pos_of(src1, "x * 2", 0);
    let actions1 = request_code_actions(&client, 30, &uri1, Range::new(ret1_pos, ret1_pos));
    let fix1 = actions1
        .iter()
        .find(|a| a.title == "Change return type to 'Int'")
        .unwrap_or_else(|| {
            panic!(
                "expected L0087 Change return type quickfix, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix1.kind, Some(CodeActionKind::QUICKFIX));
    assert_eq!(fix1.is_preferred, Some(true));
    let updated1 = apply_workspace_edit(src1, fix1.edit.as_ref().expect("edit"));
    assert!(
        updated1.contains("fun double(x: Int): Int {"),
        "expected explicit : Int inserted:\n{updated1}"
    );
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(
        after1.diagnostics.is_empty(),
        "expected 0 diagnostics after L0087 implicit-Unit return type fix, got: {:?}\nsource:\n{updated1}",
        after1.diagnostics
    );

    // 1b. Applying secondary action "Remove return value" also produces 0 diagnostics.
    let remove1 = actions1
        .iter()
        .find(|a| a.title == "Remove return value")
        .expect("expected Remove return value quickfix");
    let updated1b = apply_workspace_edit(src1, remove1.edit.as_ref().expect("edit"));
    assert!(
        updated1b.contains("return\n"),
        "expected bare return:\n{updated1b}"
    );
    let after1b = change_doc(&client, &uri1, 3, &updated1b);
    assert!(
        after1b.diagnostics.is_empty(),
        "expected 0 diagnostics after Remove return value fix, got: {:?}\nsource:\n{updated1b}",
        after1b.diagnostics
    );

    // 2. Explicit `: Unit` function returning a `String` -> Change return type to 'String'.
    let src2 = "\
fun greeting(): Unit {
    return \"hi\"
}
";
    let uri2 = test_uri("l0087_explicit_unit.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(
        has_diag_code(&d2, "L0087"),
        "expected L0087 for value return in explicit Unit fn: {:?}",
        d2.diagnostics
    );
    let ret2_pos = pos_of(src2, "\"hi\"", 0);
    let actions2 = request_code_actions(&client, 31, &uri2, Range::new(ret2_pos, ret2_pos));
    let fix2 = actions2
        .iter()
        .find(|a| a.title == "Change return type to 'String'")
        .unwrap_or_else(|| {
            panic!(
                "expected L0087 Change return type to 'String', got: {:?}",
                actions2.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let updated2 = apply_workspace_edit(src2, fix2.edit.as_ref().expect("edit"));
    assert!(
        updated2.contains("fun greeting(): String {"),
        "expected Unit replaced by String:\n{updated2}"
    );
    let after2 = change_doc(&client, &uri2, 2, &updated2);
    assert!(
        after2.diagnostics.is_empty(),
        "expected 0 diagnostics after L0087 explicit Unit fix, got: {:?}\nsource:\n{updated2}",
        after2.diagnostics
    );

    // 3. Bare `return` inside non-Unit function -> Change return type to 'Unit'.
    let src3 = "\
fun stop(): Int {
    return
}
";
    let uri3 = test_uri("l0087_bare_return.ko");
    let d3 = open_doc(&client, &uri3, src3);
    assert!(
        has_diag_code(&d3, "L0087"),
        "expected L0087 for bare return in Int fn: {:?}",
        d3.diagnostics
    );
    let ret3_pos = pos_of(src3, "return", 0);
    let actions3 = request_code_actions(&client, 32, &uri3, Range::new(ret3_pos, ret3_pos));
    let fix3 = actions3
        .iter()
        .find(|a| a.title == "Change return type to 'Unit'")
        .unwrap_or_else(|| {
            panic!(
                "expected L0087 Change return type to 'Unit', got: {:?}",
                actions3.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let updated3 = apply_workspace_edit(src3, fix3.edit.as_ref().expect("edit"));
    assert!(
        updated3.contains("fun stop(): Unit {"),
        "expected Int replaced by Unit:\n{updated3}"
    );
    let after3 = change_doc(&client, &uri3, 2, &updated3);
    assert!(
        after3.diagnostics.is_empty(),
        "expected 0 diagnostics after L0087 bare return fix, got: {:?}\nsource:\n{updated3}",
        after3.diagnostics
    );

    // 4. Negative guard: `override` method must NOT offer `Change return type to ...` (would violate interface),
    // but DOES offer `Remove return value`.
    let src4 = "\
interface Runner {
    fun run()
}
class Worker : Runner {
    override fun run() {
        return 1
    }
}
";
    let uri4 = test_uri("l0087_override_guard.ko");
    let d4 = open_doc(&client, &uri4, src4);
    assert!(
        has_diag_code(&d4, "L0087"),
        "expected L0087 on override method returning value: {:?}",
        d4.diagnostics
    );
    let ret4_pos = pos_of(src4, "1", 0);
    let actions4 = request_code_actions(&client, 33, &uri4, Range::new(ret4_pos, ret4_pos));
    assert!(
        !actions4
            .iter()
            .any(|a| a.title.starts_with("Change return type to ")),
        "must not offer Change return type on override method: {:?}",
        actions4.iter().map(|a| &a.title).collect::<Vec<_>>()
    );
    let fix4 = actions4
        .iter()
        .find(|a| a.title == "Remove return value")
        .expect("override method should still offer Remove return value");
    assert_eq!(fix4.is_preferred, Some(true));
    let updated4 = apply_workspace_edit(src4, fix4.edit.as_ref().expect("edit"));
    let after4 = change_doc(&client, &uri4, 2, &updated4);
    assert!(
        after4.diagnostics.is_empty(),
        "expected 0 diagnostics after override Remove return value fix, got: {:?}\nsource:\n{updated4}",
        after4.diagnostics
    );

    shutdown_server(&client, handle);
}
