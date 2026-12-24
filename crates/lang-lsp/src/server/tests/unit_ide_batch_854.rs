//! SPEC-0392 §854–§856 端到端 LSP 集成测试：
//! - §854 `Convert 'when' to 'if'` 重构（支持无主体 `when` 与纯主体 `when(x)`，排除含副作用调用主体）
//! - §855 De Morgan 布尔重构（`Replace '&&' with '||'` / `Replace '||' with '&&'`，智能消去双重否定与比较取反）
//! - §856 `textDocument/declaration`（`override` 方法声明与调用点直达接口声明，普通符号解析到声明处）

use super::*;
use lsp_types::{
    ClientCapabilities, CodeActionClientCapabilities, CodeActionContext, CodeActionKind,
    CodeActionLiteralSupport, CodeActionOrCommand, CodeActionParams, CodeActionResponse,
    CodeActionTriggerKind, GotoDefinitionResponse, Range, TextDocumentClientCapabilities,
    TextDocumentIdentifier, TextDocumentPositionParams, TextEdit, Uri, WorkspaceEdit,
    request::{CodeActionRequest, GotoDeclaration, GotoDeclarationParams},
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
    format!("file:///batch854/{name}").parse().expect("uri")
}

fn initialize_server(client: &Connection, options: Option<serde_json::Value>) -> InitializeResult {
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
    let mut params = serde_json::to_value(InitializeParams {
        capabilities,
        ..InitializeParams::default()
    })
    .expect("params");
    if let Some(options) = options {
        params["initializationOptions"] = options;
    }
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
) -> Vec<lsp_types::CodeAction> {
    let params = CodeActionParams {
        text_document: TextDocumentIdentifier::new(uri.clone()),
        range: Range::new(pos, pos),
        context: CodeActionContext {
            diagnostics: Vec::new(),
            only: None,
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

/// SPEC-0392 §854: `Convert 'when' to 'if'` 支持无主体与纯主体 `when`，排除调用主体。
#[test]
fn replace_when_with_if_converts_subjectless_and_pure_subject_when() {
    let text = concat!(
        "fun nextCode(): Int = 1\n",
        "fun classify(x: Int, code: Int): Int {\n",
        "    val sign = when {\n",
        "        x > 0 -> 1\n",
        "        x < 0 -> -1\n",
        "        else -> 0\n",
        "    }\n",
        "    val bucket = when (code) {\n",
        "        1 -> 10\n",
        "        2, 3 -> 20\n",
        "        else -> 30\n",
        "    }\n",
        "    val impure = when (nextCode()) {\n",
        "        1 -> 100\n",
        "        2 -> 150\n",
        "        else -> 200\n",
        "    }\n",
        "    return sign + bucket + impure\n",
        "}\n",
    );
    let uri = test_uri("when_to_if.ko");
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client, None);
    let diag = open_doc(&client, &uri, text);
    assert!(diag.diagnostics.is_empty(), "got {:?}", diag.diagnostics);

    // 1. Subjectless `when` -> `if / else if / else`.
    let pos1 = pos_of(text, "when {");
    let actions1 = request_code_actions(&client, 2, &uri, pos1);
    let replace1 = actions1
        .iter()
        .find(|a| a.title == "Convert 'when' to 'if'")
        .expect("expected Convert 'when' to 'if' on subjectless when");
    assert_eq!(replace1.kind, Some(CodeActionKind::REFACTOR_REWRITE));
    let edited1 = apply_edits(
        text,
        &extract_edits_for(replace1.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        edited1.contains(concat!(
            "val sign = if (x > 0) {\n        1\n    } else if (x < 0) {\n",
            "        -1\n    } else {\n        0\n    }",
        )),
        "unexpected edited1:\n{edited1}"
    );
    let check1 = open_doc(&client, &test_uri("when_to_if_check1.ko"), &edited1);
    assert!(
        check1.diagnostics.is_empty(),
        "got {:?}",
        check1.diagnostics
    );

    // 2. Pure-subject `when (code)` with multi-alternative arm `2, 3`.
    let pos2 = pos_of(text, "when (code)");
    let actions2 = request_code_actions(&client, 3, &uri, pos2);
    let replace2 = actions2
        .iter()
        .find(|a| a.title == "Convert 'when' to 'if'")
        .expect("expected Convert 'when' to 'if' on pure subject when");
    let edited2 = apply_edits(
        text,
        &extract_edits_for(replace2.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        edited2.contains(concat!(
            "val bucket = if (code == 1) {\n        10\n",
            "    } else if (code == 2 || code == 3) {\n        20\n    } else {\n        30\n    }",
        )),
        "unexpected edited2:\n{edited2}"
    );
    let check2 = open_doc(&client, &test_uri("when_to_if_check2.ko"), &edited2);
    assert!(
        check2.diagnostics.is_empty(),
        "got {:?}",
        check2.diagnostics
    );

    // 3. Call-expression subject `when (nextCode())` must NOT offer conversion.
    let pos3 = pos_of(text, "when (nextCode())");
    let actions3 = request_code_actions(&client, 4, &uri, pos3);
    assert!(
        actions3.iter().all(|a| a.title != "Convert 'when' to 'if'"),
        "must not offer when->if for impure call subject: {actions3:?}"
    );

    shutdown_server(&client, handle);
}

/// SPEC-0392 §855: De Morgan 布尔重构（`&&` 与 `||` 双向转换并智能取反）。
#[test]
fn de_morgan_refactor_transforms_and_or_with_smart_negation() {
    let text = concat!(
        "fun logic(x: Int, y: Int, a: Boolean, b: Boolean): Boolean {\n",
        "    val c1 = !(x > 0 && y < 10)\n",
        "    val c2 = !a && !b\n",
        "    val c3 = a || b\n",
        "    val c4 = !(a || b)\n",
        "    return c1 && c2 && c3 && c4\n",
        "}\n",
    );
    let uri = test_uri("demorgan.ko");
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client, None);
    let diag = open_doc(&client, &uri, text);
    assert!(diag.diagnostics.is_empty(), "got {:?}", diag.diagnostics);

    for (req_id, needle, expected_title, expected_snippet) in [
        (
            2,
            "&& y < 10",
            "Apply De Morgan's law",
            "val c1 = x <= 0 || y >= 10",
        ),
        (3, "&& !b", "Apply De Morgan's law", "val c2 = !(a || b)"),
        (
            4,
            "|| b\n",
            "Replace '||' with '&&'",
            "val c3 = !(!a && !b)",
        ),
        (5, "|| b)", "Apply De Morgan's law", "val c4 = !a && !b"),
    ] {
        let pos = pos_of(text, needle);
        let actions = request_code_actions(&client, req_id, &uri, pos);
        let action = actions
            .iter()
            .find(|a| a.title == expected_title)
            .unwrap_or_else(|| {
                panic!("expected `{expected_title}` at `{needle}`, got {actions:?}")
            });
        assert_eq!(action.kind, Some(CodeActionKind::REFACTOR_REWRITE));
        let edited = apply_edits(
            text,
            &extract_edits_for(action.edit.as_ref().unwrap(), &uri),
        );
        assert!(
            edited.contains(expected_snippet),
            "expected `{expected_snippet}` in:\n{edited}"
        );
        let check = open_doc(
            &client,
            &test_uri(&format!("demorgan_check_{req_id}.ko")),
            &edited,
        );
        assert!(
            check.diagnostics.is_empty(),
            "De Morgan rewrite produced diagnostics: {:?}\n{}",
            check.diagnostics,
            edited
        );
    }

    shutdown_server(&client, handle);
}

/// SPEC-0392 §856: `textDocument/declaration` 在 `override` 方法声明与调用点直达接口声明。
#[test]
fn goto_declaration_resolves_override_method_to_interface_declaration() {
    let iface_uri = test_uri("iface.ko");
    let impl_uri = test_uri("impl.ko");
    let iface_src = concat!(
        "package demo\n",
        "\n",
        "public interface Greeter {\n",
        "    fun greet(): String\n",
        "}\n",
        "\n",
        "public fun topHelper(): Int = 1\n",
    );
    let impl_src = concat!(
        "package demo\n",
        "\n",
        "class Robot : Greeter {\n",
        "    override fun greet(): String = \"hi\"\n",
        "}\n",
        "\n",
        "fun run(): String {\n",
        "    val r = Robot()\n",
        "    val n = topHelper()\n",
        "    if (n > 0) {\n",
        "        return r.greet()\n",
        "    }\n",
        "    return \"\"\n",
        "}\n",
    );
    let source_set = serde_json::json!({
        "koven": {
            "sourceSet": {
                "schema": "koven.lsp.source-set",
                "version": 1,
                "roots": ["src"],
                "sources": [
                    {"root": "src", "logicalPath": "demo/iface.ko", "uri": iface_uri.as_str(), "text": iface_src},
                    {"root": "src", "logicalPath": "demo/impl.ko", "uri": impl_uri.as_str(), "text": impl_src}
                ]
            }
        }
    });

    let (client, handle) = spawn_server();
    let init = initialize_server(&client, Some(source_set));
    let _ = receive_publications(&client, 2);
    assert!(
        init.capabilities.declaration_provider.is_some(),
        "server must advertise declarationProvider"
    );

    let query_decl = |id: i32, uri: &Uri, pos: Position| -> Option<GotoDefinitionResponse> {
        serde_json::from_value(send_request_value(
            &client,
            id,
            GotoDeclaration::METHOD,
            serde_json::to_value(GotoDeclarationParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier::new(uri.clone()),
                    position: pos,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .expect("declaration params"),
        ))
        .expect("declaration result")
    };

    // 1. Cursor on `override fun greet` declaration in impl.ko -> interface `fun greet` in iface.ko (line 3).
    let override_pos = pos_of(impl_src, "greet(): String");
    let res1 = query_decl(2, &impl_uri, override_pos).expect("declaration for override fun");
    let loc1 = match res1 {
        GotoDefinitionResponse::Scalar(l) => l,
        GotoDefinitionResponse::Array(v) => v.into_iter().next().expect("non-empty"),
        other => panic!("unexpected response {other:?}"),
    };
    assert_eq!(loc1.uri, iface_uri);
    assert_eq!(loc1.range.start, pos_of(iface_src, "greet(): String"));

    // 2. Cursor on `r.greet()` call site in impl.ko -> interface `fun greet` in iface.ko.
    let call_pos = pos_of(impl_src, "greet()\n");
    let res2 = query_decl(3, &impl_uri, call_pos).expect("declaration for override call site");
    let loc2 = match res2 {
        GotoDefinitionResponse::Scalar(l) => l,
        GotoDefinitionResponse::Array(v) => v.into_iter().next().expect("non-empty"),
        other => panic!("unexpected response {other:?}"),
    };
    assert_eq!(loc2.uri, iface_uri);
    assert_eq!(loc2.range.start, pos_of(iface_src, "greet(): String"));

    // 3. Cursor on regular function call `topHelper()` -> `public fun topHelper` in iface.ko.
    let helper_pos = pos_of(impl_src, "topHelper()");
    let res3 = query_decl(4, &impl_uri, helper_pos).expect("declaration for topHelper");
    let loc3 = match res3 {
        GotoDefinitionResponse::Scalar(l) => l,
        GotoDefinitionResponse::Array(v) => v.into_iter().next().expect("non-empty"),
        other => panic!("unexpected response {other:?}"),
    };
    assert_eq!(loc3.uri, iface_uri);
    assert_eq!(loc3.range.start, pos_of(iface_src, "topHelper(): Int"));

    shutdown_server(&client, handle);
}
