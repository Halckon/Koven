//! SPEC-0392 §902–§904 端到端 LSP 集成测试：
//! - §902 `Convert 'when' to 'if'` 重构（无主语 `when`、有主语多条件/范围 `when`，守护有副作用调用主语不重复求值）
//! - §903 `Lift 'return' out of 'if'` / `Lift 'return' out of 'when'` 重构（将分支末尾 `return` 提升至控制表达式前，守护缺失 `else` 或未全路径返回）
//! - §904 `Apply De Morgan's law` 重构（`!(a && b)` -> `!a || !b` 含关系反转与父级优先级括号，以及 `!a && !b` -> `!(a || b)` 逆向提取）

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
    format!("file:///batch902/{name}").parse().expect("uri")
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
                    only: Some(vec![CodeActionKind::REFACTOR_REWRITE]),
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
fn spec_0392_902_convert_when_to_if_refactor() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. Subjectless `when` -> `if` - `else if` - `else`.
    let src1 = "\
fun sign(x: Int): Int {
    return when {
        x < 0 -> -1
        x == 0 -> 0
        else -> 1
    }
}
";
    let uri1 = test_uri("when_subjectless.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(d1.diagnostics.is_empty(), "diags: {:?}", d1.diagnostics);
    let pos1 = pos_of(src1, "when", 0);
    let actions1 = request_code_actions(&client, 10, &uri1, Range::new(pos1, pos1));
    let act1 = actions1
        .iter()
        .find(|a| a.title == "Convert 'when' to 'if'")
        .unwrap_or_else(|| {
            panic!(
                "expected Convert 'when' to 'if' refactor, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(act1.kind, Some(CodeActionKind::REFACTOR_REWRITE));
    let updated1 = apply_workspace_edit(src1, act1.edit.as_ref().expect("edit"));
    assert!(
        updated1.contains("if (x < 0)")
            && updated1.contains("else if (x == 0)")
            && updated1.contains("else"),
        "expected if-else-if chain:\n{updated1}"
    );
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(
        after1.diagnostics.is_empty(),
        "expected 0 diagnostics after subjectless when->if, got: {:?}\nsource:\n{updated1}",
        after1.diagnostics
    );

    // 2. Subject `when (code)` with multi-condition and range `in` arms.
    let src2 = "\
fun bucket(code: Int): String {
    return when (code) {
        1, 2 -> \"low\"
        in 3..5 -> \"mid\"
        else -> \"high\"
    }
}
";
    let uri2 = test_uri("when_subject.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(d2.diagnostics.is_empty(), "diags: {:?}", d2.diagnostics);
    let pos2 = pos_of(src2, "when", 0);
    let actions2 = request_code_actions(&client, 11, &uri2, Range::new(pos2, pos2));
    let act2 = actions2
        .iter()
        .find(|a| a.title == "Convert 'when' to 'if'")
        .unwrap_or_else(|| {
            panic!(
                "expected Convert 'when' to 'if' on subject when, got: {:?}",
                actions2.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let updated2 = apply_workspace_edit(src2, act2.edit.as_ref().expect("edit"));
    assert!(
        updated2.contains("if (code == 1 || code == 2)")
            && updated2.contains("else if (code in 3..5)"),
        "expected multi-cond & range if chain:\n{updated2}"
    );
    let after2 = change_doc(&client, &uri2, 2, &updated2);
    assert!(
        after2.diagnostics.is_empty(),
        "expected 0 diagnostics after subject when->if, got: {:?}\nsource:\n{updated2}",
        after2.diagnostics
    );

    // 3. Negative guard: side-effecting call subject across multiple conditions must NOT offer conversion.
    let src3 = "\
fun next(): Int = 1
fun check(): String {
    return when (next()) {
        1 -> \"one\"
        2 -> \"two\"
        else -> \"other\"
    }
}
";
    let uri3 = test_uri("when_side_effect_guard.ko");
    let d3 = open_doc(&client, &uri3, src3);
    assert!(d3.diagnostics.is_empty(), "diags: {:?}", d3.diagnostics);
    let pos3 = pos_of(src3, "when", 0);
    let actions3 = request_code_actions(&client, 12, &uri3, Range::new(pos3, pos3));
    assert!(
        !actions3.iter().any(|a| a.title == "Convert 'when' to 'if'"),
        "must not duplicate call subject across multiple if conditions: {:?}",
        actions3.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    shutdown_server(&client, handle);
}

#[test]
fn spec_0392_903_lift_return_out_of_if_and_when_refactor() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. Lift `return` out of `if` - `else if` - `else`.
    let src1 = "\
fun sign(x: Int): Int {
    if (x > 0) {
        return 1
    } else if (x == 0) {
        return 0
    } else {
        return -1
    }
}
";
    let uri1 = test_uri("lift_return_if.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(d1.diagnostics.is_empty(), "diags: {:?}", d1.diagnostics);
    let pos1 = pos_of(src1, "if (x > 0)", 0);
    let actions1 = request_code_actions(&client, 20, &uri1, Range::new(pos1, pos1));
    let act1 = actions1
        .iter()
        .find(|a| a.title == "Lift 'return' out of 'if'")
        .unwrap_or_else(|| {
            panic!(
                "expected Lift 'return' out of 'if' refactor, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(act1.kind, Some(CodeActionKind::REFACTOR_REWRITE));
    let updated1 = apply_workspace_edit(src1, act1.edit.as_ref().expect("edit"));
    assert!(
        updated1.contains("    return if (x > 0)")
            && !updated1.contains("return 1")
            && !updated1.contains("return -1"),
        "expected lifted return on if:\n{updated1}"
    );
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(
        after1.diagnostics.is_empty(),
        "expected 0 diagnostics after lifting return out of if, got: {:?}\nsource:\n{updated1}",
        after1.diagnostics
    );

    // 2. Lift `return` out of `when`.
    let src2 = "\
fun label(x: Int): String {
    when (x) {
        1 -> {
            return \"one\"
        }
        else -> {
            return \"other\"
        }
    }
}
";
    let uri2 = test_uri("lift_return_when.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(d2.diagnostics.is_empty(), "diags: {:?}", d2.diagnostics);
    let pos2 = pos_of(src2, "when (x)", 0);
    let actions2 = request_code_actions(&client, 21, &uri2, Range::new(pos2, pos2));
    let act2 = actions2
        .iter()
        .find(|a| a.title == "Lift 'return' out of 'when'")
        .unwrap_or_else(|| {
            panic!(
                "expected Lift 'return' out of 'when' refactor, got: {:?}",
                actions2.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let updated2 = apply_workspace_edit(src2, act2.edit.as_ref().expect("edit"));
    assert!(
        updated2.contains("    return when (x)") && !updated2.contains("return \"one\""),
        "expected lifted return on when:\n{updated2}"
    );
    let after2 = change_doc(&client, &uri2, 2, &updated2);
    assert!(
        after2.diagnostics.is_empty(),
        "expected 0 diagnostics after lifting return out of when, got: {:?}\nsource:\n{updated2}",
        after2.diagnostics
    );

    // 3. Negative guards: `if` without `else`, or `else` without trailing `return`, must NOT offer lifting.
    let src3 = "\
fun partial(x: Int): Int {
    if (x > 0) {
        return 1
    }
    return 0
}
";
    let uri3 = test_uri("lift_return_no_else.ko");
    let d3 = open_doc(&client, &uri3, src3);
    assert!(d3.diagnostics.is_empty(), "diags: {:?}", d3.diagnostics);
    let pos3 = pos_of(src3, "if (x > 0)", 0);
    let actions3 = request_code_actions(&client, 22, &uri3, Range::new(pos3, pos3));
    assert!(
        !actions3
            .iter()
            .any(|a| a.title == "Lift 'return' out of 'if'"),
        "must not lift return from if without else: {:?}",
        actions3.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    shutdown_server(&client, handle);
}

#[test]
fn spec_0392_904_de_morgan_law_refactor() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. Distribute `!` across `&&` with relational inversion & double-negation elimination.
    let src1 = "\
fun check(a: Int, b: Int, c: Boolean): Boolean {
    return !(a < b && !c)
}
";
    let uri1 = test_uri("demorgan_dist.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(d1.diagnostics.is_empty(), "diags: {:?}", d1.diagnostics);
    let pos1 = pos_of(src1, "!(a < b", 0);
    let actions1 = request_code_actions(&client, 30, &uri1, Range::new(pos1, pos1));
    let act1 = actions1
        .iter()
        .find(|a| a.title == "Apply De Morgan's law")
        .unwrap_or_else(|| {
            panic!(
                "expected Apply De Morgan's law refactor, got: {:?}",
                actions1.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    assert_eq!(act1.kind, Some(CodeActionKind::REFACTOR_REWRITE));
    let updated1 = apply_workspace_edit(src1, act1.edit.as_ref().expect("edit"));
    assert!(
        updated1.contains("return a >= b || c"),
        "expected De Morgan distribution with relational flip:\n{updated1}"
    );
    let after1 = change_doc(&client, &uri1, 2, &updated1);
    assert!(
        after1.diagnostics.is_empty(),
        "expected 0 diagnostics after De Morgan distribute, got: {:?}\nsource:\n{updated1}",
        after1.diagnostics
    );

    // 2. Parent precedence protection: `!(a && b) && c` -> `(!a || !b) && c`.
    let src2 = "\
fun guarded(a: Boolean, b: Boolean, c: Boolean): Boolean {
    return !(a && b) && c
}
";
    let uri2 = test_uri("demorgan_prec.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(d2.diagnostics.is_empty(), "diags: {:?}", d2.diagnostics);
    let pos2 = pos_of(src2, "!(a && b)", 0);
    let actions2 = request_code_actions(&client, 31, &uri2, Range::new(pos2, pos2));
    let act2 = actions2
        .iter()
        .find(|a| a.title == "Apply De Morgan's law")
        .unwrap_or_else(|| {
            panic!(
                "expected Apply De Morgan's law on precedence case, got: {:?}",
                actions2.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let updated2 = apply_workspace_edit(src2, act2.edit.as_ref().expect("edit"));
    assert!(
        updated2.contains("return (!a || !b) && c"),
        "expected parens preserving && over || precedence:\n{updated2}"
    );
    let after2 = change_doc(&client, &uri2, 2, &updated2);
    assert!(
        after2.diagnostics.is_empty(),
        "expected 0 diagnostics after precedence-guarded De Morgan, got: {:?}\nsource:\n{updated2}",
        after2.diagnostics
    );

    // 3. Reverse direction (factor `!`): `!a && !b` -> `!(a || b)`.
    let src3 = "\
fun neither(a: Boolean, b: Boolean): Boolean {
    return !a && !b
}
";
    let uri3 = test_uri("demorgan_factor.ko");
    let d3 = open_doc(&client, &uri3, src3);
    assert!(d3.diagnostics.is_empty(), "diags: {:?}", d3.diagnostics);
    let pos3 = pos_of(src3, "&&", 0);
    let actions3 = request_code_actions(&client, 32, &uri3, Range::new(pos3, pos3));
    let act3 = actions3
        .iter()
        .find(|a| a.title == "Apply De Morgan's law")
        .unwrap_or_else(|| {
            panic!(
                "expected reverse Apply De Morgan's law on !a && !b, got: {:?}",
                actions3.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let updated3 = apply_workspace_edit(src3, act3.edit.as_ref().expect("edit"));
    assert!(
        updated3.contains("return !(a || b)"),
        "expected factored !(a || b):\n{updated3}"
    );
    let after3 = change_doc(&client, &uri3, 2, &updated3);
    assert!(
        after3.diagnostics.is_empty(),
        "expected 0 diagnostics after De Morgan factor, got: {:?}\nsource:\n{updated3}",
        after3.diagnostics
    );

    // 4. Negative guard: plain `a && b` must NOT offer De Morgan's law.
    let src4 = "\
fun both(a: Boolean, b: Boolean): Boolean {
    return a && b
}
";
    let uri4 = test_uri("demorgan_guard.ko");
    let d4 = open_doc(&client, &uri4, src4);
    assert!(d4.diagnostics.is_empty(), "diags: {:?}", d4.diagnostics);
    let pos4 = pos_of(src4, "&&", 0);
    let actions4 = request_code_actions(&client, 33, &uri4, Range::new(pos4, pos4));
    assert!(
        !actions4.iter().any(|a| a.title == "Apply De Morgan's law"),
        "must not offer De Morgan's law on plain a && b: {:?}",
        actions4.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    shutdown_server(&client, handle);
}
