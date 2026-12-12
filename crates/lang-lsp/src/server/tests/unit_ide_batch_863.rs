//! SPEC-0392 §863–§865 端到端 LSP 集成测试：
//! - §863 `Extract local variable`（`refactor.extract`：为选中表达式提取非冲突局部变量，拒绝空选区/裸标识符/完整声明右值）
//! - §864 `textDocument/inlayHint` 参数名提示（`InlayHintKind::PARAMETER`：多参函数/方法/构造调用，跳过命名实参、同名实参与单参调用）
//! - §865 `L0051`/`L0052` 错位 `package`/`import` 指令语法 QuickFix（移至文件头或删除重复包声明）

use super::*;
use lsp_types::{
    ClientCapabilities, CodeActionClientCapabilities, CodeActionContext, CodeActionKind,
    CodeActionLiteralSupport, CodeActionOrCommand, CodeActionParams, CodeActionResponse,
    CodeActionTriggerKind, DidChangeTextDocumentParams, InlayHint, InlayHintKind, InlayHintLabel,
    InlayHintParams, NumberOrString, Range, TextDocumentClientCapabilities,
    TextDocumentContentChangeEvent, TextDocumentIdentifier, TextEdit, Uri,
    VersionedTextDocumentIdentifier, WorkspaceEdit,
    notification::DidChangeTextDocument,
    request::{CodeActionRequest, InlayHintRequest},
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
    format!("file:///batch863/{name}").parse().expect("uri")
}

