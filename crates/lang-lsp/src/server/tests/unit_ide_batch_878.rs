//! SPEC-0392 §878–§880 端到端 LSP 集成测试：
//! - §878 `is ` / `!is ` 智能类型测试补全（`when` 枚举变体去重补全与接口具体实现类补全）
//! - §879 函数体风格互转重构（`Convert to expression body` / `Convert to block body`）与冗余非空断言消除（`Remove redundant '!!'`）
//! - §880 `L0111` 非穷尽 `when` 补全剩余分支 QuickFix（支持普通/带负载/可空枚举、Boolean 与 `else` 分支，应用后零诊断）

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
    format!("file:///batch878/{name}").parse().expect("uri")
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

/// SPEC-0392 §878: Smart `is ` / `!is ` type-test completion suggests uncovered enum cases inside
/// `when (enumSubject)` and concrete implementing classes for interface expressions.
#[test]
fn type_check_completion_suggests_uncovered_enum_cases_and_interface_implementors() {
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client);

    // 1. Inside `when (s) { is Shape.Circle -> ...; is <cursor> }` -> suggests `Shape.Rect` and
    //    `Shape.Point`, skipping already-covered `Shape.Circle`.
    let enum_src = concat!(
        "enum class Shape {\n",
        "    Circle(radius: Int),\n",
        "    Rect(w: Int, h: Int),\n",
        "    Point\n",
        "}\n",
        "fun area(s: Shape): Int = when (s) {\n",
        "    is Shape.Circle -> s.radius\n",
        "    is \n",
        "}\n",
    );
    let uri = test_uri("type_check_comp.ko");
    let _ = open_doc(&client, &uri, enum_src);
    let cursor = offset_to_pos(
        enum_src,
        enum_src.find("    is \n").expect("is line") + "    is ".len(),
    );
    let items = request_completions(&client, 2, &uri, cursor);
    assert!(
        items
            .iter()
            .any(|i| i.label == "Shape.Rect" && i.kind == Some(CompletionItemKind::ENUM_MEMBER)),
        "expected `Shape.Rect` ENUM_MEMBER after `is `, got: {items:?}"
    );
    assert!(
        items.iter().any(|i| i.label == "Shape.Point"),
        "expected `Shape.Point` after `is `, got: {items:?}"
    );
    assert!(
        !items.iter().any(|i| i.label == "Shape.Circle"),
        "already-covered `Shape.Circle` must be skipped, got: {items:?}"
    );

    // 2. Expression `s !is Sh<cursor>` suggests matching enum cases.
    let expr_src = concat!(
        "enum class Shape {\n",
        "    Circle(radius: Int),\n",
        "    Point\n",
        "}\n",
        "fun check(s: Shape): Boolean = s !is Sh\n",
    );
    let _ = change_doc(&client, &uri, 2, expr_src);
    let expr_items = request_completions(&client, 3, &uri, pos_after(expr_src, "s !is Sh"));
    assert!(
        expr_items.iter().any(|i| i.label == "Shape.Circle")
            && expr_items.iter().any(|i| i.label == "Shape.Point"),
        "expected enum cases after `s !is Sh`, got: {expr_items:?}"
    );

    // 3. Interface subject `a is <cursor>` suggests visible concrete implementing classes.
    let iface_src = concat!(
        "interface Animal {\n",
        "    fun sound(): String\n",
        "}\n",
        "class Dog : Animal {\n",
        "    override fun sound(): String = \"woof\"\n",
        "}\n",
        "class Cat : Animal {\n",
        "    override fun sound(): String = \"meow\"\n",
        "}\n",
        "fun isDog(a: Animal): Boolean = a is \n",
    );
    let _ = change_doc(&client, &uri, 3, iface_src);
    let iface_items = request_completions(
        &client,
        4,
        &uri,
        offset_to_pos(
            iface_src,
            iface_src.find("a is \n").expect("a is") + "a is ".len(),
        ),
    );
    assert!(
        iface_items
            .iter()
            .any(|i| i.label == "Dog" && i.kind == Some(CompletionItemKind::CLASS)),
        "expected implementing class `Dog`, got: {iface_items:?}"
    );
    assert!(
        iface_items.iter().any(|i| i.label == "Cat"),
        "expected implementing class `Cat`, got: {iface_items:?}"
    );

    shutdown_server(&client, handle);
}

