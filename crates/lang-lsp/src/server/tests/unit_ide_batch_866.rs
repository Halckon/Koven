//! SPEC-0392 §866–§868 端到端 LSP 集成测试：
//! - §866 `textDocument/onTypeFormatting`（输入 `}` 格式化闭合函数、输入 `;` 格式化当前语句、语法错返回 null）
//! - §867 `Add names to call arguments`（`refactor.rewrite`：为多参调用位置实参补全形参名，兼容 `&inout` 并跳过全具名与单参调用）
//! - §868 `L0037`（实参模式与命名顺序反转修正）与 `L0076`（删除非法声明修饰符）语法 QuickFix

use super::*;
use lsp_types::{
    ClientCapabilities, CodeActionClientCapabilities, CodeActionContext, CodeActionKind,
    CodeActionLiteralSupport, CodeActionOrCommand, CodeActionParams, CodeActionResponse,
    CodeActionTriggerKind, DidChangeTextDocumentParams, DocumentOnTypeFormattingParams,
    FormattingOptions, NumberOrString, Range, TextDocumentClientCapabilities,
    TextDocumentContentChangeEvent, TextDocumentIdentifier, TextDocumentPositionParams, TextEdit,
    Uri, VersionedTextDocumentIdentifier, WorkspaceEdit,
    notification::DidChangeTextDocument,
    request::{CodeActionRequest, OnTypeFormatting},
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
    format!("file:///batch866/{name}").parse().expect("uri")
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

/// SPEC-0392 §866: `textDocument/onTypeFormatting` formats only the closed function on `}` or the
/// terminated statement on `;`, leaving surrounding code untouched and returning null on syntax errors.
#[test]
fn on_type_formatting_formats_closed_function_or_terminated_statement_and_skips_broken_files() {
    let (client, handle) = spawn_server();
    let init = initialize_server(&client);
    let opts = init
        .capabilities
        .document_on_type_formatting_provider
        .expect("server must advertise documentOnTypeFormattingProvider");
    assert_eq!(opts.first_trigger_character, "}");
    assert!(
        opts.more_trigger_character
            .as_ref()
            .is_some_and(|chars| chars.iter().any(|c| c == ";")),
        "expected `;` in more_trigger_character: {:?}",
        opts.more_trigger_character
    );

    let request_on_type =
        |id: i32, uri: &Uri, position: Position, ch: &str| -> Option<Vec<TextEdit>> {
            let params = DocumentOnTypeFormattingParams {
                text_document_position: TextDocumentPositionParams::new(
                    TextDocumentIdentifier::new(uri.clone()),
                    position,
                ),
                ch: ch.to_owned(),
                options: FormattingOptions {
                    tab_size: 4,
                    insert_spaces: true,
                    ..FormattingOptions::default()
                },
            };
            serde_json::from_value(send_request_value(
                &client,
                id,
                OnTypeFormatting::METHOD,
                serde_json::to_value(params).expect("onTypeFormatting params"),
            ))
            .expect("onTypeFormatting result")
        };

    // 1. Typing `}` at the end of `fun second` formats only `fun second`.
    let two_fn_src = concat!(
        "fun first(a:Int,b:Int):Int{return a+b}\n",
        "fun second(x:Int,y:Int):Int{return x*y}\n",
    );
    let uri1 = test_uri("on_type_brace.ko");
    let d1 = open_doc(&client, &uri1, two_fn_src);
    assert!(
        d1.diagnostics.is_empty(),
        "seed clean: {:?}",
        d1.diagnostics
    );

    let edits1 = request_on_type(2, &uri1, Position::new(1, 39), "}").expect("edits on }");
    assert!(!edits1.is_empty(), "expected non-empty edits on `}}`");
    let formatted1 = apply_edits(two_fn_src, &edits1);
    assert!(
        formatted1.starts_with("fun first(a:Int,b:Int):Int{return a+b}\n")
            && formatted1.contains("fun second(x: Int, y: Int): Int"),
        "expected only second function formatted on `}}`, got:\n{formatted1}"
    );
    let check1 = change_doc(&client, &uri1, 2, &formatted1);
    assert!(
        check1.diagnostics.is_empty(),
        "formatted1 must compile cleanly: {:?}",
        check1.diagnostics
    );

    // 2. Typing `;` at the end of the second statement formats only that statement.
    let stmts_src = concat!(
        "fun calc(): Int {\n",
        "    val   x=1+2\n",
        "    val   y=x+3;\n",
        "    return y\n",
        "}\n",
    );
    let uri2 = test_uri("on_type_semi.ko");
    let d2 = open_doc(&client, &uri2, stmts_src);
    assert!(
        d2.diagnostics.is_empty(),
        "seed clean: {:?}",
        d2.diagnostics
    );

    let edits2 = request_on_type(3, &uri2, Position::new(2, 16), ";").expect("edits on ;");
    assert!(!edits2.is_empty(), "expected non-empty edits on `;`");
    let formatted2 = apply_edits(stmts_src, &edits2);
    assert!(
        formatted2.contains("    val   x=1+2\n")
            && formatted2.contains("    val y = x+3")
            && !formatted2.contains("val   y=x+3"),
        "expected only second statement formatted on `;`, got:\n{formatted2}"
    );
    let check2 = change_doc(&client, &uri2, 2, &formatted2);
    assert!(
        check2.diagnostics.is_empty(),
        "formatted2 must compile cleanly: {:?}",
        check2.diagnostics
    );

    // 3. Broken syntax returns null.
    let broken_uri = test_uri("on_type_broken.ko");
    let _ = open_doc(&client, &broken_uri, "fun bad( {\n}\n");
    let broken_edits = request_on_type(4, &broken_uri, Position::new(1, 1), "}");
    assert!(
        broken_edits.is_none(),
        "broken syntax must return null, got: {broken_edits:?}"
    );

    shutdown_server(&client, handle);
}

/// SPEC-0392 §867: `Add names to call arguments` (`refactor.rewrite`) prepends parameter names to
/// positional arguments in multi-argument calls (including `&inout`), while skipping already-named
/// and single-argument calls.
#[test]
fn add_names_to_call_arguments_refactor_inserts_parameter_names_and_skips_already_named() {
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client);

    let src = concat!(
        "fun connect(host: String, port: Int, tls: Boolean): Int = port\n",
        "fun addTo(inout target: Int, delta: Int): Int = target + delta\n",
        "fun twice(n: Int): Int = n + n\n",
        "fun demo(): Int {\n",
        "    var total = 1\n",
        "    val p = connect(\"localhost\", 8080, tls = true)\n",
        "    val q = addTo(&total, 5)\n",
        "    val r = connect(host = \"api\", port = 443, tls = false)\n",
        "    val s = twice(3)\n",
        "    return p + q + r + s\n",
        "}\n",
    );
    let uri = test_uri("named_args_refactor.ko");
    let d = open_doc(&client, &uri, src);
    assert!(d.diagnostics.is_empty(), "seed clean: {:?}", d.diagnostics);

    // 1. Add names to positional arguments in `connect("localhost", 8080, tls = true)`.
    let a1 = request_code_actions(
        &client,
        2,
        &uri,
        pos_of(src, "8080, tls"),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let act1 = a1
        .iter()
        .find(|a| a.title == "Add names to call arguments")
        .unwrap_or_else(|| panic!("expected Add names to call arguments, got: {a1:?}"));
    assert_eq!(act1.kind, Some(CodeActionKind::REFACTOR_REWRITE));
    let after1 = apply_edits(src, &extract_edits_for(act1.edit.as_ref().unwrap(), &uri));
    assert!(
        after1.contains("val p = connect(host = \"localhost\", port = 8080, tls = true)\n"),
        "unexpected after1:\n{after1}"
    );
    let check1 = change_doc(&client, &uri, 2, &after1);
    assert!(
        check1.diagnostics.is_empty(),
        "after1 must compile cleanly: {:?}",
        check1.diagnostics
    );

    // 2. Add names to `addTo(&total, 5)` keeping `&` after `target = `.
    let a2 = request_code_actions(
        &client,
        3,
        &uri,
        pos_of(&after1, "&total, 5"),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let act2 = a2
        .iter()
        .find(|a| a.title == "Add names to call arguments")
        .unwrap_or_else(|| panic!("expected Add names to call arguments for addTo, got: {a2:?}"));
    let after2 = apply_edits(
        &after1,
        &extract_edits_for(act2.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        after2.contains("val q = addTo(target = &total, delta = 5)\n"),
        "unexpected after2:\n{after2}"
    );
    let check2 = change_doc(&client, &uri, 3, &after2);
    assert!(
        check2.diagnostics.is_empty(),
        "after2 must compile cleanly: {:?}",
        check2.diagnostics
    );

    // 3. Negative checks: already-named call and single-arg call must NOT offer the action.
    for (req_id, needle) in [(4, "port = 443"), (5, "twice(3)")] {
        let acts = request_code_actions(
            &client,
            req_id,
            &uri,
            pos_of(&after2, needle),
            Some(vec![CodeActionKind::REFACTOR_REWRITE]),
        );
        assert!(
            !acts
                .iter()
                .any(|a| a.title == "Add names to call arguments"),
            "must not offer Add names to call arguments at `{needle}`, got: {acts:?}"
        );
    }

    shutdown_server(&client, handle);
}

/// SPEC-0392 §868: Syntax QuickFixes for `L0037` (invalid argument mode ordering `&x = n` ->
/// `x = &n`) and `L0076` (removing invalid declaration modifiers like duplicate visibility or
/// top-level `override`).
#[test]
fn syntax_quickfixes_fix_argument_mode_ordering_and_invalid_declaration_modifiers_for_l0037_l0076()
{
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client);

    // 1. L0037: `bump(&x = n)` -> `bump(x = &n)`
    let order_src = concat!(
        "fun bump(inout x: Int): Int = x\n",
        "fun caller(): Int {\n",
        "    var n = 1\n",
        "    return bump(&x = n)\n",
        "}\n",
    );
    let uri1 = test_uri("arg_mode_order.ko");
    let d1 = open_doc(&client, &uri1, order_src);
    assert!(
        d1.diagnostics
            .iter()
            .any(|d| d.code == Some(NumberOrString::String("L0037".to_owned()))),
        "expected L0037, got: {:?}",
        d1.diagnostics
    );
    let a1 = request_code_actions(
        &client,
        2,
        &uri1,
        pos_of(order_src, "= n)"),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix1 = a1
        .iter()
        .find(|a| a.title == "Move '&' after argument name")
        .unwrap_or_else(|| panic!("expected L0037 quickfix, got: {a1:?}"));
    let fixed1 = apply_edits(
        order_src,
        &extract_edits_for(fix1.edit.as_ref().unwrap(), &uri1),
    );
    assert!(
        fixed1.contains("    return bump(x = &n)\n"),
        "expected fixed argument mode ordering, got:\n{fixed1}"
    );
    let check1 = change_doc(&client, &uri1, 2, &fixed1);
    assert!(
        check1.diagnostics.is_empty(),
        "L0037 fix must leave zero diagnostics: {:?}",
        check1.diagnostics
    );

    // 2. L0076 (duplicate visibility): `public private fun alpha(): Int = 1` -> `public fun alpha(): Int = 1`
    let vis_src = "public private fun alpha(): Int = 1\n";
    let uri2 = test_uri("dup_vis.ko");
    let d2 = open_doc(&client, &uri2, vis_src);
    assert!(
        d2.diagnostics
            .iter()
            .any(|d| d.code == Some(NumberOrString::String("L0076".to_owned()))),
        "expected L0076 for duplicate visibility, got: {:?}",
        d2.diagnostics
    );
    let a2 = request_code_actions(
        &client,
        3,
        &uri2,
        pos_of(vis_src, "private"),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix2 = a2
        .iter()
        .find(|a| a.title == "Remove invalid modifier 'private'")
        .unwrap_or_else(|| panic!("expected L0076 quickfix for private, got: {a2:?}"));
    let fixed2 = apply_edits(
        vis_src,
        &extract_edits_for(fix2.edit.as_ref().unwrap(), &uri2),
    );
    assert_eq!(fixed2, "public fun alpha(): Int = 1\n");
    let check2 = change_doc(&client, &uri2, 2, &fixed2);
    assert!(
        check2.diagnostics.is_empty(),
        "L0076 duplicate visibility fix must leave zero diagnostics: {:?}",
        check2.diagnostics
    );

    // 3. L0076 (top-level `override`): `override fun beta(): Int = 2` -> `fun beta(): Int = 2`
    let ov_src = "override fun beta(): Int = 2\n";
    let uri3 = test_uri("top_override.ko");
    let d3 = open_doc(&client, &uri3, ov_src);
    assert!(
        d3.diagnostics
            .iter()
            .any(|d| d.code == Some(NumberOrString::String("L0076".to_owned()))),
        "expected L0076 for top-level override, got: {:?}",
        d3.diagnostics
    );
    let a3 = request_code_actions(
        &client,
        4,
        &uri3,
        pos_of(ov_src, "override"),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix3 = a3
        .iter()
        .find(|a| a.title == "Remove invalid modifier 'override'")
        .unwrap_or_else(|| panic!("expected L0076 quickfix for override, got: {a3:?}"));
    let fixed3 = apply_edits(
        ov_src,
        &extract_edits_for(fix3.edit.as_ref().unwrap(), &uri3),
    );
    assert_eq!(fixed3, "fun beta(): Int = 2\n");
    let check3 = change_doc(&client, &uri3, 2, &fixed3);
    assert!(
        check3.diagnostics.is_empty(),
        "L0076 override fix must leave zero diagnostics: {:?}",
        check3.diagnostics
    );

    shutdown_server(&client, handle);
}
