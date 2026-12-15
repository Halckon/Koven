//! SPEC-0392 §875–§877 端到端 LSP 集成测试：
//! - §875 空安全重构：`Convert 'if' to '?:'`、`Convert '?:' to 'if'` 与 `Convert 'if' to '?.'`（校验 Copyable 与无重复求值）
//! - §876 局部可变性切换重构：`Convert 'val' to 'var'` 与 `Convert 'var' to 'val'`（拒绝被赋值/`&inout` 修改的变量及 `borrow val`/`const val`）
//! - §877 `override ` 接口覆写方法补全（支持泛型接口参数替换、跳过已实现方法、插入后直接消除 `L0101`）

use super::*;
use lsp_types::{
    ClientCapabilities, CodeActionClientCapabilities, CodeActionContext, CodeActionKind,
    CodeActionLiteralSupport, CodeActionOrCommand, CodeActionParams, CodeActionResponse,
    CodeActionTriggerKind, CompletionItem, CompletionItemKind, CompletionParams,
    CompletionResponse, DidChangeTextDocumentParams, Range, TextDocumentClientCapabilities,
    TextDocumentContentChangeEvent, TextDocumentIdentifier, TextDocumentPositionParams, TextEdit,
    Uri, VersionedTextDocumentIdentifier, WorkspaceEdit,
    notification::DidChangeTextDocument,
    request::{CodeActionRequest, Completion},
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
    format!("file:///batch875/{name}").parse().expect("uri")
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

fn offset_to_pos(text: &str, idx: usize) -> Position {
    let prefix = &text[..idx];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() as u32;
    let line_start = prefix.rfind('\n').map_or(0, |i| i + 1);
    let character = text[line_start..idx]
        .chars()
        .map(|c| c.len_utf16() as u32)
        .sum();
    Position::new(line, character)
}

fn pos_of(text: &str, needle: &str) -> Position {
    let idx = text
        .find(needle)
        .unwrap_or_else(|| panic!("missing needle `{needle}` in:\n{text}"));
    offset_to_pos(text, idx)
}

fn pos_after(text: &str, needle: &str) -> Position {
    let idx = text
        .find(needle)
        .unwrap_or_else(|| panic!("missing needle `{needle}` in:\n{text}"))
        + needle.len();
    offset_to_pos(text, idx)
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
    if let Some(lsp_types::DocumentChanges::Operations(ops)) = &edit.document_changes {
        return ops
            .iter()
            .filter_map(|op| match op {
                lsp_types::DocumentChangeOperation::Edit(de) if &de.text_document.uri == uri => {
                    Some(de.edits.iter().map(|e| match e {
                        lsp_types::OneOf::Left(te) => te.clone(),
                        lsp_types::OneOf::Right(annotated) => annotated.text_edit.clone(),
                    }))
                }
                _ => None,
            })
            .flatten()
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

fn request_completions(
    client: &Connection,
    id: i32,
    uri: &Uri,
    position: Position,
) -> Vec<CompletionItem> {
    let params = CompletionParams {
        text_document_position: TextDocumentPositionParams::new(
            TextDocumentIdentifier::new(uri.clone()),
            position,
        ),
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
        context: None,
    };
    let val = send_request_value(
        client,
        id,
        Completion::METHOD,
        serde_json::to_value(params).expect("completion params"),
    );
    let resp: Option<CompletionResponse> = serde_json::from_value(val).expect("completion resp");
    match resp {
        Some(CompletionResponse::Array(items)) => items,
        Some(CompletionResponse::List(list)) => list.items,
        None => Vec::new(),
    }
}

/// SPEC-0392 §875: Null-safety refactors convert between `if` and `?:` (skipping non-simple LHS on
/// `?:` -> `if`) and convert `if (u != null) u.age else null` to `u?.age` only for Copyable fields.
#[test]
fn null_safety_refactors_convert_between_if_elvis_and_safe_member_with_copyable_guard() {
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client);

    let src = concat!(
        "class User(val name: String, val age: Int)\n",
        "fun makeOpt(): Int? = 7\n",
        "fun neqElvis(x: Int?): Int = if (x != null) x else 42\n",
        "fun eqElvis(x: Int?): Int = if (x == null) 42 else x\n",
        "fun expandElvis(x: Int?): Int = x ?: 42\n",
        "fun callElvis(): Int = makeOpt() ?: 42\n",
        "fun safeAge(u: User?): Int? = if (u != null) u.age else null\n",
        "fun safeAgeEq(u: User?): Int? = if (u == null) null else u.age\n",
        "fun moveOnlyGuard(u: User?): String? = if (u != null) u.name.clone() else null\n",
    );
    let uri = test_uri("null_safety_refactors.ko");
    let d = open_doc(&client, &uri, src);
    assert!(d.diagnostics.is_empty(), "seed clean: {:?}", d.diagnostics);

    // 1. `if (x != null) x else 42` -> `x ?: 42`
    let a1 = request_code_actions(
        &client,
        2,
        &uri,
        pos_of(src, "if (x != null) x else 42"),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let act1 = a1
        .iter()
        .find(|a| a.title == "Convert 'if' to '?:'")
        .unwrap_or_else(|| panic!("expected Convert 'if' to '?:', got: {a1:?}"));
    let after1 = apply_edits(src, &extract_edits_for(act1.edit.as_ref().unwrap(), &uri));
    assert!(
        after1.contains("fun neqElvis(x: Int?): Int = x ?: 42\n"),
        "unexpected after1:\n{after1}"
    );
    let c1 = change_doc(&client, &uri, 2, &after1);
    assert!(
        c1.diagnostics.is_empty(),
        "after1 clean: {:?}",
        c1.diagnostics
    );

    // 2. `if (x == null) 42 else x` -> `x ?: 42`
    let a2 = request_code_actions(
        &client,
        3,
        &uri,
        pos_of(&after1, "if (x == null) 42 else x"),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let act2 = a2
        .iter()
        .find(|a| a.title == "Convert 'if' to '?:'")
        .unwrap_or_else(|| panic!("expected Convert 'if' to '?:' for ==, got: {a2:?}"));
    let after2 = apply_edits(
        &after1,
        &extract_edits_for(act2.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        after2.contains("fun eqElvis(x: Int?): Int = x ?: 42\n"),
        "unexpected after2:\n{after2}"
    );
    let c2 = change_doc(&client, &uri, 3, &after2);
    assert!(
        c2.diagnostics.is_empty(),
        "after2 clean: {:?}",
        c2.diagnostics
    );

    // 3. `x ?: 42` -> `if (x != null) x else 42`
    let a3 = request_code_actions(
        &client,
        4,
        &uri,
        pos_after(&after2, "fun expandElvis(x: Int?): Int = "),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let act3 = a3
        .iter()
        .find(|a| a.title == "Convert '?:' to 'if'")
        .unwrap_or_else(|| panic!("expected Convert '?:' to 'if', got: {a3:?}"));
    let after3 = apply_edits(
        &after2,
        &extract_edits_for(act3.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        after3.contains("fun expandElvis(x: Int?): Int = if (x != null) x else 42\n"),
        "unexpected after3:\n{after3}"
    );
    let c3 = change_doc(&client, &uri, 4, &after3);
    assert!(
        c3.diagnostics.is_empty(),
        "after3 clean: {:?}",
        c3.diagnostics
    );

    // 4. Negative check: `makeOpt() ?: 42` must NOT offer `Convert '?:' to 'if'`.
    let a4 = request_code_actions(
        &client,
        5,
        &uri,
        pos_of(&after3, "makeOpt() ?: 42"),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    assert!(
        !a4.iter().any(|a| a.title == "Convert '?:' to 'if'"),
        "must not expand Elvis with call LHS, got: {a4:?}"
    );

    // 5. `if (u != null) u.age else null` -> `u?.age`
    let a5 = request_code_actions(
        &client,
        6,
        &uri,
        pos_of(&after3, "if (u != null) u.age else null"),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let act5 = a5
        .iter()
        .find(|a| a.title == "Convert 'if' to '?.'")
        .unwrap_or_else(|| panic!("expected Convert 'if' to '?.', got: {a5:?}"));
    let after5 = apply_edits(
        &after3,
        &extract_edits_for(act5.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        after5.contains("fun safeAge(u: User?): Int? = u?.age\n"),
        "unexpected after5:\n{after5}"
    );
    let c5 = change_doc(&client, &uri, 5, &after5);
    assert!(
        c5.diagnostics.is_empty(),
        "after5 clean: {:?}",
        c5.diagnostics
    );

    // 6. `if (u == null) null else u.age` -> `u?.age`
    let a6 = request_code_actions(
        &client,
        7,
        &uri,
        pos_of(&after5, "if (u == null) null else u.age"),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let act6 = a6
        .iter()
        .find(|a| a.title == "Convert 'if' to '?.'")
        .unwrap_or_else(|| panic!("expected Convert 'if' to '?.' for ==, got: {a6:?}"));
    let after6 = apply_edits(
        &after5,
        &extract_edits_for(act6.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        after6.contains("fun safeAgeEq(u: User?): Int? = u?.age\n"),
        "unexpected after6:\n{after6}"
    );
    let c6 = change_doc(&client, &uri, 6, &after6);
    assert!(
        c6.diagnostics.is_empty(),
        "after6 clean: {:?}",
        c6.diagnostics
    );

    // 7. Negative check: MoveOnly field `if (u != null) u.name.clone() else null` must NOT convert to `?.`.
    let a7 = request_code_actions(
        &client,
        8,
        &uri,
        pos_of(&after6, "if (u != null) u.name.clone() else null"),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    assert!(
        !a7.iter().any(|a| a.title == "Convert 'if' to '?.'"),
        "must not convert non-Copyable/method expression to '?.', got: {a7:?}"
    );

    shutdown_server(&client, handle);
}

/// SPEC-0392 §876: `Convert 'val' to 'var'` and `Convert 'var' to 'val'` toggle mutability on
/// local variables while rejecting mutated `var`s (assignments / `&inout`), `borrow val`, and `const val`.
#[test]
fn mutability_toggle_refactor_converts_val_var_and_guards_mutated_variables() {
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client);

    let src = concat!(
        "const val TOP = 1\n",
        "class Box(val name: String)\n",
        "fun bump(inout n: Int) { n = n + 1 }\n",
        "fun demo(box: Box): Int {\n",
        "    val plain = 10\n",
        "    var neverMutated = 20\n",
        "    var reassigned = 30\n",
        "    reassigned = 31\n",
        "    var inoutMutated = 40\n",
        "    bump(&inoutMutated)\n",
        "    borrow val borrowed = box.name\n",
        "    return plain + neverMutated + reassigned + inoutMutated\n",
        "}\n",
    );
    let uri = test_uri("mutability_toggle.ko");
    let d = open_doc(&client, &uri, src);
    assert!(d.diagnostics.is_empty(), "seed clean: {:?}", d.diagnostics);

    // 1. `val plain = 10` -> `var plain = 10`
    let a1 = request_code_actions(
        &client,
        2,
        &uri,
        pos_of(src, "val plain = 10"),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let act1 = a1
        .iter()
        .find(|a| a.title == "Convert 'val' to 'var'")
        .unwrap_or_else(|| panic!("expected Convert 'val' to 'var', got: {a1:?}"));
    let after1 = apply_edits(src, &extract_edits_for(act1.edit.as_ref().unwrap(), &uri));
    assert!(
        after1.contains("    var plain = 10\n"),
        "unexpected after1:\n{after1}"
    );
    let c1 = change_doc(&client, &uri, 2, &after1);
    assert!(
        c1.diagnostics.is_empty(),
        "after1 clean: {:?}",
        c1.diagnostics
    );

    // 2. `var neverMutated = 20` -> `val neverMutated = 20`
    let a2 = request_code_actions(
        &client,
        3,
        &uri,
        pos_of(&after1, "var neverMutated = 20"),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let act2 = a2
        .iter()
        .find(|a| a.title == "Convert 'var' to 'val'")
        .unwrap_or_else(|| panic!("expected Convert 'var' to 'val', got: {a2:?}"));
    let after2 = apply_edits(
        &after1,
        &extract_edits_for(act2.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        after2.contains("    val neverMutated = 20\n"),
        "unexpected after2:\n{after2}"
    );
    let c2 = change_doc(&client, &uri, 3, &after2);
    assert!(
        c2.diagnostics.is_empty(),
        "after2 clean: {:?}",
        c2.diagnostics
    );

    // 3. Negative checks: reassigned `var`, `&inout`-mutated `var`, `borrow val`, and `const val`.
    for (req_id, needle, forbidden) in [
        (4, "var reassigned = 30", "Convert 'var' to 'val'"),
        (5, "var inoutMutated = 40", "Convert 'var' to 'val'"),
        (
            6,
            "borrow val borrowed = box.name",
            "Convert 'val' to 'var'",
        ),
        (7, "const val TOP = 1", "Convert 'val' to 'var'"),
    ] {
        let acts = request_code_actions(
            &client,
            req_id,
            &uri,
            pos_of(&after2, needle),
            Some(vec![CodeActionKind::REFACTOR_REWRITE]),
        );
        assert!(
            !acts.iter().any(|a| a.title == forbidden),
            "must NOT offer `{forbidden}` at `{needle}`, got: {acts:?}"
        );
    }

    shutdown_server(&client, handle);
}

/// SPEC-0392 §877: Typing `override ` inside a nominal implementing a (generic) interface offers
/// unimplemented interface method override stubs with substituted types, skips already-implemented
/// methods, and compiles cleanly once inserted.
#[test]
fn override_completion_offers_unimplemented_interface_methods_with_substituted_signatures() {
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client);

    let src = concat!(
        "interface Mapper<T> {\n",
        "    fun map(input: T): T\n",
        "    fun tag(): String\n",
        "}\n",
        "class IntMapper : Mapper<Int> {\n",
        "    override fun tag(): String = \"int\"\n",
        "    override \n",
        "}\n",
    );
    let uri = test_uri("override_comp.ko");
    let _ = open_doc(&client, &uri, src);

    let cursor = offset_to_pos(
        src,
        src.find("    override \n").expect("override line") + "    override ".len(),
    );
    let items = request_completions(&client, 2, &uri, cursor);
    let map_item = items
        .iter()
        .find(|i| i.label == "fun map")
        .unwrap_or_else(|| panic!("expected `fun map` override completion, got: {items:?}"));
    assert_eq!(map_item.kind, Some(CompletionItemKind::METHOD));
    let insert = map_item
        .insert_text
        .as_deref()
        .expect("override completion must provide insert_text");
    assert!(
        insert.contains("fun map(input: Int): Int") && insert.contains("error(\"TODO\")"),
        "unexpected override insert_text:\n{insert}"
    );
    assert!(
        !items.iter().any(|i| i.label == "fun tag"),
        "already-implemented `tag` must NOT be suggested again, got: {items:?}"
    );

    // Apply the completion text at cursor and verify zero diagnostics (`L0101` resolved!).
    let applied = apply_edits(
        src,
        &[TextEdit::new(Range::new(cursor, cursor), insert.to_owned())],
    );
    let check = change_doc(&client, &uri, 2, &applied);
    assert!(
        check.diagnostics.is_empty(),
        "applying override completion must compile cleanly:\n{applied}\ndiagnostics: {:?}",
        check.diagnostics
    );

    // Prefix filtering check: `override ma<cursor>` still offers `fun map`.
    let src_prefix = concat!(
        "interface Mapper<T> {\n",
        "    fun map(input: T): T\n",
        "    fun tag(): String\n",
        "}\n",
        "class IntMapper : Mapper<Int> {\n",
        "    override fun tag(): String = \"int\"\n",
        "    override ma\n",
        "}\n",
    );
    let _ = change_doc(&client, &uri, 3, src_prefix);
    let items_prefix =
        request_completions(&client, 3, &uri, pos_after(src_prefix, "    override ma"));
    assert!(
        items_prefix.iter().any(|i| i.label == "fun map"),
        "expected `fun map` with prefix `ma`, got: {items_prefix:?}"
    );

    shutdown_server(&client, handle);
}