/// SPEC-0392 §879: Function body style toggles (`Convert to expression body` /
/// `Convert to block body`) and `Remove redundant '!!'` on non-nullable operands.
#[test]
fn function_body_toggle_and_redundant_nonnull_assert_refactors() {
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client);

    let src = concat!(
        "fun double(x: Int): Int {\n",
        "    return x * 2\n",
        "}\n",
        "fun triple(x: Int): Int = x * 3\n",
        "fun multi(x: Int): Int {\n",
        "    val y = x + 1\n",
        "    return y * 2\n",
        "}\n",
    );
    let uri = test_uri("body_and_nonnull.ko");
    let d = open_doc(&client, &uri, src);
    assert!(d.diagnostics.is_empty(), "seed clean: {:?}", d.diagnostics);

    // 1. `fun double(x: Int): Int { return x * 2 }` -> `fun double(x: Int): Int = x * 2`
    let a1 = request_code_actions(
        &client,
        2,
        &uri,
        pos_of(src, "return x * 2"),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let act1 = a1
        .iter()
        .find(|a| a.title == "Convert to expression body")
        .unwrap_or_else(|| panic!("expected Convert to expression body, got: {a1:?}"));
    let after1 = apply_edits(src, &extract_edits_for(act1.edit.as_ref().unwrap(), &uri));
    assert!(
        after1.contains("fun double(x: Int): Int = x * 2\n"),
        "unexpected after1:\n{after1}"
    );
    let c1 = change_doc(&client, &uri, 2, &after1);
    assert!(
        c1.diagnostics.is_empty(),
        "after1 clean: {:?}",
        c1.diagnostics
    );

    // 2. `fun triple(x: Int): Int = x * 3` -> `fun triple(x: Int): Int { return x * 3 }`
    let a2 = request_code_actions(
        &client,
        3,
        &uri,
        pos_of(&after1, "= x * 3"),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let act2 = a2
        .iter()
        .find(|a| a.title == "Convert to block body")
        .unwrap_or_else(|| panic!("expected Convert to block body, got: {a2:?}"));
    let after2 = apply_edits(
        &after1,
        &extract_edits_for(act2.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        after2.contains("fun triple(x: Int): Int {\n    return x * 3\n}\n"),
        "unexpected after2:\n{after2}"
    );
    let c2 = change_doc(&client, &uri, 3, &after2);
    assert!(
        c2.diagnostics.is_empty(),
        "after2 clean: {:?}",
        c2.diagnostics
    );

    // 3. Negative check: multi-statement `multi` must NOT offer `Convert to expression body`.
    let a3 = request_code_actions(
        &client,
        4,
        &uri,
        pos_of(&after2, "return y * 2"),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    assert!(
        !a3.iter().any(|a| a.title == "Convert to expression body"),
        "must not convert multi-statement block to expression body, got: {a3:?}"
    );

    // 4. `x!!` on non-nullable `Int` publishes `L0085` (without crashing ownership recovery)
    //    and offers `Remove redundant '!!'` -> `x`, compiling cleanly after applying.
    let assert_src = concat!(
        "fun redundantAssert(x: Int): Int = x!!\n",
        "fun realAssert(x: Int?): Int = x!!\n",
    );
    let d4 = change_doc(&client, &uri, 4, assert_src);
    assert!(
        d4.diagnostics.iter().any(|d| {
            matches!(&d.code, Some(lsp_types::NumberOrString::String(s)) if s == "L0085")
        }),
        "expected L0085 on non-nullable x!!, got: {:?}",
        d4.diagnostics
    );
    let a4 = request_code_actions(
        &client,
        5,
        &uri,
        pos_of(assert_src, "x!!\nfun realAssert"),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let act4 = a4
        .iter()
        .find(|a| a.title == "Remove redundant '!!'")
        .unwrap_or_else(|| panic!("expected Remove redundant '!!', got: {a4:?}"));
    let after4 = apply_edits(
        assert_src,
        &extract_edits_for(act4.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        after4.contains("fun redundantAssert(x: Int): Int = x\n"),
        "unexpected after4:\n{after4}"
    );
    let c4 = change_doc(&client, &uri, 5, &after4);
    assert!(
        c4.diagnostics.is_empty(),
        "after4 clean: {:?}",
        c4.diagnostics
    );

    // 5. Negative check: `x!!` on genuinely nullable `Int?` must NOT offer `Remove redundant '!!'`.
    let real_assert_pos = offset_to_pos(
        &after4,
        after4.find("fun realAssert(x: Int?): Int = ").unwrap()
            + "fun realAssert(x: Int?): Int = ".len(),
    );
    let a5_exact = request_code_actions(
        &client,
        6,
        &uri,
        real_assert_pos,
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    assert!(
        !a5_exact.iter().any(|a| a.title == "Remove redundant '!!'"),
        "must not remove non-redundant '!!' on Int?, got: {a5_exact:?}"
    );

    shutdown_server(&client, handle);
}

/// SPEC-0392 §880: `L0111` QuickFix adds remaining branches for non-exhaustive `when` expressions
/// (unit + payload + nullable enums, `Boolean`, and open-domain `else`), compiling cleanly after apply.
#[test]
fn non_exhaustive_when_quickfix_adds_remaining_enum_boolean_and_else_branches() {
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client);

    // 1. Nullable enum with both unit and payload variants.
    let enum_src = concat!(
        "enum class Shape {\n",
        "    Circle(radius: Int),\n",
        "    Rect(w: Int, h: Int),\n",
        "    Point\n",
        "}\n",
        "fun describe(s: Shape?): Int = when (s) {\n",
        "    is Shape.Circle -> s.radius\n",
        "}\n",
    );
    let uri = test_uri("when_exhaustive.ko");
    let d1 = open_doc(&client, &uri, enum_src);
    assert!(
        d1.diagnostics.iter().any(|d| {
            matches!(&d.code, Some(lsp_types::NumberOrString::String(s)) if s == "L0111")
        }),
        "expected L0111 on non-exhaustive when, got: {:?}",
        d1.diagnostics
    );

    let acts1 = request_code_actions(
        &client,
        2,
        &uri,
        pos_of(enum_src, "when (s)"),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let qf1 = acts1
        .iter()
        .find(|a| a.title == "Add remaining branches")
        .unwrap_or_else(|| panic!("expected Add remaining branches QuickFix, got: {acts1:?}"));
    let fixed1 = apply_edits(
        enum_src,
        &extract_edits_for(qf1.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        fixed1.contains("is Shape.Rect -> error(\"TODO\")")
            && fixed1.contains("Shape.Point -> error(\"TODO\")")
            && fixed1.contains("null -> error(\"TODO\")"),
        "unexpected fixed1:\n{fixed1}"
    );
    let check1 = change_doc(&client, &uri, 2, &fixed1);
    assert!(
        check1.diagnostics.is_empty(),
        "applying enum remaining branches must resolve L0111 cleanly:\n{fixed1}\ndiags: {:?}",
        check1.diagnostics
    );

    // 2. Boolean `when` missing `false`.
    let bool_src = concat!(
        "fun flag(b: Boolean): Int = when (b) {\n",
        "    true -> 1\n",
        "}\n",
    );
    let d2 = change_doc(&client, &uri, 3, bool_src);
    assert!(
        d2.diagnostics.iter().any(|d| {
            matches!(&d.code, Some(lsp_types::NumberOrString::String(s)) if s == "L0111")
        }),
        "expected L0111 on Boolean when, got: {:?}",
        d2.diagnostics
    );
    let acts2 = request_code_actions(
        &client,
        3,
        &uri,
        pos_of(bool_src, "when (b)"),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let qf2 = acts2
        .iter()
        .find(|a| a.title == "Add remaining branches")
        .unwrap_or_else(|| panic!("expected Add remaining branches for Boolean, got: {acts2:?}"));
    let fixed2 = apply_edits(
        bool_src,
        &extract_edits_for(qf2.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        fixed2.contains("false -> error(\"TODO\")"),
        "unexpected fixed2:\n{fixed2}"
    );
    let check2 = change_doc(&client, &uri, 4, &fixed2);
    assert!(
        check2.diagnostics.is_empty(),
        "applying Boolean branch must resolve L0111 cleanly:\n{fixed2}\ndiags: {:?}",
        check2.diagnostics
    );

    // 3. Open-domain `Int` `when` -> `Add 'else' branch`.
    let int_src = concat!(
        "fun label(n: Int): Int = when (n) {\n",
        "    1 -> 10\n",
        "}\n",
    );
    let _ = change_doc(&client, &uri, 5, int_src);
    let acts3 = request_code_actions(
        &client,
        4,
        &uri,
        pos_of(int_src, "when (n)"),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let qf3 = acts3
        .iter()
        .find(|a| a.title == "Add 'else' branch")
        .unwrap_or_else(|| panic!("expected Add 'else' branch for Int when, got: {acts3:?}"));
    let fixed3 = apply_edits(
        int_src,
        &extract_edits_for(qf3.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        fixed3.contains("else -> error(\"TODO\")"),
        "unexpected fixed3:\n{fixed3}"
    );
    let check3 = change_doc(&client, &uri, 6, &fixed3);
    assert!(
        check3.diagnostics.is_empty(),
        "applying else branch must resolve L0111 cleanly:\n{fixed3}\ndiags: {:?}",
        check3.diagnostics
    );

    shutdown_server(&client, handle);
}
