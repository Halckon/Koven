//! SPEC-0392 §851–§853 端到端 LSP 集成测试：
//! - §851 `textDocument/codeLens` 跨文件引用计数与接口实现计数透镜
//! - §852 `Remove explicit type annotation` 重构（安全移除冗余显式类型标注，保留上转型/可空/窄宽字面量/null 标注）
//! - §853 `textDocument/linkedEditingRange` 同文件符号同步编辑区间（排除存在跨文件引用的符号）

use super::*;
use lsp_types::{
    ClientCapabilities, CodeActionClientCapabilities, CodeActionContext, CodeActionKind,
    CodeActionLiteralSupport, CodeActionOrCommand, CodeActionParams, CodeActionResponse,
    CodeActionTriggerKind, CodeLens, CodeLensParams, LinkedEditingRangeParams, LinkedEditingRanges,
    Range, TextDocumentClientCapabilities, TextDocumentIdentifier, TextDocumentPositionParams,
    TextEdit, Uri, WorkspaceEdit,
    request::{CodeActionRequest, CodeLensRequest, LinkedEditingRange},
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
    format!("file:///batch851/{name}").parse().expect("uri")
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

/// SPEC-0392 §851: `textDocument/codeLens` 为顶层声明提供跨文件引用计数与接口实现计数。
#[test]
fn code_lens_reports_cross_file_references_and_interface_implementations() {
    let api_uri = test_uri("api.ko");
    let impls_uri = test_uri("impls.ko");
    let app_uri = test_uri("app.ko");
    let api_src = concat!(
        "package demo\n",
        "\n",
        "public interface Runner {\n",
        "    fun run(): Int\n",
        "}\n",
        "\n",
        "public fun helper(x: Int): Int = x + 1\n",
        "\n",
        "public fun unused(): Int = 0\n",
    );
    let impls_src = concat!(
        "package demo\n",
        "\n",
        "class FastRunner : Runner {\n",
        "    override fun run(): Int = helper(1)\n",
        "}\n",
        "\n",
        "class SlowRunner : Runner {\n",
        "    override fun run(): Int = helper(2)\n",
        "}\n",
    );
    let app_src = concat!(
        "package demo\n",
        "\n",
        "fun main(): Int {\n",
        "    val r = FastRunner()\n",
        "    return r.run() + helper(3)\n",
        "}\n",
    );
    let source_set = serde_json::json!({
        "koven": {
            "sourceSet": {
                "schema": "koven.lsp.source-set",
                "version": 1,
                "roots": ["src"],
                "sources": [
                    {"root": "src", "logicalPath": "demo/api.ko", "uri": api_uri.as_str(), "text": api_src},
                    {"root": "src", "logicalPath": "demo/impls.ko", "uri": impls_uri.as_str(), "text": impls_src},
                    {"root": "src", "logicalPath": "demo/app.ko", "uri": app_uri.as_str(), "text": app_src}
                ]
            }
        }
    });

    let (client, handle) = spawn_server();
    let init = initialize_server(&client, Some(source_set));
    let _ = receive_publications(&client, 3);
    assert!(
        init.capabilities.code_lens_provider.is_some(),
        "server must advertise codeLensProvider"
    );

    let lenses: Option<Vec<CodeLens>> = serde_json::from_value(send_request_value(
        &client,
        2,
        CodeLensRequest::METHOD,
        serde_json::to_value(CodeLensParams {
            text_document: TextDocumentIdentifier::new(api_uri.clone()),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("codeLens params"),
    ))
    .expect("codeLens result");
    let lenses = lenses.expect("code lenses");

    let summary: Vec<(&str, String, String)> = lenses
        .iter()
        .map(|lens| {
            let cmd = lens.command.as_ref().expect("lens command");
            (
                slice_range(api_src, lens.range),
                cmd.title.clone(),
                cmd.command.clone(),
            )
        })
        .collect();

    assert!(
        summary.contains(&(
            "Runner",
            "2 references".to_owned(),
            "koven.showReferences".to_owned(),
        )),
        "expected Runner 2 references lens, got {summary:?}"
    );
    assert!(
        summary.contains(&(
            "Runner",
            "2 implementations".to_owned(),
            "koven.showImplementations".to_owned(),
        )),
        "expected Runner 2 implementations lens, got {summary:?}"
    );
    assert!(
        summary.contains(&(
            "helper",
            "3 references".to_owned(),
            "koven.showReferences".to_owned(),
        )),
        "expected helper 3 references lens, got {summary:?}"
    );
    assert!(
        summary.contains(&(
            "unused",
            "0 references".to_owned(),
            "koven.showReferences".to_owned(),
        )),
        "expected unused 0 references lens, got {summary:?}"
    );

    shutdown_server(&client, handle);
}

/// SPEC-0392 §852: `Remove explicit type annotation` 仅对类型等价且无歧义初始化器提供移除重构。
#[test]
fn remove_explicit_type_annotation_removes_redundant_and_keeps_needed_types() {
    let text = concat!(
        "class Dog(val age: Int)\n",
        "fun demo(): Int {\n",
        "    val msg: String = \"hello\"\n",
        "    var count: Int = 42\n",
        "    val dog: Dog = Dog(3)\n",
        "    val cb: (Int) -> Int = { x -> x + 1 }\n",
        "    val maybe: Int? = 1\n",
        "    val wide: Long = 1\n",
        "    val empty: String? = null\n",
        "    if (empty == null && maybe != null && wide > 0) {\n",
        "        println(msg)\n",
        "    }\n",
        "    return count + dog.age + cb(1)\n",
        "}\n",
    );
    let uri = test_uri("remove_type.ko");
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client, None);
    let diag = open_doc(&client, &uri, text);
    assert!(diag.diagnostics.is_empty(), "got {:?}", diag.diagnostics);

    // Safe removals: `msg: String = "hello"`, `count: Int = 42`, `dog: Dog = Dog(3)`.
    for (req_id, needle, expected_line) in [
        (2, "msg: String", "    val msg = \"hello\""),
        (3, "count: Int", "    var count = 42"),
        (4, "dog: Dog", "    val dog = Dog(3)"),
    ] {
        let pos = pos_of(text, needle);
        let actions = request_code_actions(&client, req_id, &uri, pos);
        let remove = actions
            .iter()
            .find(|a| a.title == "Remove explicit type annotation")
            .unwrap_or_else(|| panic!("expected removal action for `{needle}`, got {actions:?}"));
        assert_eq!(remove.kind, Some(CodeActionKind::REFACTOR_REWRITE));
        let edited = apply_edits(
            text,
            &extract_edits_for(remove.edit.as_ref().unwrap(), &uri),
        );
        assert!(
            edited.contains(expected_line),
            "expected `{expected_line}` in:\n{edited}"
        );
        let check_uri = test_uri(&format!("remove_type_check_{req_id}.ko"));
        let check_diag = open_doc(&client, &check_uri, &edited);
        assert!(
            check_diag.diagnostics.is_empty(),
            "edited code for `{needle}` had diagnostics: {:?}",
            check_diag.diagnostics
        );
    }

    // Must NOT offer removal when annotation changes or is required for inferred type.
    for (req_id, needle) in [
        (5, "cb: (Int) -> Int"),
        (6, "maybe: Int?"),
        (7, "wide: Long"),
        (8, "empty: String?"),
    ] {
        let pos = pos_of(text, needle);
        let actions = request_code_actions(&client, req_id, &uri, pos);
        assert!(
            actions
                .iter()
                .all(|a| a.title != "Remove explicit type annotation"),
            "must not offer type removal for `{needle}`, got {actions:?}"
        );
    }

    shutdown_server(&client, handle);
}

/// SPEC-0392 §853: `textDocument/linkedEditingRange` 同步同文件局部绑定与参数，排除跨文件引用符号。
#[test]
fn linked_editing_range_links_same_file_locals_and_skips_cross_file_symbols() {
    let lib_uri = test_uri("lib.ko");
    let main_uri = test_uri("main.ko");
    let lib_src = concat!(
        "package demo\n",
        "\n",
        "public fun shared(value: Int): Int {\n",
        "    val total = value + 1\n",
        "    return total + value\n",
        "}\n",
    );
    let main_src = concat!("package demo\n", "\n", "fun main(): Int = shared(10)\n",);
    let source_set = serde_json::json!({
        "koven": {
            "sourceSet": {
                "schema": "koven.lsp.source-set",
                "version": 1,
                "roots": ["src"],
                "sources": [
                    {"root": "src", "logicalPath": "demo/lib.ko", "uri": lib_uri.as_str(), "text": lib_src},
                    {"root": "src", "logicalPath": "demo/main.ko", "uri": main_uri.as_str(), "text": main_src}
                ]
            }
        }
    });

    let (client, handle) = spawn_server();
    let init = initialize_server(&client, Some(source_set));
    let _ = receive_publications(&client, 2);
    assert!(
        init.capabilities.linked_editing_range_provider.is_some(),
        "server must advertise linkedEditingRangeProvider"
    );

    // 1. Local variable `total` -> 2 linked ranges.
    let total_pos = pos_of(lib_src, "total + value");
    let total_res: Option<LinkedEditingRanges> = serde_json::from_value(send_request_value(
        &client,
        2,
        LinkedEditingRange::METHOD,
        serde_json::to_value(LinkedEditingRangeParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(lib_uri.clone()),
                position: total_pos,
            },
            work_done_progress_params: Default::default(),
        })
        .expect("linkedEditingRange params"),
    ))
    .expect("linkedEditingRange result");
    let total_res = total_res.expect("linked ranges for total");
    assert_eq!(total_res.ranges.len(), 2, "got {:?}", total_res.ranges);
    assert!(
        total_res
            .ranges
            .iter()
            .all(|r| slice_range(lib_src, *r) == "total")
    );
    assert!(total_res.word_pattern.is_some());

    // 2. Parameter `value` -> 3 linked ranges (declaration + 2 uses).
    let value_pos = pos_of(lib_src, "value: Int");
    let value_res: Option<LinkedEditingRanges> = serde_json::from_value(send_request_value(
        &client,
        3,
        LinkedEditingRange::METHOD,
        serde_json::to_value(LinkedEditingRangeParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(lib_uri.clone()),
                position: value_pos,
            },
            work_done_progress_params: Default::default(),
        })
        .expect("linkedEditingRange params"),
    ))
    .expect("linkedEditingRange result");
    let value_res = value_res.expect("linked ranges for value");
    assert_eq!(value_res.ranges.len(), 3, "got {:?}", value_res.ranges);
    assert!(
        value_res
            .ranges
            .iter()
            .all(|r| slice_range(lib_src, *r) == "value")
    );

    // 3. Cross-file symbol `shared` -> must return None (cannot safely linked-edit across files).
    let shared_pos = pos_of(lib_src, "shared(value");
    let shared_res: Option<LinkedEditingRanges> = serde_json::from_value(send_request_value(
        &client,
        4,
        LinkedEditingRange::METHOD,
        serde_json::to_value(LinkedEditingRangeParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(lib_uri.clone()),
                position: shared_pos,
            },
            work_done_progress_params: Default::default(),
        })
        .expect("linkedEditingRange params"),
    ))
    .expect("linkedEditingRange result");
    assert!(
        shared_res.is_none(),
        "cross-file referenced symbol must not return linked editing ranges, got {shared_res:?}"
    );

    shutdown_server(&client, handle);
}
