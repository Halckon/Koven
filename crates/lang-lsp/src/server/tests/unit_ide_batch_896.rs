//! SPEC-0392 §896–§898 端到端 LSP 集成测试：
//! - §896 `Convert 'if' to 'when'` 重构（统一等值主语提取为 `when (x)`、一般条件链转为无主语 `when`，守护普通两分支 `if`）
//! - §897 嵌套 `if` 合并与 `&&` 拆分重构（`Merge with inner 'if'` 自动为 `||` 补括号、`Split '&&' into nested 'if'` 保持缩进，守护带 `else` 分支）
//! - §898 `L0129` 不可变容器写入 QuickFix（局部 `Map`/`List` 升级为 `MutableMap`/`MutableList` 及构造工厂同步转换、非 `override` 参数升级，守护 `.size` 只读赋值与 `override` 方法）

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
    format!("file:///batch896/{name}").parse().expect("uri")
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
fn spec_0392_896_convert_if_chain_to_when_refactor() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. Equality chain on a common subject `code` -> `when (code) { ... }`.
    let src1 = "\
fun status(code: Int): String {
    return if (code == 200) {
        \"ok\"
    } else if (code == 404) {
        \"missing\"
    } else {
        \"other\"
    }
}
";
    let uri1 = test_uri("if_to_when_subject.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(d1.diagnostics.is_empty(), "{:?}", d1.diagnostics);
    let if1_pos = pos_of(src1, "if (code == 200)", 0);
    let actions1 = request_code_actions(&client, 10, &uri1, Range::new(if1_pos, if1_pos));
    let act1 = actions1
        .iter()
        .find(|a| a.title == "Convert 'if' to 'when'")
        .unwrap_or_else(|| {
            panic!(
                "expected Convert 'if' to 'when' refactor, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(act1.kind, Some(CodeActionKind::REFACTOR_REWRITE));
    let updated1 = apply_workspace_edit(src1, act1.edit.as_ref().expect("edit"));
    assert!(
        updated1.contains("when (code) {"),
        "expected subject when (code):\n{updated1}"
    );
    assert!(
        updated1.contains("200 ->") && updated1.contains("404 ->") && updated1.contains("else ->"),
        "expected extracted equality arms:\n{updated1}"
    );
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(
        after1.diagnostics.is_empty(),
        "expected 0 diagnostics after Convert 'if' to 'when': {:?}\n{updated1}",
        after1.diagnostics
    );

    // 2. General boolean conditions -> subjectless `when { ... }`.
    let src2 = "\
fun sign(n: Int): Int {
    if (n < 0) {
        return -1
    } else if (n == 0) {
        return 0
    } else {
        return 1
    }
}
";
    let uri2 = test_uri("if_to_when_subjectless.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(d2.diagnostics.is_empty(), "{:?}", d2.diagnostics);
    let if2_pos = pos_of(src2, "if (n < 0)", 0);
    let actions2 = request_code_actions(&client, 11, &uri2, Range::new(if2_pos, if2_pos));
    let act2 = actions2
        .iter()
        .find(|a| a.title == "Convert 'if' to 'when'")
        .expect("expected Convert 'if' to 'when' on subjectless chain");
    let updated2 = apply_workspace_edit(src2, act2.edit.as_ref().expect("edit"));
    assert!(
        updated2.contains("when {")
            && updated2.contains("n < 0 ->")
            && updated2.contains("n == 0 ->")
            && updated2.contains("else ->"),
        "expected subjectless when arms:\n{updated2}"
    );
    let after2 = change_doc(&client, &uri2, 2, &updated2);
    assert!(
        after2.diagnostics.is_empty(),
        "expected 0 diagnostics after subjectless when: {:?}\n{updated2}",
        after2.diagnostics
    );

    // 3. Negative guard: plain two-branch `if` without `else if` does not offer `Convert 'if' to 'when'`.
    let src3 = "\
fun plain(flag: Boolean): Int = if (flag) 1 else 0
";
    let uri3 = test_uri("if_to_when_guard.ko");
    let d3 = open_doc(&client, &uri3, src3);
    assert!(d3.diagnostics.is_empty(), "{:?}", d3.diagnostics);
    let if3_pos = pos_of(src3, "if (flag)", 0);
    let actions3 = request_code_actions(&client, 12, &uri3, Range::new(if3_pos, if3_pos));
    assert!(
        !actions3.iter().any(|a| a.title == "Convert 'if' to 'when'"),
        "must not offer Convert 'if' to 'when' on plain 2-way if: {:?}",
        actions3.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    shutdown_server(&client, handle);
}

#[test]
fn spec_0392_897_merge_and_split_nested_if_refactors() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. Merge nested `if`s, parenthesizing lower-precedence `||` outer condition.
    let src1 = "\
fun check(a: Boolean, b: Boolean, c: Boolean): Int {
    if (a || c) {
        if (b) {
            return 1
        }
    }
    return 0
}
";
    let uri1 = test_uri("merge_if.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(d1.diagnostics.is_empty(), "{:?}", d1.diagnostics);
    let if1_pos = pos_of(src1, "if (a || c)", 0);
    let actions1 = request_code_actions(&client, 20, &uri1, Range::new(if1_pos, if1_pos));
    let act1 = actions1
        .iter()
        .find(|a| a.title == "Merge with inner 'if'")
        .unwrap_or_else(|| {
            panic!(
                "expected Merge with inner 'if' refactor, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(act1.kind, Some(CodeActionKind::REFACTOR_REWRITE));
    let updated1 = apply_workspace_edit(src1, act1.edit.as_ref().expect("edit"));
    assert!(
        updated1.contains("if ((a || c) && b)"),
        "expected parenthesized merged condition:\n{updated1}"
    );
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(
        after1.diagnostics.is_empty(),
        "expected 0 diagnostics after Merge with inner 'if': {:?}\n{updated1}",
        after1.diagnostics
    );

    // 2. Split `if (a && b)` into nested `if`.
    let src2 = "\
fun gate(a: Boolean, b: Boolean): Int {
    if (a && b) {
        return 1
    }
    return 0
}
";
    let uri2 = test_uri("split_if.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(d2.diagnostics.is_empty(), "{:?}", d2.diagnostics);
    let if2_pos = pos_of(src2, "if (a && b)", 0);
    let actions2 = request_code_actions(&client, 21, &uri2, Range::new(if2_pos, if2_pos));
    let act2 = actions2
        .iter()
        .find(|a| a.title == "Split '&&' into nested 'if'")
        .unwrap_or_else(|| {
            panic!(
                "expected Split '&&' into nested 'if' refactor, got: {:?}",
                actions2.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(act2.kind, Some(CodeActionKind::REFACTOR_REWRITE));
    let updated2 = apply_workspace_edit(src2, act2.edit.as_ref().expect("edit"));
    assert!(
        updated2.contains("if (a) {") && updated2.contains("if (b) {"),
        "expected nested if (a) / if (b):\n{updated2}"
    );
    let after2 = change_doc(&client, &uri2, 2, &updated2);
    assert!(
        after2.diagnostics.is_empty(),
        "expected 0 diagnostics after Split '&&' into nested 'if': {:?}\n{updated2}",
        after2.diagnostics
    );

    // 3. Negative guards: inner or outer `else` must prevent merge/split.
    let src3 = "\
fun withElse(a: Boolean, b: Boolean): Int {
    if (a) {
        if (b) {
            return 1
        } else {
            return 2
        }
    }
    if (a && b) {
        return 3
    } else {
        return 4
    }
}
";
    let uri3 = test_uri("nested_if_guards.ko");
    let d3 = open_doc(&client, &uri3, src3);
    assert!(d3.diagnostics.is_empty(), "{:?}", d3.diagnostics);
    let outer_pos = pos_of(src3, "if (a)", 0);
    let actions3a = request_code_actions(&client, 22, &uri3, Range::new(outer_pos, outer_pos));
    assert!(
        !actions3a.iter().any(|a| a.title == "Merge with inner 'if'"),
        "must not merge when inner if has else: {:?}",
        actions3a.iter().map(|a| &a.title).collect::<Vec<_>>()
    );
    let and_pos = pos_of(src3, "if (a && b)", 0);
    let actions3b = request_code_actions(&client, 23, &uri3, Range::new(and_pos, and_pos));
    assert!(
        !actions3b
            .iter()
            .any(|a| a.title == "Split '&&' into nested 'if'"),
        "must not split when if has else: {:?}",
        actions3b.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    shutdown_server(&client, handle);
}

#[test]
fn spec_0392_898_immutable_container_l0129_quickfix() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. Local `Map<Int, Int>` initialized via `mapOf<Int, Int>()` -> Change 'm' to 'MutableMap'.
    let src1 = "\
fun putEntry(): Unit {
    var m: Map<Int, Int> = mapOf<Int, Int>()
    m[1] = 42
}
";
    let uri1 = test_uri("l0129_local_map.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(
        has_diag_code(&d1, "L0129"),
        "expected L0129 for Map index mutation: {:?}",
        d1.diagnostics
    );
    let assign1_pos = pos_of(src1, "= 42", 0);
    let actions1 = request_code_actions(&client, 30, &uri1, Range::new(assign1_pos, assign1_pos));
    let fix1 = actions1
        .iter()
        .find(|a| a.title == "Change 'm' to 'MutableMap'")
        .unwrap_or_else(|| {
            panic!(
                "expected L0129 Change 'm' to 'MutableMap' quickfix, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix1.kind, Some(CodeActionKind::QUICKFIX));
    assert_eq!(fix1.is_preferred, Some(true));
    let updated1 = apply_workspace_edit(src1, fix1.edit.as_ref().expect("edit"));
    assert!(
        updated1.contains("var m: MutableMap<Int, Int> = mutableMapOf<Int, Int>()"),
        "expected Map and mapOf upgraded:\n{updated1}"
    );
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(
        after1.diagnostics.is_empty(),
        "expected 0 diagnostics after L0129 Map fix, got: {:?}\n{updated1}",
        after1.diagnostics
    );

    // 2. Non-override function parameter `inout xs: List<Int>` -> Change parameter 'xs' to 'MutableList'.
    let src2 = "\
fun replaceFirst(inout xs: List<Int>): Unit {
    xs[0] = 9
}
";
    let uri2 = test_uri("l0129_param_list.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(
        has_diag_code(&d2, "L0129"),
        "expected L0129 for List element mutation: {:?}",
        d2.diagnostics
    );
    let assign2_pos = pos_of(src2, "= 9", 0);
    let actions2 = request_code_actions(&client, 31, &uri2, Range::new(assign2_pos, assign2_pos));
    let fix2 = actions2
        .iter()
        .find(|a| a.title == "Change parameter 'xs' to 'MutableList'")
        .unwrap_or_else(|| {
            panic!(
                "expected L0129 Change parameter 'xs' to 'MutableList' quickfix, got: {:?}",
                actions2.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(fix2.is_preferred, Some(true));
    let updated2 = apply_workspace_edit(src2, fix2.edit.as_ref().expect("edit"));
    assert!(
        updated2.contains("fun replaceFirst(inout xs: MutableList<Int>): Unit"),
        "expected List parameter upgraded to MutableList:\n{updated2}"
    );
    let after2 = change_doc(&client, &uri2, 2, &updated2);
    assert!(
        after2.diagnostics.is_empty(),
        "expected 0 diagnostics after L0129 param List fix, got: {:?}\n{updated2}",
        after2.diagnostics
    );

    // 3. Negative guards: `.size = 2` is always read-only even on MutableList/MutableMap,
    //    and `override` method parameters must NOT have their type mutated.
    let src3 = "\
interface Mutator {
    fun touch(inout xs: List<Int>): Unit
}
class Impl : Mutator {
    override fun touch(inout xs: List<Int>): Unit {
        xs[0] = 1
        xs.size = 2
    }
}
";
    let uri3 = test_uri("l0129_guards.ko");
    let d3 = open_doc(&client, &uri3, src3);
    assert!(
        has_diag_code(&d3, "L0129"),
        "expected L0129 diagnostics: {:?}",
        d3.diagnostics
    );
    let idx_pos = pos_of(src3, "= 1", 0);
    let actions3a = request_code_actions(&client, 32, &uri3, Range::new(idx_pos, idx_pos));
    assert!(
        !actions3a.iter().any(|a| a.title.contains("MutableList")),
        "must not offer parameter type upgrade on override method: {:?}",
        actions3a.iter().map(|a| &a.title).collect::<Vec<_>>()
    );
    let size_pos = pos_of(src3, "= 2", 0);
    let actions3b = request_code_actions(&client, 33, &uri3, Range::new(size_pos, size_pos));
    assert!(
        !actions3b.iter().any(|a| a.title.contains("Mutable")),
        "must not offer container upgrade for read-only .size assignment: {:?}",
        actions3b.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    shutdown_server(&client, handle);
}
