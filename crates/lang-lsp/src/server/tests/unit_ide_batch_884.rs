//! SPEC-0392 §884–§886 端到端 LSP 集成测试：
//! - §884 `when` 结构诊断 QuickFix（`L0108` 删除重复 `else`、`L0109` 移动错位 `else` 到末尾、`L0110` 删除重复分支或重复条件）
//! - §885 `L0098` 具体类型成员缺失方法体 QuickFix（`Unit` 补 `{}`、非 `Unit` 补 `{ error("TODO") }`，覆盖 `class`/`value class`/`enum class`/`object` 并守护 `interface`）
//! - §886 `L0120` 无效具名实参 QuickFix（拼写错误改名、重复具名改名、具名后位置实参补名，覆盖函数/构造器/实例方法并守护无剩余形参场景）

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
    format!("file:///batch884/{name}").parse().expect("uri")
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
fn spec_0392_884_when_structural_l0108_l0109_l0110_quickfixes() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. L0108: Duplicate `else` branch -> Remove duplicate 'else' branch.
    let src1 = "\
fun classify(n: Int): Int {
    return when (n) {
        1 -> 10
        else -> 0
        else -> 99
    }
}
";
    let uri1 = test_uri("l0108_dup_else.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(
        has_diag_code(&d1, "L0108"),
        "expected L0108 for duplicate else: {:?}",
        d1.diagnostics
    );
    let dup_else_pos = pos_of(src1, "else", 1);
    let actions1 = request_code_actions(&client, 10, &uri1, Range::new(dup_else_pos, dup_else_pos));
    let fix1 = actions1
        .iter()
        .find(|a| a.title == "Remove duplicate 'else' branch")
        .unwrap_or_else(|| {
            panic!(
                "expected L0108 quickfix, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix1.kind, Some(CodeActionKind::QUICKFIX));
    assert_eq!(fix1.is_preferred, Some(true));
    let updated1 = apply_workspace_edit(src1, fix1.edit.as_ref().expect("edit"));
    assert!(
        !updated1.contains("else -> 99") && updated1.contains("else -> 0"),
        "expected second else branch removed:\n{updated1}"
    );
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(
        after1.diagnostics.is_empty(),
        "expected 0 diagnostics after L0108 fix, got: {:?}\nsource:\n{updated1}",
        after1.diagnostics
    );

    // 1b. Guard: when two `else` entries exist (first non-final, second duplicate),
    // do NOT offer "Move 'else' branch to end" on the first `else` (would leave duplicate else).
    let first_else_pos = pos_of(src1, "else", 0);
    let actions1_guard = request_code_actions(
        &client,
        11,
        &uri1,
        Range::new(first_else_pos, first_else_pos),
    );
    assert!(
        !actions1_guard
            .iter()
            .any(|a| a.title == "Move 'else' branch to end"),
        "must not move non-final else when another else exists: {:?}",
        actions1_guard.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    // 2. L0109: Non-final `else` branch (multiline) -> Move 'else' branch to end.
    let src2 = "\
fun label(n: Int): Int {
    return when (n) {
        1 -> 10
        else -> 0
        2 -> 20
    }
}
";
    let uri2 = test_uri("l0109_non_final_else.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(
        has_diag_code(&d2, "L0109"),
        "expected L0109 for non-final else: {:?}",
        d2.diagnostics
    );
    let else2_pos = pos_of(src2, "else", 0);
    let actions2 = request_code_actions(&client, 12, &uri2, Range::new(else2_pos, else2_pos));
    let fix2 = actions2
        .iter()
        .find(|a| a.title == "Move 'else' branch to end")
        .unwrap_or_else(|| {
            panic!(
                "expected L0109 quickfix, got: {:?}",
                actions2.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix2.kind, Some(CodeActionKind::QUICKFIX));
    assert_eq!(fix2.is_preferred, Some(true));
    let updated2 = apply_workspace_edit(src2, fix2.edit.as_ref().expect("edit"));
    assert!(
        updated2.find("2 -> 20").expect("2 arm") < updated2.find("else -> 0").expect("else arm"),
        "expected else branch moved after 2 -> 20:\n{updated2}"
    );
    let after2 = change_doc(&client, &uri2, 2, &updated2);
    assert!(
        after2.diagnostics.is_empty(),
        "expected 0 diagnostics after L0109 multiline fix, got: {:?}\nsource:\n{updated2}",
        after2.diagnostics
    );

    // 3. L0109: Single-line semicolon-separated `when` -> Move 'else' branch to end.
    let src3 = "\
fun compact(n: Int): Int = when (n) { else -> 0; 1 -> 10; 2 -> 20 }
";
    let uri3 = test_uri("l0109_single_line.ko");
    let d3 = open_doc(&client, &uri3, src3);
    assert!(
        has_diag_code(&d3, "L0109"),
        "expected L0109 on single-line when: {:?}",
        d3.diagnostics
    );
    let else3_pos = pos_of(src3, "else", 0);
    let actions3 = request_code_actions(&client, 13, &uri3, Range::new(else3_pos, else3_pos));
    let fix3 = actions3
        .iter()
        .find(|a| a.title == "Move 'else' branch to end")
        .unwrap_or_else(|| {
            panic!(
                "expected L0109 single-line quickfix, got: {:?}",
                actions3.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let updated3 = apply_workspace_edit(src3, fix3.edit.as_ref().expect("edit"));
    let after3 = change_doc(&client, &uri3, 2, &updated3);
    assert!(
        after3.diagnostics.is_empty(),
        "expected 0 diagnostics after L0109 single-line fix, got: {:?}\nsource:\n{updated3}",
        after3.diagnostics
    );

    // 4. L0110: Single-condition duplicate branch -> Remove duplicate 'when' branch.
    let src4 = "\
enum class Color {
    Red,
    Green
}
fun code(c: Color): Int {
    return when (c) {
        Color.Red -> 1
        Color.Red -> 2
        Color.Green -> 3
    }
}
";
    let uri4 = test_uri("l0110_dup_branch.ko");
    let d4 = open_doc(&client, &uri4, src4);
    assert!(
        has_diag_code(&d4, "L0110"),
        "expected L0110 for duplicate enum arm: {:?}",
        d4.diagnostics
    );
    let dup_branch_pos = pos_of(src4, "Color.Red", 1);
    let actions4 = request_code_actions(
        &client,
        14,
        &uri4,
        Range::new(dup_branch_pos, dup_branch_pos),
    );
    let fix4 = actions4
        .iter()
        .find(|a| a.title == "Remove duplicate 'when' branch")
        .unwrap_or_else(|| {
            panic!(
                "expected L0110 remove branch quickfix, got: {:?}",
                actions4.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix4.kind, Some(CodeActionKind::QUICKFIX));
    assert_eq!(fix4.is_preferred, Some(true));
    let updated4 = apply_workspace_edit(src4, fix4.edit.as_ref().expect("edit"));
    assert!(
        !updated4.contains("Color.Red -> 2"),
        "expected duplicate branch removed:\n{updated4}"
    );
    let after4 = change_doc(&client, &uri4, 2, &updated4);
    assert!(
        after4.diagnostics.is_empty(),
        "expected 0 diagnostics after L0110 branch removal, got: {:?}\nsource:\n{updated4}",
        after4.diagnostics
    );

    // 5. L0110: Multi-condition duplicate condition (trailing duplicate) -> Remove duplicate condition.
    let src5 = "\
fun flagValue(flag: Boolean): Int {
    return when (flag) {
        true, true -> 1
        false -> 0
    }
}
";
    let uri5 = test_uri("l0110_dup_cond_trailing.ko");
    let d5 = open_doc(&client, &uri5, src5);
    assert!(
        has_diag_code(&d5, "L0110"),
        "expected L0110 for duplicate trailing condition: {:?}",
        d5.diagnostics
    );
    let dup_cond_pos = pos_of(src5, "true", 1);
    let actions5 = request_code_actions(&client, 15, &uri5, Range::new(dup_cond_pos, dup_cond_pos));
    let fix5 = actions5
        .iter()
        .find(|a| a.title == "Remove duplicate condition")
        .unwrap_or_else(|| {
            panic!(
                "expected L0110 remove condition quickfix, got: {:?}",
                actions5.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let updated5 = apply_workspace_edit(src5, fix5.edit.as_ref().expect("edit"));
    assert!(
        updated5.contains("true -> 1") && !updated5.contains("true, true"),
        "expected only duplicate condition removed:\n{updated5}"
    );
    let after5 = change_doc(&client, &uri5, 2, &updated5);
    assert!(
        after5.diagnostics.is_empty(),
        "expected 0 diagnostics after L0110 trailing condition removal, got: {:?}\nsource:\n{updated5}",
        after5.diagnostics
    );

    // 6. L0110: Multi-condition duplicate condition (leading duplicate) -> Remove duplicate condition.
    let src6 = "\
enum class Light {
    Red,
    Green
}
fun signal(l: Light): Int {
    return when (l) {
        Light.Red -> 1
        Light.Red, Light.Green -> 2
    }
}
";
    let uri6 = test_uri("l0110_dup_cond_leading.ko");
    let d6 = open_doc(&client, &uri6, src6);
    assert!(
        has_diag_code(&d6, "L0110"),
        "expected L0110 for duplicate leading condition: {:?}",
        d6.diagnostics
    );
    let leading_dup_pos = pos_of(src6, "Light.Red", 1);
    let actions6 = request_code_actions(
        &client,
        16,
        &uri6,
        Range::new(leading_dup_pos, leading_dup_pos),
    );
    let fix6 = actions6
        .iter()
        .find(|a| a.title == "Remove duplicate condition")
        .unwrap_or_else(|| {
            panic!(
                "expected L0110 leading condition quickfix, got: {:?}",
                actions6.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let updated6 = apply_workspace_edit(src6, fix6.edit.as_ref().expect("edit"));
    assert!(
        updated6.contains("Light.Green -> 2") && !updated6.contains("Light.Red, Light.Green"),
        "expected leading duplicate condition removed cleanly:\n{updated6}"
    );
    let after6 = change_doc(&client, &uri6, 2, &updated6);
    assert!(
        after6.diagnostics.is_empty(),
        "expected 0 diagnostics after L0110 leading condition removal, got: {:?}\nsource:\n{updated6}",
        after6.diagnostics
    );

    shutdown_server(&client, handle);
}

#[test]
fn spec_0392_885_concrete_member_body_l0098_quickfixes() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. Concrete class with implicit-Unit method -> Add empty body to 'ping'.
    let src1 = "\
class Service {
    fun ping()
}
";
    let uri1 = test_uri("l0098_implicit_unit.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(
        has_diag_code(&d1, "L0098"),
        "expected L0098 for bodyless implicit-Unit method: {:?}",
        d1.diagnostics
    );
    let ping_pos = pos_of(src1, "ping", 0);
    let actions1 = request_code_actions(&client, 20, &uri1, Range::new(ping_pos, ping_pos));
    let fix1 = actions1
        .iter()
        .find(|a| a.title == "Add empty body to 'ping'")
        .unwrap_or_else(|| {
            panic!(
                "expected L0098 implicit-Unit quickfix, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix1.kind, Some(CodeActionKind::QUICKFIX));
    assert_eq!(fix1.is_preferred, Some(true));
    let updated1 = apply_workspace_edit(src1, fix1.edit.as_ref().expect("edit"));
    assert!(
        updated1.contains("fun ping() {}"),
        "expected empty body inserted:\n{updated1}"
    );
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(
        after1.diagnostics.is_empty(),
        "expected 0 diagnostics after L0098 implicit-Unit fix, got: {:?}\nsource:\n{updated1}",
        after1.diagnostics
    );

    // 2. Concrete class with explicit `: Unit` return type -> Add empty body to 'reset'.
    let src2 = "\
value class Counter(var n: Int) {
    inout fun reset(): Unit
}
";
    let uri2 = test_uri("l0098_explicit_unit.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(
        has_diag_code(&d2, "L0098"),
        "expected L0098 for bodyless explicit Unit method: {:?}",
        d2.diagnostics
    );
    let reset_pos = pos_of(src2, "reset", 0);
    let actions2 = request_code_actions(&client, 21, &uri2, Range::new(reset_pos, reset_pos));
    let fix2 = actions2
        .iter()
        .find(|a| a.title == "Add empty body to 'reset'")
        .unwrap_or_else(|| {
            panic!(
                "expected L0098 explicit-Unit quickfix, got: {:?}",
                actions2.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let updated2 = apply_workspace_edit(src2, fix2.edit.as_ref().expect("edit"));
    assert!(
        updated2.contains("inout fun reset(): Unit {}"),
        "expected empty body inserted for explicit Unit:\n{updated2}"
    );
    let after2 = change_doc(&client, &uri2, 2, &updated2);
    assert!(
        after2.diagnostics.is_empty(),
        "expected 0 diagnostics after L0098 explicit-Unit fix, got: {:?}\nsource:\n{updated2}",
        after2.diagnostics
    );

    // 3. Concrete class with non-Unit return type -> Add stub body to 'compute'.
    let src3 = "\
class Calc {
    fun compute(x: Int): Int
}
";
    let uri3 = test_uri("l0098_non_unit.ko");
    let d3 = open_doc(&client, &uri3, src3);
    assert!(
        has_diag_code(&d3, "L0098"),
        "expected L0098 for bodyless non-Unit method: {:?}",
        d3.diagnostics
    );
    let compute_pos = pos_of(src3, "compute", 0);
    let actions3 = request_code_actions(&client, 22, &uri3, Range::new(compute_pos, compute_pos));
    let fix3 = actions3
        .iter()
        .find(|a| a.title == "Add stub body to 'compute'")
        .unwrap_or_else(|| {
            panic!(
                "expected L0098 stub body quickfix, got: {:?}",
                actions3.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix3.kind, Some(CodeActionKind::QUICKFIX));
    assert_eq!(fix3.is_preferred, Some(true));
    let updated3 = apply_workspace_edit(src3, fix3.edit.as_ref().expect("edit"));
    assert!(
        updated3.contains("fun compute(x: Int): Int { error(\"TODO\") }"),
        "expected stub body inserted:\n{updated3}"
    );
    let after3 = change_doc(&client, &uri3, 2, &updated3);
    assert!(
        after3.diagnostics.is_empty(),
        "expected 0 diagnostics after L0098 stub body fix, got: {:?}\nsource:\n{updated3}",
        after3.diagnostics
    );

    // 4. Concrete `object` implementing an interface with bodyless `override fun` -> Add stub body.
    let src4 = "\
interface Named {
    fun label(): String
}
object DefaultNamed : Named {
    override fun label(): String
}
";
    let uri4 = test_uri("l0098_object_override.ko");
    let d4 = open_doc(&client, &uri4, src4);
    assert!(
        has_diag_code(&d4, "L0098"),
        "expected L0098 for bodyless override method in object: {:?}",
        d4.diagnostics
    );
    let label_pos = pos_of(src4, "label", 1);
    let actions4 = request_code_actions(&client, 23, &uri4, Range::new(label_pos, label_pos));
    let fix4 = actions4
        .iter()
        .find(|a| a.title == "Add stub body to 'label'")
        .unwrap_or_else(|| {
            panic!(
                "expected L0098 object override quickfix, got: {:?}",
                actions4.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let updated4 = apply_workspace_edit(src4, fix4.edit.as_ref().expect("edit"));
    let after4 = change_doc(&client, &uri4, 2, &updated4);
    assert!(
        after4.diagnostics.is_empty(),
        "expected 0 diagnostics after L0098 object override fix, got: {:?}\nsource:\n{updated4}",
        after4.diagnostics
    );

    // 5. Negative guard: abstract interface method must NOT emit L0098 or add-body quickfix.
    let iface_label_pos = pos_of(src4, "label", 0);
    let actions5 = request_code_actions(
        &client,
        24,
        &uri4,
        Range::new(iface_label_pos, iface_label_pos),
    );
    assert!(
        !actions5
            .iter()
            .any(|a| a.title.starts_with("Add empty body") || a.title.starts_with("Add stub body")),
        "must not offer L0098 add-body quickfix on interface method: {:?}",
        actions5.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    shutdown_server(&client, handle);
}

#[test]
fn spec_0392_886_invalid_named_argument_l0120_quickfixes() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. Misspelled named argument on top-level function -> Change argument name to 'name'.
    let src1 = "\
fun greet(name: String, count: Int): Int = count
fun main(): Int = greet(nme = \"Ada\", count = 1)
";
    let uri1 = test_uri("l0120_typo_fn.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(
        has_diag_code(&d1, "L0120"),
        "expected L0120 for misspelled named argument: {:?}",
        d1.diagnostics
    );
    let nme_pos = pos_of(src1, "nme", 0);
    let actions1 = request_code_actions(&client, 30, &uri1, Range::new(nme_pos, nme_pos));
    let fix1 = actions1
        .iter()
        .find(|a| a.title == "Change argument name to 'name'")
        .unwrap_or_else(|| {
            panic!(
                "expected L0120 rename quickfix, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix1.kind, Some(CodeActionKind::QUICKFIX));
    assert_eq!(fix1.is_preferred, Some(true));
    let updated1 = apply_workspace_edit(src1, fix1.edit.as_ref().expect("edit"));
    assert!(
        updated1.contains("greet(name = \"Ada\", count = 1)"),
        "expected renamed argument:\n{updated1}"
    );
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(
        after1.diagnostics.is_empty(),
        "expected 0 diagnostics after L0120 typo fix, got: {:?}\nsource:\n{updated1}",
        after1.diagnostics
    );

    // 2. Duplicate named argument -> Change argument name to remaining unbound parameter 'y'.
    let src2 = "\
fun add(x: Int, y: Int): Int = x + y
fun main(): Int = add(x = 1, x = 2)
";
    let uri2 = test_uri("l0120_dup_named.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(
        has_diag_code(&d2, "L0120"),
        "expected L0120 for duplicate named argument: {:?}",
        d2.diagnostics
    );
    let dup_x_pos = pos_of(src2, "x = 2", 0);
    let actions2 = request_code_actions(&client, 31, &uri2, Range::new(dup_x_pos, dup_x_pos));
    let fix2 = actions2
        .iter()
        .find(|a| a.title == "Change argument name to 'y'")
        .unwrap_or_else(|| {
            panic!(
                "expected L0120 duplicate-rename quickfix, got: {:?}",
                actions2.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix2.is_preferred, Some(true));
    let updated2 = apply_workspace_edit(src2, fix2.edit.as_ref().expect("edit"));
    assert!(
        updated2.contains("add(x = 1, y = 2)"),
        "expected duplicate named arg retargeted to y:\n{updated2}"
    );
    let after2 = change_doc(&client, &uri2, 2, &updated2);
    assert!(
        after2.diagnostics.is_empty(),
        "expected 0 diagnostics after L0120 duplicate fix, got: {:?}\nsource:\n{updated2}",
        after2.diagnostics
    );

    // 3. Positional argument after named argument -> Add argument name 'name'.
    let src3 = "\
fun greet(name: String, count: Int): Int = count
fun main(): Int = greet(count = 1, \"Ada\")
";
    let uri3 = test_uri("l0120_pos_after_named.ko");
    let d3 = open_doc(&client, &uri3, src3);
    assert!(
        has_diag_code(&d3, "L0120"),
        "expected L0120 for positional arg after named arg: {:?}",
        d3.diagnostics
    );
    let ada_pos = pos_of(src3, "\"Ada\"", 0);
    let actions3 = request_code_actions(&client, 32, &uri3, Range::new(ada_pos, ada_pos));
    let fix3 = actions3
        .iter()
        .find(|a| a.title == "Add argument name 'name'")
        .unwrap_or_else(|| {
            panic!(
                "expected L0120 add-name quickfix, got: {:?}",
                actions3.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix3.kind, Some(CodeActionKind::QUICKFIX));
    assert_eq!(fix3.is_preferred, Some(true));
    let updated3 = apply_workspace_edit(src3, fix3.edit.as_ref().expect("edit"));
    assert!(
        updated3.contains("greet(count = 1, name = \"Ada\")"),
        "expected argument name inserted:\n{updated3}"
    );
    let after3 = change_doc(&client, &uri3, 2, &updated3);
    assert!(
        after3.diagnostics.is_empty(),
        "expected 0 diagnostics after L0120 post-named fix, got: {:?}\nsource:\n{updated3}",
        after3.diagnostics
    );

    // 4. Primary constructor & instance method calls with misspelled named arguments.
    let src4 = "\
class Box(val value: Int, val label: String) {
    fun scale(factor: Int): Int = value * factor
}
fun make(): Box = Box(valeu = 7, label = \"ok\")
fun run(): Int {
    val b = Box(value = 7, label = \"ok\")
    return b.scale(fctor = 3)
}
";
    let uri4 = test_uri("l0120_ctor_and_method.ko");
    let d4 = open_doc(&client, &uri4, src4);
    assert!(
        has_diag_code(&d4, "L0120"),
        "expected L0120 for ctor and method calls: {:?}",
        d4.diagnostics
    );
    let valeu_pos = pos_of(src4, "valeu", 0);
    let actions4a = request_code_actions(&client, 33, &uri4, Range::new(valeu_pos, valeu_pos));
    let fix4a = actions4a
        .iter()
        .find(|a| a.title == "Change argument name to 'value'")
        .unwrap_or_else(|| {
            panic!(
                "expected L0120 constructor quickfix, got: {:?}",
                actions4a.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let step4 = apply_workspace_edit(src4, fix4a.edit.as_ref().expect("edit"));
    let _ = change_doc(&client, &uri4, 2, &step4);

    let fctor_pos = pos_of(&step4, "fctor", 0);
    let actions4b = request_code_actions(&client, 34, &uri4, Range::new(fctor_pos, fctor_pos));
    let fix4b = actions4b
        .iter()
        .find(|a| a.title == "Change argument name to 'factor'")
        .unwrap_or_else(|| {
            panic!(
                "expected L0120 method quickfix, got: {:?}",
                actions4b.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let final4 = apply_workspace_edit(&step4, fix4b.edit.as_ref().expect("edit"));
    let after4 = change_doc(&client, &uri4, 3, &final4);
    assert!(
        after4.diagnostics.is_empty(),
        "expected 0 diagnostics after ctor + method L0120 fixes, got: {:?}\nsource:\n{final4}",
        after4.diagnostics
    );

    // 5. Negative guard: extra unknown named argument when all parameters are already bound
    // must NOT offer any bogus rename suggestion.
    let src5 = "\
fun pair(x: Int, y: Int): Int = x + y
fun main(): Int = pair(x = 1, y = 2, z = 3)
";
    let uri5 = test_uri("l0120_no_unbound.ko");
    let d5 = open_doc(&client, &uri5, src5);
    assert!(
        has_diag_code(&d5, "L0120"),
        "expected L0120 for extra unknown named arg: {:?}",
        d5.diagnostics
    );
    let z_pos = pos_of(src5, "z = 3", 0);
    let actions5 = request_code_actions(&client, 35, &uri5, Range::new(z_pos, z_pos));
    assert!(
        !actions5
            .iter()
            .any(|a| a.title.starts_with("Change argument name to ")
                || a.title.starts_with("Add argument name ")),
        "must not suggest rename when no unbound parameters remain: {:?}",
        actions5.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    shutdown_server(&client, handle);
}
