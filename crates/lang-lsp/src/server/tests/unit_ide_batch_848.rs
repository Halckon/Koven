//! SPEC-0392 §848–§850 端到端 LSP 集成测试：
//! - §848 `textDocument/documentLink` 跨文件导入链接跳转（具名导入、别名导入、通配符导入）
//! - §849 `Flip binary expression` 重构（比较/可交换运算符翻转，排除非交换运算与字符串拼接 `+`）
//! - §850 `Replace 'if' with 'when'` 重构（支持 `if/else` 与多分支 `if/else if/else` 阶梯，并验证产出代码零诊断）

use super::*;
use lsp_types::{
    ClientCapabilities, CodeActionClientCapabilities, CodeActionContext, CodeActionKind,
    CodeActionLiteralSupport, CodeActionOrCommand, CodeActionParams, CodeActionResponse,
    CodeActionTriggerKind, DocumentLink, DocumentLinkParams, Range, TextDocumentClientCapabilities,
    TextDocumentIdentifier, TextEdit, Uri, WorkspaceEdit,
    request::{CodeActionRequest, DocumentLinkRequest},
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
    format!("file:///batch848/{name}").parse().expect("uri")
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

fn slice_range(text: &str, range: Range) -> &str {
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
    &text[offset_of(range.start)..offset_of(range.end)]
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

/// SPEC-0392 §848: `textDocument/documentLink` 解析具名导入、别名导入与通配符导入为跨文件链接。
#[test]
fn document_links_resolve_cross_file_symbol_and_wildcard_imports() {
    let types_uri = test_uri("types.ko");
    let app_uri = test_uri("app.ko");
    let types_src = concat!(
        "package model\n",
        "\n",
        "public class Widget(val id: Int)\n",
        "\n",
        "public fun makeWidget(): Widget = Widget(1)\n",
    );
    let app_src = concat!(
        "package app\n",
        "\n",
        "import model.Widget\n",
        "import model.makeWidget as build\n",
        "import model.*\n",
        "import missing.Nope\n",
        "\n",
        "fun demo(): Int {\n",
        "    val w: Widget = build()\n",
        "    return w.id\n",
        "}\n",
    );
    let source_set = serde_json::json!({
        "koven": {
            "sourceSet": {
                "schema": "koven.lsp.source-set",
                "version": 1,
                "roots": ["src"],
                "sources": [
                    {"root": "src", "logicalPath": "model/types.ko", "uri": types_uri.as_str(), "text": types_src},
                    {"root": "src", "logicalPath": "app/app.ko", "uri": app_uri.as_str(), "text": app_src}
                ]
            }
        }
    });

    let (client, handle) = spawn_server();
    let init = initialize_server(&client, Some(source_set));
    let _ = receive_publications(&client, 2);
    assert!(
        init.capabilities.document_link_provider.is_some(),
        "server must advertise documentLinkProvider"
    );

    let links: Option<Vec<DocumentLink>> = serde_json::from_value(send_request_value(
        &client,
        2,
        DocumentLinkRequest::METHOD,
        serde_json::to_value(DocumentLinkParams {
            text_document: TextDocumentIdentifier::new(app_uri.clone()),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("documentLink params"),
    ))
    .expect("documentLink result");
    let links = links.expect("document links");
    assert_eq!(
        links.len(),
        3,
        "expected 3 resolved import links (excluding unresolved missing.Nope), got {links:?}"
    );

    let link_pairs: Vec<(&str, String)> = links
        .iter()
        .map(|l| {
            (
                slice_range(app_src, l.range),
                l.target
                    .as_ref()
                    .map(|u| u.as_str().to_owned())
                    .unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        link_pairs[0],
        ("model.Widget", format!("{}#L3", types_uri.as_str())),
        "Widget import should link to line 3 of types.ko"
    );
    assert_eq!(
        link_pairs[1],
        ("model.makeWidget", format!("{}#L5", types_uri.as_str())),
        "aliased makeWidget import should link to line 5 of types.ko"
    );
    assert_eq!(
        link_pairs[2],
        ("model.*", types_uri.as_str().to_owned()),
        "wildcard package import should link to types.ko"
    );

    shutdown_server(&client, handle);
}

/// SPEC-0392 §849: `Flip binary expression` 重构支持关系/可交换运算符翻转，并排除减法与字符串 `+` 拼接。
#[test]
fn flip_binary_expression_swaps_operands_and_respects_non_commutative_ops() {
    let text = concat!(
        "fun calc(x: Int, y: Int, s1: String, s2: String): Int {\n",
        "    val lt = x < y\n",
        "    val le = x <= y\n",
        "    val eq = x == y\n",
        "    val sum = x + y\n",
        "    val diff = x - y\n",
        "    val joined = s1 + s2\n",
        "    if (lt && le && eq) {\n",
        "        println(joined)\n",
        "    }\n",
        "    return sum + diff\n",
        "}\n",
    );
    let uri = test_uri("flip_binary.ko");
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client, None);
    let diag = open_doc(&client, &uri, text);
    assert!(diag.diagnostics.is_empty(), "got {:?}", diag.diagnostics);

    // 1. `x < y` -> `y > x`.
    let pos_lt = pos_of(text, "< y");
    let actions_lt = request_code_actions(&client, 2, &uri, pos_lt);
    let flip_lt = actions_lt
        .iter()
        .find(|a| a.title == "Flip binary expression")
        .expect("expected Flip binary expression for `<`");
    assert_eq!(flip_lt.kind, Some(CodeActionKind::REFACTOR_REWRITE));
    let edited_lt = apply_edits(
        text,
        &extract_edits_for(flip_lt.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        edited_lt.contains("val lt = y > x"),
        "unexpected edited_lt:\n{edited_lt}"
    );

    // 2. `x <= y` -> `y >= x`.
    let pos_le = pos_of(text, "<= y");
    let actions_le = request_code_actions(&client, 3, &uri, pos_le);
    let flip_le = actions_le
        .iter()
        .find(|a| a.title == "Flip binary expression")
        .expect("expected Flip binary expression for `<=`");
    let edited_le = apply_edits(
        text,
        &extract_edits_for(flip_le.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        edited_le.contains("val le = y >= x"),
        "unexpected edited_le:\n{edited_le}"
    );

    // 3. `x == y` -> `y == x`.
    let pos_eq = pos_of(text, "== y");
    let actions_eq = request_code_actions(&client, 4, &uri, pos_eq);
    let flip_eq = actions_eq
        .iter()
        .find(|a| a.title == "Flip binary expression")
        .expect("expected Flip binary expression for `==`");
    let edited_eq = apply_edits(
        text,
        &extract_edits_for(flip_eq.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        edited_eq.contains("val eq = y == x"),
        "unexpected edited_eq:\n{edited_eq}"
    );

    // 4. `x + y` (Int) -> `y + x`.
    let pos_add = pos_of(text, "+ y");
    let actions_add = request_code_actions(&client, 5, &uri, pos_add);
    let flip_add = actions_add
        .iter()
        .find(|a| a.title == "Flip binary expression")
        .expect("expected Flip binary expression for numeric `+`");
    let edited_add = apply_edits(
        text,
        &extract_edits_for(flip_add.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        edited_add.contains("val sum = y + x"),
        "unexpected edited_add:\n{edited_add}"
    );

    // 5. `x - y` (non-commutative) -> must NOT offer flip.
    let pos_sub = pos_of(text, "- y");
    let actions_sub = request_code_actions(&client, 6, &uri, pos_sub);
    assert!(
        actions_sub
            .iter()
            .all(|a| a.title != "Flip binary expression"),
        "subtraction must not offer flip: {actions_sub:?}"
    );

    // 6. `s1 + s2` (String concatenation, non-commutative) -> must NOT offer flip.
    let pos_str = pos_of(text, "+ s2");
    let actions_str = request_code_actions(&client, 7, &uri, pos_str);
    assert!(
        actions_str
            .iter()
            .all(|a| a.title != "Flip binary expression"),
        "string concatenation must not offer flip: {actions_str:?}"
    );

    shutdown_server(&client, handle);
}

/// SPEC-0392 §850: `Replace 'if' with 'when'` 重构支持 `if/else` 与 `if/else if/else` 阶梯并产出合法代码。
#[test]
fn replace_if_with_when_converts_if_else_and_else_if_ladders() {
    let text = concat!(
        "fun classify(x: Int, ready: Boolean): Int {\n",
        "    val sign = if (x > 0) {\n",
        "        1\n",
        "    } else if (x < 0) {\n",
        "        -1\n",
        "    } else {\n",
        "        0\n",
        "    }\n",
        "    val flag = if (ready) 10 else 20\n",
        "    return sign + flag\n",
        "}\n",
    );
    let uri = test_uri("if_to_when.ko");
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client, None);
    let diag = open_doc(&client, &uri, text);
    assert!(diag.diagnostics.is_empty(), "got {:?}", diag.diagnostics);

    // 1. Multi-branch `if / else if / else` ladder -> `when { ... }`.
    let pos_ladder = pos_of(text, "if (x > 0)");
    let actions_ladder = request_code_actions(&client, 2, &uri, pos_ladder);
    let replace_ladder = actions_ladder
        .iter()
        .find(|a| a.title == "Replace 'if' with 'when'")
        .expect("expected Replace 'if' with 'when' on else-if ladder");
    assert_eq!(replace_ladder.kind, Some(CodeActionKind::REFACTOR_REWRITE));
    let edited_ladder = apply_edits(
        text,
        &extract_edits_for(replace_ladder.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        edited_ladder.contains(concat!(
            "    val sign = when {\n",
            "        x > 0 -> {\n",
            "            1\n",
            "        }\n",
            "        x < 0 -> {\n",
            "            -1\n",
            "        }\n",
            "        else -> {\n",
            "            0\n",
            "        }\n",
            "    }\n",
        )),
        "unexpected edited_ladder:\n{edited_ladder}"
    );
    // Verify the rewritten document parses and typechecks with zero diagnostics.
    let uri_check1 = test_uri("if_to_when_check1.ko");
    let diag_check1 = open_doc(&client, &uri_check1, &edited_ladder);
    assert!(
        diag_check1.diagnostics.is_empty(),
        "rewritten ladder produced diagnostics: {:?}\n{}",
        diag_check1.diagnostics,
        edited_ladder
    );

    // 2. Simple expression `if (ready) 10 else 20` -> `when { ... }`.
    let pos_inline = pos_of(text, "if (ready)");
    let actions_inline = request_code_actions(&client, 3, &uri, pos_inline);
    let replace_inline = actions_inline
        .iter()
        .find(|a| a.title == "Replace 'if' with 'when'")
        .expect("expected Replace 'if' with 'when' on inline if/else");
    let edited_inline = apply_edits(
        text,
        &extract_edits_for(replace_inline.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        edited_inline.contains("val flag = when {\n        ready -> 10\n        else -> 20\n    }"),
        "unexpected edited_inline:\n{edited_inline}"
    );
    let uri_check2 = test_uri("if_to_when_check2.ko");
    let diag_check2 = open_doc(&client, &uri_check2, &edited_inline);
    assert!(
        diag_check2.diagnostics.is_empty(),
        "rewritten inline if produced diagnostics: {:?}\n{}",
        diag_check2.diagnostics,
        edited_inline
    );

    shutdown_server(&client, handle);
}
