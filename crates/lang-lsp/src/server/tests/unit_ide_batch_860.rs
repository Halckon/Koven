//! SPEC-0392 §860–§862 端到端 LSP 集成测试：
//! - §860 `textDocument/rangeFormatting`（仅格式化选定函数或语句范围，保留范围外源码且语法错时不破坏文档）
//! - §861 `Inline variable`（`refactor.inline`：保留运算优先级括号、支持相邻单次调用内联，拒绝 `var`/多次调用/遮蔽冲突）
//! - §862 `L0027`（删除不支持的参数默认值）与 `L0038`/`L0039`（删除重复实参/形参模式修饰符）语法 QuickFix

use super::*;
use lsp_types::{
    ClientCapabilities, CodeActionClientCapabilities, CodeActionContext, CodeActionKind,
    CodeActionLiteralSupport, CodeActionOrCommand, CodeActionParams, CodeActionResponse,
    CodeActionTriggerKind, DidChangeTextDocumentParams, DocumentRangeFormattingParams,
    FormattingOptions, NumberOrString, Range, TextDocumentClientCapabilities,
    TextDocumentContentChangeEvent, TextDocumentIdentifier, TextEdit, Uri,
    VersionedTextDocumentIdentifier, WorkspaceEdit,
    notification::DidChangeTextDocument,
    request::{CodeActionRequest, RangeFormatting},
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
    format!("file:///batch860/{name}").parse().expect("uri")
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

/// SPEC-0392 §860: `textDocument/rangeFormatting` formats only the requested function or
/// statement range while leaving surrounding unformatted code untouched, and returns null on
/// syntax errors.
#[test]
fn range_formatting_formats_only_selected_function_or_statement_and_skips_broken_files() {
    let (client, handle) = spawn_server();
    let init = initialize_server(&client);
    assert!(
        init.capabilities
            .document_range_formatting_provider
            .is_some(),
        "server must advertise documentRangeFormattingProvider"
    );

    let request_range_fmt = |id: i32, uri: &Uri, range: Range| -> Option<Vec<TextEdit>> {
        let params = DocumentRangeFormattingParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            range,
            options: FormattingOptions {
                tab_size: 4,
                insert_spaces: true,
                ..FormattingOptions::default()
            },
            work_done_progress_params: Default::default(),
        };
        serde_json::from_value(send_request_value(
            &client,
            id,
            RangeFormatting::METHOD,
            serde_json::to_value(params).expect("rangeFormatting params"),
        ))
        .expect("rangeFormatting result")
    };

    // 1. Format ONLY `fun second` in a two-function unformatted file.
    let two_fn_src = concat!(
        "fun first(a:Int,b:Int):Int{return a+b}\n",
        "fun second(x:Int,y:Int):Int{return x*y}\n",
    );
    let uri1 = test_uri("two_fns.ko");
    let d1 = open_doc(&client, &uri1, two_fn_src);
    assert!(
        d1.diagnostics.is_empty(),
        "seed clean: {:?}",
        d1.diagnostics
    );

    let edits1 = request_range_fmt(
        2,
        &uri1,
        Range::new(Position::new(1, 0), Position::new(1, 39)),
    )
    .expect("edits for second function");
    assert!(!edits1.is_empty(), "expected non-empty edits for second fn");
    let formatted1 = apply_edits(two_fn_src, &edits1);
    assert!(
        formatted1.starts_with("fun first(a:Int,b:Int):Int{return a+b}\n"),
        "first function outside selection must stay untouched:\n{formatted1}"
    );
    assert!(
        formatted1.contains("fun second(x: Int, y: Int): Int"),
        "second function inside selection must be formatted:\n{formatted1}"
    );
    let check1 = change_doc(&client, &uri1, 2, &formatted1);
    assert!(
        check1.diagnostics.is_empty(),
        "range-formatted doc must stay valid: {:?}",
        check1.diagnostics
    );

    // 2. Format ONLY the second statement inside a multi-statement function body.
    let stmts_src = concat!(
        "fun calc(): Int {\n",
        "    val   x=1+2\n",
        "    val   y=x+3\n",
        "    return y\n",
        "}\n",
    );
    let uri2 = test_uri("stmts.ko");
    let d2 = open_doc(&client, &uri2, stmts_src);
    assert!(
        d2.diagnostics.is_empty(),
        "seed clean: {:?}",
        d2.diagnostics
    );

    let edits2 = request_range_fmt(
        3,
        &uri2,
        Range::new(Position::new(2, 4), Position::new(2, 15)),
    )
    .expect("edits for second statement");
    assert!(!edits2.is_empty(), "expected edits for second statement");
    let formatted2 = apply_edits(stmts_src, &edits2);
    assert!(
        formatted2.contains("    val   x=1+2\n")
            && formatted2.contains("    val y = x+3\n")
            && !formatted2.contains("val   y=x+3"),
        "only selected statement should be formatted:\n{formatted2}"
    );
    let check2 = change_doc(&client, &uri2, 2, &formatted2);
    assert!(
        check2.diagnostics.is_empty(),
        "statement range-formatted doc must stay valid: {:?}",
        check2.diagnostics
    );

    // 3. Broken syntax returns null (no partial edits).
    let broken_uri = test_uri("broken.ko");
    let _ = open_doc(&client, &broken_uri, "fun bad( {\n");
    let broken_edits = request_range_fmt(
        4,
        &broken_uri,
        Range::new(Position::new(0, 0), Position::new(0, 10)),
    );
    assert!(
        broken_edits.is_none(),
        "broken syntax must return null, got: {broken_edits:?}"
    );

    shutdown_server(&client, handle);
}