fn initialize_server(
    client: &Connection,
    initialization_options: Option<serde_json::Value>,
) -> InitializeResult {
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
        initialization_options,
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

fn receive_publications(client: &Connection, count: usize) -> Vec<PublishDiagnosticsParams> {
    (0..count).map(|_| receive_diagnostics(client)).collect()
}

fn range_of(text: &str, needle: &str) -> Range {
    let idx = text
        .find(needle)
        .unwrap_or_else(|| panic!("missing needle `{needle}` in:\n{text}"));
    Range::new(
        offset_to_pos(text, idx),
        offset_to_pos(text, idx + needle.len()),
    )
}

fn pos_of(text: &str, needle: &str) -> Position {
    let idx = text
        .find(needle)
        .unwrap_or_else(|| panic!("missing needle `{needle}` in:\n{text}"));
    offset_to_pos(text, idx)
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

fn request_code_actions_range(
    client: &Connection,
    id: i32,
    uri: &Uri,
    range: Range,
    only: Option<Vec<CodeActionKind>>,
) -> Vec<lsp_types::CodeAction> {
    let params = CodeActionParams {
        text_document: TextDocumentIdentifier::new(uri.clone()),
        range,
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

fn hint_label(hint: &InlayHint) -> &str {
    match &hint.label {
        InlayHintLabel::String(s) => s.as_str(),
        InlayHintLabel::LabelParts(_) => panic!("expected string inlay hint label"),
    }
}

/// SPEC-0392 §863: `Extract local variable` (`refactor.extract`) extracts a selected expression
/// into a non-colliding `val` above the enclosing statement, while rejecting empty ranges, bare
/// identifiers, and full `val` initializers.
#[test]
fn extract_local_variable_refactor_extracts_selected_expression_and_skips_invalid_ranges() {
    let (client, handle) = spawn_server();
    let init = initialize_server(&client, None);
    let advertised_kinds = match init.capabilities.code_action_provider {
        Some(lsp_types::CodeActionProviderCapability::Options(opts)) => {
            opts.code_action_kinds.unwrap_or_default()
        }
        other => panic!("expected codeAction options, got {other:?}"),
    };
    assert!(
        advertised_kinds.contains(&CodeActionKind::REFACTOR_EXTRACT),
        "server must advertise refactor.extract: {advertised_kinds:?}"
    );

    let src = concat!(
        "fun compute(a: Int, b: Int): Int {\n",
        "    val extracted = 1\n",
        "    val total = (a + b) * 2 + extracted\n",
        "    return total\n",
        "}\n",
        "fun calc(x: Int): Int {\n",
        "    val whole = x + 10\n",
        "    return x * 3 + whole\n",
        "}\n",
    );
    let uri = test_uri("extract_var.ko");
    let d = open_doc(&client, &uri, src);
    assert!(d.diagnostics.is_empty(), "seed clean: {:?}", d.diagnostics);

    // 1. Extract `a + b` where `extracted` already exists in scope -> picks `extracted1`.
    let actions1 = request_code_actions_range(
        &client,
        2,
        &uri,
        range_of(src, "a + b"),
        Some(vec![CodeActionKind::REFACTOR_EXTRACT]),
    );
    let extract1 = actions1
        .iter()
        .find(|a| a.title == "Extract local variable")
        .unwrap_or_else(|| panic!("expected Extract local variable, got: {actions1:?}"));
    assert_eq!(extract1.kind, Some(CodeActionKind::REFACTOR_EXTRACT));
    let after1 = apply_edits(
        src,
        &extract_edits_for(extract1.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        after1
            .contains("    val extracted1 = a + b\n    val total = (extracted1) * 2 + extracted\n"),
        "unexpected extract1 result:\n{after1}"
    );
    let check1 = change_doc(&client, &uri, 2, &after1);
    assert!(
        check1.diagnostics.is_empty(),
        "extracted1 doc must compile cleanly: {:?}",
        check1.diagnostics
    );

    // 2. Extract `x * 3` in `calc` where `extracted` is free -> picks `extracted`.
    let actions2 = request_code_actions_range(
        &client,
        3,
        &uri,
        range_of(&after1, "x * 3"),
        Some(vec![CodeActionKind::REFACTOR_EXTRACT]),
    );
    let extract2 = actions2
        .iter()
        .find(|a| a.title == "Extract local variable")
        .unwrap_or_else(|| panic!("expected Extract local variable in calc, got: {actions2:?}"));
    let after2 = apply_edits(
        &after1,
        &extract_edits_for(extract2.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        after2.contains("    val extracted = x * 3\n    return extracted + whole\n"),
        "unexpected extract2 result:\n{after2}"
    );
    let check2 = change_doc(&client, &uri, 3, &after2);
    assert!(
        check2.diagnostics.is_empty(),
        "extracted2 doc must compile cleanly: {:?}",
        check2.diagnostics
    );

    // 3. Negative checks: collapsed cursor, bare identifier, and entire `val` initializer RHS.
    let collapsed = pos_of(&after2, "extracted + whole");
    for (req_id, neg_range, label) in [
        (4, Range::new(collapsed, collapsed), "collapsed cursor"),
        (5, range_of(&after2, "total\n"), "bare identifier"),
        (6, range_of(&after2, "x + 10"), "full val initializer"),
    ] {
        let neg_actions = request_code_actions_range(
            &client,
            req_id,
            &uri,
            neg_range,
            Some(vec![CodeActionKind::REFACTOR_EXTRACT]),
        );
        assert!(
            neg_actions.is_empty(),
            "must not offer extract for {label}, got: {neg_actions:?}"
        );
    }

    shutdown_server(&client, handle);
}

/// SPEC-0392 §864: `textDocument/inlayHint` emits `InlayHintKind::PARAMETER` hints for
/// multi-argument function, constructor, and method calls while skipping named arguments,
/// matching identifiers, and single-argument calls.
#[test]
fn inlay_hints_emit_parameter_names_for_multi_arg_calls_and_skip_named_or_matching_args() {
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client, None);

    let src = concat!(
        "fun rect(width: Int, height: Int, filled: Boolean): Int = width + height\n",
        "fun twice(n: Int): Int = n + n\n",
        "class Box(val x: Int, val y: Int) {\n",
        "    fun shift(dx: Int, dy: Int): Int = x + dx + y + dy\n",
        "}\n",
        "fun demo(width: Int): Int {\n",
        "    val a = rect(width, 20, filled = true)\n",
        "    val b = Box(10, 20)\n",
        "    val c = b.shift(3, 4)\n",
        "    val d = twice(5)\n",
        "    return a + c + d\n",
        "}\n",
    );
    let uri = test_uri("param_hints.ko");
    let d = open_doc(&client, &uri, src);
    assert!(d.diagnostics.is_empty(), "seed clean: {:?}", d.diagnostics);

    let val = send_request_value(
        &client,
        2,
        InlayHintRequest::METHOD,
        serde_json::to_value(InlayHintParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            range: Range::new(Position::new(0, 0), Position::new(12, 0)),
            work_done_progress_params: Default::default(),
        })
        .expect("inlayHint params"),
    );
    let hints: Vec<InlayHint> = serde_json::from_value::<Option<Vec<InlayHint>>>(val)
        .expect("inlayHint resp")
        .unwrap_or_default();

    let param_hints: Vec<(&str, Position)> = hints
        .iter()
        .filter(|h| h.kind == Some(InlayHintKind::PARAMETER))
        .map(|h| (hint_label(h), h.position))
        .collect();
    let type_hints: Vec<&str> = hints
        .iter()
        .filter(|h| h.kind == Some(InlayHintKind::TYPE))
        .map(hint_label)
        .collect();

    assert_eq!(
        param_hints,
        vec![
            ("height:", pos_of(src, "20, filled")),
            ("x:", pos_of(src, "10, 20")),
            ("y:", pos_of(src, "20)")),
            ("dx:", pos_of(src, "3, 4")),
            ("dy:", pos_of(src, "4)")),
        ],
        "unexpected parameter inlay hints: {param_hints:?}"
    );
    assert!(
        type_hints.contains(&": Int") && type_hints.contains(&": Box"),
        "existing type inlay hints must remain intact: {type_hints:?}"
    );

    shutdown_server(&client, handle);
}

/// SPEC-0392 §865: Syntax QuickFixes for `L0051` (misplaced package directive: move to top or
/// remove duplicate) and `L0052` (misplaced import directive: move to file header).
#[test]
fn syntax_quickfixes_move_or_remove_misplaced_package_and_import_directives_for_l0051_l0052() {
    let (client, handle) = spawn_server();
    let lib_uri = test_uri("src/lib/helper.ko");
    let main_uri = test_uri("src/app/main.ko");
    let lib_src = "package lib\n\npublic fun value(): Int = 42\n";
    let main_src = concat!(
        "package app\n\n",
        "fun run(): Int = value()\n",
        "import lib.value\n",
    );

    let _ = initialize_server(
        &client,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "lib/helper.ko", "uri": lib_uri.as_str(), "text": lib_src},
                {"root": "src", "logicalPath": "app/main.ko", "uri": main_uri.as_str(), "text": main_src}
            ]
        }}})),
    );
    let init_diags = receive_publications(&client, 2);
    let main_diags = init_diags
        .iter()
        .find(|p| p.uri == main_uri)
        .expect("main diags");
    assert!(
        main_diags
            .diagnostics
            .iter()
            .any(|d| d.code == Some(NumberOrString::String("L0052".to_owned()))),
        "expected L0052 on main.ko, got: {:?}",
        main_diags.diagnostics
    );

    // 1. L0052: move misplaced `import lib.value` to file header.
    let imp_pos = pos_of(main_src, "import lib.value");
    let imp_actions = request_code_actions_range(
        &client,
        2,
        &main_uri,
        Range::new(imp_pos, imp_pos),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let move_imp = imp_actions
        .iter()
        .find(|a| a.title == "Move 'import' directive to file header")
        .unwrap_or_else(|| panic!("expected L0052 quickfix, got: {imp_actions:?}"));
    let fixed_main = apply_edits(
        main_src,
        &extract_edits_for(move_imp.edit.as_ref().unwrap(), &main_uri),
    );
    assert!(
        fixed_main.starts_with("package app\n\nimport lib.value\n")
            && fixed_main.contains("fun run(): Int = value()\n")
            && !fixed_main.ends_with("import lib.value\n"),
        "expected import moved to header, got:\n{fixed_main}"
    );
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: main_uri.clone(),
                language_id: "koven".to_owned(),
                version: 1,
                text: fixed_main,
            },
        })
        .expect("didOpen fixed main"),
    );
    let post_main = receive_publications(&client, 2);
    let post_main_diag = post_main
        .iter()
        .find(|p| p.uri == main_uri)
        .expect("post main diag");
    assert!(
        post_main_diag.diagnostics.is_empty(),
        "L0052 fix must leave zero diagnostics: {:?}",
        post_main_diag.diagnostics
    );

    shutdown_server(&client, handle);

    // 2. L0051 (no existing package): move `package demo` to top of standalone doc.
    let (client2, handle2) = spawn_server();
    let _ = initialize_server(&client2, None);

    let pkg_move_src = "fun hello(): Int = 1\npackage demo\n";
    let uri_move = test_uri("move_pkg.ko");
    let d_move = open_doc(&client2, &uri_move, pkg_move_src);
    assert!(
        d_move
            .diagnostics
            .iter()
            .any(|d| d.code == Some(NumberOrString::String("L0051".to_owned()))),
        "expected L0051, got: {:?}",
        d_move.diagnostics
    );
    let p_move = pos_of(pkg_move_src, "package demo");
    let a_move = request_code_actions_range(
        &client2,
        3,
        &uri_move,
        Range::new(p_move, p_move),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix_move = a_move
        .iter()
        .find(|a| a.title == "Move 'package' directive to top of file")
        .unwrap_or_else(|| panic!("expected L0051 move quickfix, got: {a_move:?}"));
    let fixed_move = apply_edits(
        pkg_move_src,
        &extract_edits_for(fix_move.edit.as_ref().unwrap(), &uri_move),
    );
    assert_eq!(fixed_move, "package demo\n\nfun hello(): Int = 1\n");
    let check_move = change_doc(&client2, &uri_move, 2, &fixed_move);
    assert!(
        check_move.diagnostics.is_empty(),
        "L0051 move fix must leave zero diagnostics: {:?}",
        check_move.diagnostics
    );

    // 3. L0051 (duplicate package): remove duplicate `package other`.
    let pkg_dup_src = "package demo\n\nfun hello(): Int = 1\npackage other\n";
    let uri_dup = test_uri("dup_pkg.ko");
    let d_dup = open_doc(&client2, &uri_dup, pkg_dup_src);
    assert!(
        d_dup
            .diagnostics
            .iter()
            .any(|d| d.code == Some(NumberOrString::String("L0051".to_owned()))),
        "expected L0051 for duplicate package, got: {:?}",
        d_dup.diagnostics
    );
    let p_dup = pos_of(pkg_dup_src, "package other");
    let a_dup = request_code_actions_range(
        &client2,
        4,
        &uri_dup,
        Range::new(p_dup, p_dup),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix_dup = a_dup
        .iter()
        .find(|a| a.title == "Remove duplicate 'package' directive")
        .unwrap_or_else(|| panic!("expected L0051 remove quickfix, got: {a_dup:?}"));
    let fixed_dup = apply_edits(
        pkg_dup_src,
        &extract_edits_for(fix_dup.edit.as_ref().unwrap(), &uri_dup),
    );
    assert_eq!(fixed_dup, "package demo\n\nfun hello(): Int = 1\n");
    let check_dup = change_doc(&client2, &uri_dup, 2, &fixed_dup);
    assert!(
        check_dup.diagnostics.is_empty(),
        "L0051 remove fix must leave zero diagnostics: {:?}",
        check_dup.diagnostics
    );

    shutdown_server(&client2, handle2);
}
