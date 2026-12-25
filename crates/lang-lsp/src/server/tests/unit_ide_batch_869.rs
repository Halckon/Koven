//! SPEC-0392 §869–§871 端到端 LSP 集成测试：
//! - §869 `Remove argument names`（`refactor.rewrite`：按规范顺序移除具名实参标签，保留 `&inout` 并拒绝乱序具名调用）
//! - §870 `Merge with inner 'if'`（`refactor.rewrite`：合并无 `else` 的嵌套 `if`，自动为 `||` 条件加括号并拒绝含 `else` 或多语句块）
//! - §871 `L0114`（枚举变体类型替换为根枚举类型）与 `L0035`（删除实参列表多余空逗号）诊断 QuickFix

use super::*;
use lsp_types::{
    ClientCapabilities, CodeActionClientCapabilities, CodeActionContext, CodeActionKind,
    CodeActionLiteralSupport, CodeActionOrCommand, CodeActionParams, CodeActionResponse,
    CodeActionTriggerKind, DidChangeTextDocumentParams, NumberOrString, Range,
    TextDocumentClientCapabilities, TextDocumentContentChangeEvent, TextDocumentIdentifier,
    TextEdit, Uri, VersionedTextDocumentIdentifier, WorkspaceEdit,
    notification::DidChangeTextDocument, request::CodeActionRequest,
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
    format!("file:///batch869/{name}").parse().expect("uri")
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

fn open_doc(client: &Connection, uri: &Uri, text: &str) -> PublishDiagnosticsParams {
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

fn pos_of(text: &str, needle: &str) -> Position {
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

fn send_request_value(
    client: &Connection,
    id: i32,
    method: &str,
    params: serde_json::Value,
) -> serde_json::Value {
    client
        .sender
        .send(Message::Request(Request {
            id: RequestId::from(id),
            method: method.to_owned(),
            params,
        }))
        .expect("send request");
    let Message::Response(resp) = client.receiver.recv_timeout(TIMEOUT).expect("response") else {
        panic!("expected response for {method}");
    };
    assert_eq!(resp.id, RequestId::from(id));
    resp.response_result
        .unwrap_or_else(|e| panic!("request {method} failed with error: {e:?}"))
}

fn apply_edits(text: &str, edits: &[TextEdit]) -> String {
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
    let mut spans: Vec<(usize, usize, &str)> = edits
        .iter()
        .map(|e| {
            (
                offset_of(e.range.start),
                offset_of(e.range.end),
                e.new_text.as_str(),
            )
        })
        .collect();
    spans.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let mut out = text.to_owned();
    for (s, e, replacement) in spans {
        out.replace_range(s..e, replacement);
    }
    out
}

fn extract_edits_for(edit: &WorkspaceEdit, uri: &Uri) -> Vec<TextEdit> {
    if let Some(lsp_types::DocumentChanges::Edits(doc_edits)) = &edit.document_changes {
        return doc_edits
            .iter()
            .filter(|de| &de.text_document.uri == uri)
            .flat_map(|de| de.edits.iter())
            .map(|e| match e {
                lsp_types::OneOf::Left(te) => te.clone(),
                lsp_types::OneOf::Right(annotated) => annotated.text_edit.clone(),
            })
            .collect();
    }
    if let Some(changes) = &edit.changes {
        return changes.get(uri).cloned().unwrap_or_default();
    }
    Vec::new()
}

fn request_code_actions(
    client: &Connection,
    id: i32,
    uri: &Uri,
    pos: Position,
    only: Option<Vec<CodeActionKind>>,
) -> Vec<lsp_types::CodeAction> {
    let params = CodeActionParams {
        text_document: TextDocumentIdentifier::new(uri.clone()),
        range: Range::new(pos, pos),
        context: CodeActionContext {
            diagnostics: Vec::new(),
            only,
            trigger_kind: Some(CodeActionTriggerKind::INVOKED),
        },
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
    };
    let val = send_request_value(
        client,
        id,
        CodeActionRequest::METHOD,
        serde_json::to_value(params).expect("codeAction params"),
    );
    let result: Option<CodeActionResponse> = serde_json::from_value(val).expect("codeAction resp");
    result
        .unwrap_or_default()
        .into_iter()
        .filter_map(|item| match item {
            CodeActionOrCommand::CodeAction(ca) => Some(ca),
            CodeActionOrCommand::Command(_) => None,
        })
        .collect()
}

/// SPEC-0392 §869: `Remove argument names` (`refactor.rewrite`) strips named argument prefixes
/// when arguments appear in canonical parameter order (preserving `&inout`), while rejecting
/// reordered named calls and all-positional calls.
#[test]
fn remove_argument_names_refactor_strips_canonical_names_and_rejects_reordered_calls() {
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client);

    let src = concat!(
        "fun connect(host: String, port: Int, tls: Boolean): Int = port\n",
        "fun addTo(inout target: Int, delta: Int): Int = target + delta\n",
        "fun demo(): Int {\n",
        "    var total = 1\n",
        "    val p = connect(host = \"localhost\", port = 8080, tls = true)\n",
        "    val q = addTo(target = &total, delta = 5)\n",
        "    val reordered = connect(tls = false, port = 443, host = \"api\")\n",
        "    val plain = connect(\"local\", 80, false)\n",
        "    return p + q + reordered + plain\n",
        "}\n",
    );
    let uri = test_uri("remove_arg_names.ko");
    let d = open_doc(&client, &uri, src);
    assert!(d.diagnostics.is_empty(), "seed clean: {:?}", d.diagnostics);

    // 1. Strip canonical names from `connect(host = "localhost", port = 8080, tls = true)`.
    let a1 = request_code_actions(
        &client,
        2,
        &uri,
        pos_of(src, "port = 8080"),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let act1 = a1
        .iter()
        .find(|a| a.title == "Remove argument names")
        .unwrap_or_else(|| panic!("expected Remove argument names, got: {a1:?}"));
    assert_eq!(act1.kind, Some(CodeActionKind::REFACTOR_REWRITE));
    let after1 = apply_edits(src, &extract_edits_for(act1.edit.as_ref().unwrap(), &uri));
    assert!(
        after1.contains("val p = connect(\"localhost\", 8080, true)\n"),
        "unexpected after1:\n{after1}"
    );
    let check1 = change_doc(&client, &uri, 2, &after1);
    assert!(
        check1.diagnostics.is_empty(),
        "after1 must compile cleanly: {:?}",
        check1.diagnostics
    );

    // 2. Strip canonical names from `addTo(target = &total, delta = 5)` keeping `&total`.
    let a2 = request_code_actions(
        &client,
        3,
        &uri,
        pos_of(&after1, "target = &total"),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let act2 = a2
        .iter()
        .find(|a| a.title == "Remove argument names")
        .unwrap_or_else(|| panic!("expected Remove argument names for addTo, got: {a2:?}"));
    let after2 = apply_edits(
        &after1,
        &extract_edits_for(act2.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        after2.contains("val q = addTo(&total, 5)\n"),
        "unexpected after2:\n{after2}"
    );
    let check2 = change_doc(&client, &uri, 3, &after2);
    assert!(
        check2.diagnostics.is_empty(),
        "after2 must compile cleanly: {:?}",
        check2.diagnostics
    );

    // 3. Negative checks: reordered named call and all-positional call must NOT offer removal.
    for (req_id, needle) in [(4, "tls = false"), (5, "\"local\", 80")] {
        let acts = request_code_actions(
            &client,
            req_id,
            &uri,
            pos_of(&after2, needle),
            Some(vec![CodeActionKind::REFACTOR_REWRITE]),
        );
        assert!(
            !acts.iter().any(|a| a.title == "Remove argument names"),
            "must not offer Remove argument names at `{needle}`, got: {acts:?}"
        );
    }

    shutdown_server(&client, handle);
}

/// SPEC-0392 §870: `Merge with inner 'if'` (`refactor.rewrite`) combines nested `if` statements without
/// `else` using `&&` (parenthesizing `||` operands), while rejecting `else` branches and multi-statement blocks.
#[test]
fn merge_nested_if_refactor_combines_conditions_with_safe_parens_and_skips_else_cases() {
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client);

    let src = concat!(
        "fun check(a: Boolean, b: Boolean, c: Boolean): Int {\n",
        "    if (a || b) {\n",
        "        if (c) {\n",
        "            return 1\n",
        "        }\n",
        "    }\n",
        "    if (a) {\n",
        "        if (b) {\n",
        "            return 2\n",
        "        } else {\n",
        "            return 3\n",
        "        }\n",
        "    }\n",
        "    return 0\n",
        "}\n",
    );
    let uri = test_uri("merge_if.ko");
    let d = open_doc(&client, &uri, src);
    assert!(d.diagnostics.is_empty(), "seed clean: {:?}", d.diagnostics);

    // 1. Outer `if (a || b)` with nested `if (c)` -> `if ((a || b) && c) { return 1 }`.
    let a1 = request_code_actions(
        &client,
        2,
        &uri,
        pos_of(src, "if (a || b)"),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let merge = a1
        .iter()
        .find(|a| a.title == "Merge with inner 'if'")
        .unwrap_or_else(|| panic!("expected Merge with inner 'if', got: {a1:?}"));
    assert_eq!(merge.kind, Some(CodeActionKind::REFACTOR_REWRITE));
    let after = apply_edits(src, &extract_edits_for(merge.edit.as_ref().unwrap(), &uri));
    assert!(
        after.contains("if ((a || b) && c) {") && !after.contains("if (c)"),
        "unexpected merged if result:\n{after}"
    );
    let check = change_doc(&client, &uri, 2, &after);
    assert!(
        check.diagnostics.is_empty(),
        "merged if must compile cleanly: {:?}",
        check.diagnostics
    );

    // 2. Negative check: outer `if (a)` whose inner `if (b)` has an `else` branch must NOT merge.
    let a2 = request_code_actions(
        &client,
        3,
        &uri,
        pos_of(&after, "if (a)"),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    assert!(
        !a2.iter().any(|a| a.title == "Merge with inner 'if'"),
        "must not offer Merge with inner 'if' when inner if has else, got: {a2:?}"
    );

    shutdown_server(&client, handle);
}

/// SPEC-0392 §871: Diagnostic QuickFixes for `L0114` (enum case used in type position -> replace
/// with root enum type) and `L0035` (unsupported empty argument comma -> remove extra comma).
#[test]
fn quickfixes_replace_enum_case_type_for_l0114_and_remove_empty_argument_comma_for_l0035() {
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client);

    // 1. L0114: `fun paint(c: Color.Red): Int = 1` -> `fun paint(c: Color): Int = 1`
    let enum_src = concat!(
        "enum class Color { Red, Blue }\n",
        "fun paint(c: Color.Red): Int = 1\n",
    );
    let uri1 = test_uri("enum_case_type.ko");
    let d1 = open_doc(&client, &uri1, enum_src);
    assert!(
        d1.diagnostics
            .iter()
            .any(|d| d.code == Some(NumberOrString::String("L0114".to_owned()))),
        "expected L0114, got: {:?}",
        d1.diagnostics
    );
    let a1 = request_code_actions(
        &client,
        2,
        &uri1,
        pos_of(enum_src, "Color.Red"),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix1 = a1
        .iter()
        .find(|a| a.title == "Replace with root enum type 'Color'")
        .unwrap_or_else(|| panic!("expected L0114 quickfix, got: {a1:?}"));
    let fixed1 = apply_edits(
        enum_src,
        &extract_edits_for(fix1.edit.as_ref().unwrap(), &uri1),
    );
    assert!(
        fixed1.contains("fun paint(c: Color): Int = 1\n"),
        "unexpected L0114 fix result:\n{fixed1}"
    );
    let check1 = change_doc(&client, &uri1, 2, &fixed1);
    assert!(
        check1.diagnostics.is_empty(),
        "L0114 fix must leave zero diagnostics: {:?}",
        check1.diagnostics
    );

    // 2. L0035: `add(1, , 2)` -> `add(1, 2)`
    let comma_src = concat!(
        "fun add(a: Int, b: Int): Int = a + b\n",
        "fun caller(): Int = add(1, , 2)\n",
    );
    let uri2 = test_uri("empty_arg.ko");
    let d2 = open_doc(&client, &uri2, comma_src);
    assert!(
        d2.diagnostics
            .iter()
            .any(|d| d.code == Some(NumberOrString::String("L0035".to_owned()))),
        "expected L0035, got: {:?}",
        d2.diagnostics
    );
    let a2 = request_code_actions(
        &client,
        3,
        &uri2,
        pos_of(comma_src, ", 2)"),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix2 = a2
        .iter()
        .find(|a| a.title == "Remove empty argument")
        .unwrap_or_else(|| panic!("expected L0035 quickfix, got: {a2:?}"));
    let fixed2 = apply_edits(
        comma_src,
        &extract_edits_for(fix2.edit.as_ref().unwrap(), &uri2),
    );
    assert!(
        fixed2.contains("fun caller(): Int = add(1, 2)\n"),
        "unexpected L0035 fix result:\n{fixed2}"
    );
    let check2 = change_doc(&client, &uri2, 2, &fixed2);
    assert!(
        check2.diagnostics.is_empty(),
        "L0035 fix must leave zero diagnostics: {:?}",
        check2.diagnostics
    );

    shutdown_server(&client, handle);
}