/// SPEC-0392 §861: `Inline variable` (`refactor.inline`) replaces uses with safe parenthesization
/// and deletes the local `val` declaration, while refusing `var`, multi-use call initializers, and
/// shadowed dependencies.
#[test]
fn inline_local_variable_refactor_inlines_safe_vals_and_rejects_unsafe_cases() {
    let (client, handle) = spawn_server();
    let init = initialize_server(&client);
    let advertised_kinds = match init.capabilities.code_action_provider {
        Some(lsp_types::CodeActionProviderCapability::Options(opts)) => {
            opts.code_action_kinds.unwrap_or_default()
        }
        other => panic!("expected codeAction options, got {other:?}"),
    };
    assert!(
        advertised_kinds.contains(&CodeActionKind::REFACTOR_INLINE),
        "server must advertise refactor.inline: {advertised_kinds:?}"
    );

    let src = concat!(
        "fun compute(n: Int): Int = n + 1\n",
        "fun demo(a: Int, b: Int): Int {\n",
        "    val sum = a + b\n",
        "    val scaled = sum * 2\n",
        "    val direct = sum\n",
        "    val step = compute(direct)\n",
        "    val after = step + scaled\n",
        "    var mutableVal = 5\n",
        "    val dupCall = compute(a)\n",
        "    val both = dupCall + dupCall + mutableVal\n",
        "    return after + both\n",
        "}\n",
    );
    let uri = test_uri("inline_var.ko");
    let d = open_doc(&client, &uri, src);
    assert!(d.diagnostics.is_empty(), "seed clean: {:?}", d.diagnostics);

    // 1. Inline `sum` (pure binary expression used inside `*` and standalone `=`).
    let sum_pos = pos_of(src, "sum = a + b");
    let sum_actions = request_code_actions(
        &client,
        2,
        &uri,
        sum_pos,
        Some(vec![CodeActionKind::REFACTOR_INLINE]),
    );
    let inline_sum = sum_actions
        .iter()
        .find(|a| a.title == "Inline variable 'sum'")
        .unwrap_or_else(|| panic!("expected Inline variable 'sum', got: {sum_actions:?}"));
    assert_eq!(inline_sum.kind, Some(CodeActionKind::REFACTOR_INLINE));
    let after_sum = apply_edits(
        src,
        &extract_edits_for(inline_sum.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        !after_sum.contains("val sum =")
            && after_sum.contains("val scaled = (a + b) * 2\n")
            && after_sum.contains("val direct = a + b\n"),
        "unexpected inline sum result:\n{after_sum}"
    );
    let d_sum = change_doc(&client, &uri, 2, &after_sum);
    assert!(
        d_sum.diagnostics.is_empty(),
        "inlined sum must compile cleanly: {:?}",
        d_sum.diagnostics
    );

    // 2. Inline single-use immediately-following call `step` (triggered from use site!).
    let step_use_pos = pos_of(&after_sum, "step + scaled");
    let step_actions = request_code_actions(
        &client,
        3,
        &uri,
        step_use_pos,
        Some(vec![CodeActionKind::REFACTOR_INLINE]),
    );
    let inline_step = step_actions
        .iter()
        .find(|a| a.title == "Inline variable 'step'")
        .unwrap_or_else(|| panic!("expected Inline variable 'step', got: {step_actions:?}"));
    let after_step = apply_edits(
        &after_sum,
        &extract_edits_for(inline_step.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        !after_step.contains("val step =")
            && after_step.contains("val after = compute(direct) + scaled\n"),
        "unexpected inline step result:\n{after_step}"
    );
    let d_step = change_doc(&client, &uri, 3, &after_step);
    assert!(
        d_step.diagnostics.is_empty(),
        "inlined step must compile cleanly: {:?}",
        d_step.diagnostics
    );

    // 3. Negative checks: `var mutableVal` and multi-use call `dupCall` must NOT offer inline.
    for (req_id, needle) in [(4, "mutableVal = 5"), (5, "dupCall = compute")] {
        let pos = pos_of(&after_step, needle);
        let actions = request_code_actions(
            &client,
            req_id,
            &uri,
            pos,
            Some(vec![CodeActionKind::REFACTOR_INLINE]),
        );
        assert!(
            actions.is_empty(),
            "must not offer inline at `{needle}`, got: {actions:?}"
        );
    }

    shutdown_server(&client, handle);
}

/// SPEC-0392 §862: Syntax QuickFixes for `L0027` (unsupported parameter default), `L0039`
/// (duplicate parameter mode), and `L0038` (duplicate argument mode).
#[test]
fn syntax_quickfixes_remove_parameter_default_and_duplicate_modes_for_l0027_l0038_l0039() {
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client);

    // 1. L0027: `fun greet(x: Int = 42): Int = x` -> `fun greet(x: Int): Int = x`
    let default_src = "fun greet(x: Int = 42): Int = x\n";
    let uri1 = test_uri("param_default.ko");
    let d1 = open_doc(&client, &uri1, default_src);
    assert!(
        d1.diagnostics
            .iter()
            .any(|d| d.code == Some(NumberOrString::String("L0027".to_owned()))),
        "expected L0027, got: {:?}",
        d1.diagnostics
    );
    let a1 = request_code_actions(
        &client,
        2,
        &uri1,
        pos_of(default_src, "= 42"),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix1 = a1
        .iter()
        .find(|a| a.title == "Remove unsupported parameter default")
        .unwrap_or_else(|| panic!("expected L0027 quickfix, got: {a1:?}"));
    let fixed1 = apply_edits(
        default_src,
        &extract_edits_for(fix1.edit.as_ref().unwrap(), &uri1),
    );
    assert_eq!(fixed1, "fun greet(x: Int): Int = x\n");
    let check1 = change_doc(&client, &uri1, 2, &fixed1);
    assert!(
        check1.diagnostics.is_empty(),
        "L0027 fix must leave zero diagnostics: {:?}",
        check1.diagnostics
    );

    // 2. L0039: `fun take(own own x: Int): Int = x` -> `fun take(own x: Int): Int = x`
    let param_mode_src = "fun take(own own x: Int): Int = x\n";
    let uri2 = test_uri("dup_param_mode.ko");
    let d2 = open_doc(&client, &uri2, param_mode_src);
    assert!(
        d2.diagnostics
            .iter()
            .any(|d| d.code == Some(NumberOrString::String("L0039".to_owned()))),
        "expected L0039, got: {:?}",
        d2.diagnostics
    );
    let a2 = request_code_actions(
        &client,
        3,
        &uri2,
        pos_of(param_mode_src, "own x"),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix2 = a2
        .iter()
        .find(|a| a.title == "Remove duplicate parameter mode")
        .unwrap_or_else(|| panic!("expected L0039 quickfix, got: {a2:?}"));
    let fixed2 = apply_edits(
        param_mode_src,
        &extract_edits_for(fix2.edit.as_ref().unwrap(), &uri2),
    );
    assert_eq!(fixed2, "fun take(own x: Int): Int = x\n");
    let check2 = change_doc(&client, &uri2, 2, &fixed2);
    assert!(
        check2.diagnostics.is_empty(),
        "L0039 fix must leave zero diagnostics: {:?}",
        check2.diagnostics
    );

    // 3. L0038: `bump(& &n)` -> `bump(&n)`
    let arg_mode_src = concat!(
        "fun bump(inout x: Int): Int = x\n",
        "fun caller(): Int {\n",
        "    var n = 1\n",
        "    return bump(& &n)\n",
        "}\n",
    );
    let uri3 = test_uri("dup_arg_mode.ko");
    let d3 = open_doc(&client, &uri3, arg_mode_src);
    assert!(
        d3.diagnostics
            .iter()
            .any(|d| d.code == Some(NumberOrString::String("L0038".to_owned()))),
        "expected L0038, got: {:?}",
        d3.diagnostics
    );
    let a3 = request_code_actions(
        &client,
        4,
        &uri3,
        pos_of(arg_mode_src, "&n)"),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix3 = a3
        .iter()
        .find(|a| a.title == "Remove duplicate argument mode")
        .unwrap_or_else(|| panic!("expected L0038 quickfix, got: {a3:?}"));
    let fixed3 = apply_edits(
        arg_mode_src,
        &extract_edits_for(fix3.edit.as_ref().unwrap(), &uri3),
    );
    assert!(
        fixed3.contains("    return bump(&n)\n"),
        "expected duplicate argument mode removed, got:\n{fixed3}"
    );
    let check3 = change_doc(&client, &uri3, 2, &fixed3);
    assert!(
        check3.diagnostics.is_empty(),
        "L0038 fix must leave zero diagnostics: {:?}",
        check3.diagnostics
    );

    shutdown_server(&client, handle);
}
