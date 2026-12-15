//! SPEC-0392 §920–§922 回归测试：
//! - §920: LSP 3.17 工作区 Pull Diagnostics（`workspace/diagnostic`，声明 `workspaceDiagnostics: true`，返回全工作区报告并基于 `previousResultIds` 精确区分 `Full` 与 `Unchanged`）
//! - §921: `this` / `super<Interface>` 关键字富悬停与同类型作用域文档高亮（不跨兄弟/嵌套类型串扰）
//! - §922: 语义保持重构 CodeAction（`Add explicit ': Unit' return type`、`Remove explicit ': Unit' return type`、`Convert 'while (true)' to 'loop'`、`Convert 'loop' to 'while (true)'`，含注释保护与表达式体拒绝，且应用编辑后零诊断）

use lsp_types::{
    CodeActionContext, CodeActionKind, CodeActionOrCommand, CodeActionParams,
    DiagnosticServerCapabilities, DocumentChanges, DocumentHighlight, DocumentHighlightParams,
    Hover, HoverContents, HoverParams, MarkupContent, PreviousResultId, Range,
    TextDocumentPositionParams, TextEdit, WorkspaceDiagnosticParams,
    WorkspaceDiagnosticReportResult, WorkspaceDocumentDiagnosticReport, WorkspaceEdit,
    request::{
        CodeActionRequest, DocumentHighlightRequest, HoverRequest, WorkspaceDiagnosticRequest,
    },
};

use super::*;

fn pos_in(src: &str, needle: &str, col_offset: u32) -> Position {
    let p = position_of(src, needle, 0);
    Position::new(p.line, p.character + col_offset)
}

fn initialize_returning_result(
    client: &Connection,
    options: Option<serde_json::Value>,
) -> InitializeResult {
    let mut params = serde_json::to_value(InitializeParams::default()).expect("params");
    params["capabilities"]["textDocument"]["codeAction"]["codeActionLiteralSupport"] = serde_json::json!({
        "codeActionKind": {
            "valueSet": ["quickfix", "refactor.rewrite", "source.organizeImports"]
        }
    });
    if let Some(options) = options {
        params["initializationOptions"] = options;
    }
    send_request(client, RequestId::from(1_i32), Initialize::METHOD, params);
    let resp = receive_response(client);
    let result: InitializeResult =
        serde_json::from_value(resp.response_result.expect("init result")).expect("typed init");
    send_notification(
        client,
        Initialized::METHOD,
        serde_json::to_value(InitializedParams {}).expect("initialized"),
    );
    result
}

fn apply_workspace_edit(src: &str, uri: &lsp_types::Uri, edit: &WorkspaceEdit) -> String {
    let mut edits: Vec<TextEdit> = Vec::new();
    if let Some(DocumentChanges::Operations(ops)) = &edit.document_changes {
        for op in ops {
            if let lsp_types::DocumentChangeOperation::Edit(tde) = op
                && &tde.text_document.uri == uri
            {
                for e in &tde.edits {
                    if let lsp_types::OneOf::Left(te) = e {
                        edits.push(te.clone());
                    }
                }
            }
        }
    } else if let Some(changes) = &edit.changes
        && let Some(list) = changes.get(uri)
    {
        edits.extend(list.iter().cloned());
    }
    edits.sort_by(|a, b| {
        (b.range.start.line, b.range.start.character)
            .cmp(&(a.range.start.line, a.range.start.character))
    });
    let mut out = src.to_owned();
    for te in edits {
        let start = lsp_pos_to_byte(&out, te.range.start);
        let end = lsp_pos_to_byte(&out, te.range.end);
        out.replace_range(start..end, &te.new_text);
    }
    out
}

fn lsp_pos_to_byte(src: &str, pos: Position) -> usize {
    let mut byte = 0usize;
    for (line, seg) in src.split_inclusive('\n').enumerate() {
        if line as u32 == pos.line {
            let mut utf16 = 0u32;
            for (idx, ch) in seg.char_indices() {
                if utf16 >= pos.character {
                    return byte + idx;
                }
                utf16 += ch.len_utf16() as u32;
            }
            return byte + seg.trim_end_matches(['\r', '\n']).len();
        }
        byte += seg.len();
    }
    src.len()
}

#[test]
fn spec_0392_920_workspace_pull_diagnostics_full_and_unchanged() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));

    let ok_uri: lsp_types::Uri = "file:///batch920_ws_diag/src/app/ok.ko"
        .parse()
        .expect("ok uri");
    let bad_uri: lsp_types::Uri = "file:///batch920_ws_diag/src/app/bad.ko"
        .parse()
        .expect("bad uri");

    let ok_src = "package app\npublic fun helper(): Int { return 42 }\n";
    let bad_src = "package app\nfun broken(): Int { return missingSymbol }\n";
    let fixed_src = "package app\nfun broken(): Int { return helper() }\n";

    let opts = serde_json::json!({"koven": {"sourceSet": {
        "schema": "koven.lsp.source-set",
        "version": 1,
        "roots": ["src"],
        "sources": [
            {"root": "src", "logicalPath": "app/ok.ko", "uri": ok_uri.as_str(), "text": ok_src},
            {"root": "src", "logicalPath": "app/bad.ko", "uri": bad_uri.as_str(), "text": bad_src}
        ]
    }}});
    let init = initialize_returning_result(&client, Some(opts));
    let ws_diag_enabled = match init.capabilities.diagnostic_provider {
        Some(DiagnosticServerCapabilities::Options(opts)) => opts.workspace_diagnostics,
        Some(DiagnosticServerCapabilities::RegistrationOptions(opts)) => {
            opts.diagnostic_options.workspace_diagnostics
        }
        None => false,
    };
    assert!(
        ws_diag_enabled,
        "server must advertise diagnosticProvider.workspaceDiagnostics = true"
    );
    let _ = receive_publications(&client, 2);

    // 1. Initial workspace/diagnostic pull with no previousResultIds -> both documents Full.
    send_request(
        &client,
        RequestId::from(10_i32),
        WorkspaceDiagnosticRequest::METHOD,
        serde_json::to_value(WorkspaceDiagnosticParams {
            identifier: None,
            previous_result_ids: Vec::new(),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("ws diag params"),
    );
    let resp1: WorkspaceDiagnosticReportResult = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("ws diag 1"),
    )
    .expect("parse ws diag 1");
    let WorkspaceDiagnosticReportResult::Report(report1) = resp1 else {
        panic!("expected full WorkspaceDiagnosticReport");
    };
    assert_eq!(report1.items.len(), 2, "expected 2 workspace doc reports");

    let mut prev_ids = Vec::new();
    let mut bad_initial_id = String::new();
    for item in &report1.items {
        match item {
            WorkspaceDocumentDiagnosticReport::Full(full) => {
                let rid = full
                    .full_document_diagnostic_report
                    .result_id
                    .clone()
                    .expect("expected result_id");
                if full.uri == ok_uri {
                    assert!(
                        full.full_document_diagnostic_report.items.is_empty(),
                        "ok.ko should have zero diagnostics"
                    );
                } else if full.uri == bad_uri {
                    assert!(
                        !full.full_document_diagnostic_report.items.is_empty(),
                        "bad.ko should report unresolved diagnostic"
                    );
                    bad_initial_id = rid.clone();
                } else {
                    panic!("unexpected uri: {:?}", full.uri);
                }
                prev_ids.push(PreviousResultId {
                    uri: full.uri.clone(),
                    value: rid,
                });
            }
            WorkspaceDocumentDiagnosticReport::Unchanged(u) => {
                panic!("initial pull must not return Unchanged: {u:?}");
            }
        }
    }

    // 2. Second pull with matching previousResultIds -> both documents Unchanged.
    send_request(
        &client,
        RequestId::from(11_i32),
        WorkspaceDiagnosticRequest::METHOD,
        serde_json::to_value(WorkspaceDiagnosticParams {
            identifier: None,
            previous_result_ids: prev_ids.clone(),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("ws diag params 2"),
    );
    let resp2: WorkspaceDiagnosticReportResult = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("ws diag 2"),
    )
    .expect("parse ws diag 2");
    let WorkspaceDiagnosticReportResult::Report(report2) = resp2 else {
        panic!("expected WorkspaceDiagnosticReport");
    };
    assert_eq!(report2.items.len(), 2);
    assert!(
        report2
            .items
            .iter()
            .all(|it| matches!(it, WorkspaceDocumentDiagnosticReport::Unchanged(_))),
        "unchanged workspace must return Unchanged for all docs: {:?}",
        report2.items
    );

    // 3. Fix bad.ko -> ok.ko remains Unchanged while bad.ko returns Full with 0 diagnostics & new id.
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(
                bad_uri.clone(),
                "koven".to_owned(),
                1,
                fixed_src.to_owned(),
            ),
        })
        .expect("didOpen"),
    );
    let _ = receive_publications(&client, 2);

    send_request(
        &client,
        RequestId::from(12_i32),
        WorkspaceDiagnosticRequest::METHOD,
        serde_json::to_value(WorkspaceDiagnosticParams {
            identifier: None,
            previous_result_ids: prev_ids,
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("ws diag params 3"),
    );
    let resp3: WorkspaceDiagnosticReportResult = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("ws diag 3"),
    )
    .expect("parse ws diag 3");
    let WorkspaceDiagnosticReportResult::Report(report3) = resp3 else {
        panic!("expected WorkspaceDiagnosticReport");
    };
    let mut saw_ok_unchanged = false;
    let mut saw_bad_full_clean = false;
    for item in report3.items {
        match item {
            WorkspaceDocumentDiagnosticReport::Unchanged(u) if u.uri == ok_uri => {
                saw_ok_unchanged = true;
            }
            WorkspaceDocumentDiagnosticReport::Full(f) if f.uri == bad_uri => {
                assert!(
                    f.full_document_diagnostic_report.items.is_empty(),
                    "fixed bad.ko must have zero diagnostics"
                );
                assert_ne!(
                    f.full_document_diagnostic_report.result_id.as_deref(),
                    Some(bad_initial_id.as_str()),
                    "fixed bad.ko must produce a new result_id"
                );
                saw_bad_full_clean = true;
            }
            other => panic!("unexpected workspace diagnostic item: {other:?}"),
        }
    }
    assert!(saw_ok_unchanged && saw_bad_full_clean);

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_921_this_and_super_hover_and_document_highlights() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let _ = initialize_returning_result(&client, None);

    let uri: lsp_types::Uri = "file:///batch921_this_super/main.ko".parse().expect("uri");
    let src = "\
/**
 * Base greeting contract.
 */
interface Greeter {
    fun greet(): Int {
        return 1
    }
}

/**
 * Holds an identity value.
 */
class Person(val id: Int) : Greeter {
    override fun greet(): Int {
        val a = this.id
        val b = super<Greeter>.greet()
        return a + b
    }

    fun same(): Int {
        return this.id
    }
}

class Other(val x: Int) {
    fun own(): Int {
        return this.x
    }
}
";
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(
                uri.clone(),
                "koven".to_owned(),
                1,
                src.to_owned(),
            ),
        })
        .expect("open"),
    );
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    let hover_at = |req_id: i32, needle: &str, col: u32| -> String {
        send_request(
            &client,
            RequestId::from(req_id),
            HoverRequest::METHOD,
            serde_json::to_value(HoverParams {
                text_document_position_params: TextDocumentPositionParams::new(
                    TextDocumentIdentifier::new(uri.clone()),
                    pos_in(src, needle, col),
                ),
                work_done_progress_params: Default::default(),
            })
            .expect("hover"),
        );
        let h: Option<Hover> = serde_json::from_value(
            receive_response(&client)
                .response_result
                .expect("hover result"),
        )
        .expect("parse hover");
        let HoverContents::Markup(MarkupContent { value, .. }) = h
            .unwrap_or_else(|| panic!("expected hover at `{needle}`"))
            .contents
        else {
            panic!("expected markdown hover");
        };
        value
    };

    // 1. Hover on `this` shows enclosing `class Person` header and KDoc.
    let this_md = hover_at(20, "this.id", 1);
    assert!(
        this_md.contains("class Person(val id: Int)")
            && this_md.contains("Holds an identity value."),
        "expected Person header & KDoc on `this` hover, got:\n{this_md}"
    );

    // 2. Hover on `super` in `super<Greeter>.greet()` shows `interface Greeter` header and KDoc.
    let super_md = hover_at(21, "super<Greeter>", 2);
    assert!(
        super_md.contains("interface Greeter") && super_md.contains("Base greeting contract."),
        "expected Greeter header & KDoc on `super` hover, got:\n{super_md}"
    );

    // 3. DocumentHighlight on `this` stays strictly scoped without leaking into sibling class `Other`.
    send_request(
        &client,
        RequestId::from(22_i32),
        DocumentHighlightRequest::METHOD,
        serde_json::to_value(DocumentHighlightParams {
            text_document_position_params: TextDocumentPositionParams::new(
                TextDocumentIdentifier::new(uri.clone()),
                pos_in(src, "this.id", 1),
            ),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("hl params"),
    );
    let hl_this: Option<Vec<DocumentHighlight>> = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("hl result"),
    )
    .expect("parse hl");
    let hl_this = hl_this.expect("expected highlights for `this`");
    assert!(!hl_this.is_empty());
    let other_this_line = pos_in(src, "this.x", 0).line;
    assert!(
        hl_this
            .iter()
            .all(|h| h.range.start.line != other_this_line),
        "`this` highlights must not leak into sibling class `Other`"
    );

    // 4. DocumentHighlight on `super` highlights `Person` + `super` inside Person (2 total).
    send_request(
        &client,
        RequestId::from(23_i32),
        DocumentHighlightRequest::METHOD,
        serde_json::to_value(DocumentHighlightParams {
            text_document_position_params: TextDocumentPositionParams::new(
                TextDocumentIdentifier::new(uri.clone()),
                pos_in(src, "super<Greeter>", 2),
            ),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("hl super params"),
    );
    let hl_super: Option<Vec<DocumentHighlight>> = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("hl super result"),
    )
    .expect("parse hl super");
    let hl_super = hl_super.expect("expected highlights for `super`");
    assert_eq!(
        hl_super.len(),
        2,
        "expected Person name + `super` highlight, got: {hl_super:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_922_sound_unit_return_and_loop_refactors() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let _ = initialize_returning_result(&client, None);

    let uri: lsp_types::Uri = "file:///batch922_refactors/main.ko".parse().expect("uri");

    let fetch_actions =
        |src: &str, version: i32, open: bool, needle: &str, col: u32, req_id: i32| {
            if open {
                send_notification(
                    &client,
                    DidOpenTextDocument::METHOD,
                    serde_json::to_value(DidOpenTextDocumentParams {
                        text_document: TextDocumentItem::new(
                            uri.clone(),
                            "koven".to_owned(),
                            version,
                            src.to_owned(),
                        ),
                    })
                    .expect("open"),
                );
            } else {
                send_notification(
                    &client,
                    DidChangeTextDocument::METHOD,
                    serde_json::to_value(DidChangeTextDocumentParams {
                        text_document: VersionedTextDocumentIdentifier::new(uri.clone(), version),
                        content_changes: vec![TextDocumentContentChangeEvent {
                            range: None,
                            range_length: None,
                            text: src.to_owned(),
                        }],
                    })
                    .expect("change"),
                );
            }
            let d = receive_diagnostics(&client);
            assert!(d.diagnostics.is_empty(), "seed diag: {:?}", d.diagnostics);
            let pos = pos_in(src, needle, col);
            send_request(
                &client,
                RequestId::from(req_id),
                CodeActionRequest::METHOD,
                serde_json::to_value(CodeActionParams {
                    text_document: TextDocumentIdentifier::new(uri.clone()),
                    range: Range::new(pos, pos),
                    context: CodeActionContext {
                        diagnostics: Vec::new(),
                        only: Some(vec![CodeActionKind::REFACTOR_REWRITE]),
                        trigger_kind: None,
                    },
                    work_done_progress_params: Default::default(),
                    partial_result_params: Default::default(),
                })
                .expect("ca params"),
            );
            let resp: Option<Vec<CodeActionOrCommand>> = serde_json::from_value(
                receive_response(&client)
                    .response_result
                    .expect("ca result"),
            )
            .expect("parse ca");
            resp.unwrap_or_default()
        };

    let find_action = |actions: &[CodeActionOrCommand], title: &str| -> WorkspaceEdit {
        actions
            .iter()
            .find_map(|a| match a {
                CodeActionOrCommand::CodeAction(ca) if ca.title == title => ca.edit.clone(),
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing refactor `{title}` in {actions:?}"))
    };

    // 1. Add explicit ': Unit' return type on implicit-unit block function.
    let src1 = "fun work(x: Int) {\n    val y = x + 1\n}\n";
    let actions1 = fetch_actions(src1, 1, true, "work", 1, 30);
    let edit1 = find_action(&actions1, "Add explicit ': Unit' return type");
    let applied1 = apply_workspace_edit(src1, &uri, &edit1);
    assert!(applied1.contains("fun work(x: Int): Unit {"), "{applied1}");

    // 2. Remove explicit ': Unit' return type on explicit-unit block function (round-trip!).
    let actions2 = fetch_actions(&applied1, 2, false, "work", 1, 31);
    let edit2 = find_action(&actions2, "Remove explicit ': Unit' return type");
    let applied2 = apply_workspace_edit(&applied1, &uri, &edit2);
    assert_eq!(applied2, src1, "round-trip Unit return must match original");

    // 3. Convert 'while (true)' to 'loop' -> applies cleanly with zero diagnostics.
    let src3 = "\
fun spin(n: Int): Int {
    var i = 0
    while (true) {
        if (i >= n) {
            break
        }
        i = i + 1
    }
    return i
}
";
    let actions3 = fetch_actions(src3, 3, false, "while (true)", 2, 32);
    let edit3 = find_action(&actions3, "Convert 'while (true)' to 'loop'");
    let applied3 = apply_workspace_edit(src3, &uri, &edit3);
    assert!(applied3.contains("loop {"), "{applied3}");

    // 4. Convert 'loop' back to 'while (true)' -> applies cleanly with zero diagnostics!
    let actions4 = fetch_actions(&applied3, 4, false, "loop {", 1, 33);
    let edit4 = find_action(&actions4, "Convert 'loop' to 'while (true)'");
    let applied4 = apply_workspace_edit(&applied3, &uri, &edit4);
    assert_eq!(applied4, src3, "round-trip while(true) <-> loop must match");

    // 5. Soundness guards:
    //    - Comment inside `while (/* keep */ true)` must NOT offer conversion.
    //    - Non-true condition `while (flag)` must NOT offer conversion.
    //    - Expression-bodied `fun expr(): Unit = guarded(true)` must NOT offer removing `: Unit`.
    //    - Diverging `loop` without `break` inside non-Unit function must NOT convert to `while (true)` (would cause L0088).
    let src5 = "\
fun guarded(flag: Boolean) {
    while (/* keep */ true) {
        break
    }
    while (flag) {
        break
    }
}
fun expr(): Unit = guarded(true)
fun forever(): Int {
    loop {
        return 1
    }
}
";
    let actions5a = fetch_actions(src5, 5, false, "while (/* keep */ true)", 2, 34);
    assert!(
        !actions5a.iter().any(|a| matches!(
            a,
            CodeActionOrCommand::CodeAction(ca) if ca.title.contains("loop")
        )),
        "commented while(true) must not drop comments"
    );
    let actions5b = fetch_actions(src5, 6, false, "while (flag)", 2, 35);
    assert!(
        !actions5b.iter().any(|a| matches!(
            a,
            CodeActionOrCommand::CodeAction(ca) if ca.title.contains("loop")
        )),
        "non-true while condition must not offer loop refactor"
    );
    let actions5c = fetch_actions(src5, 7, false, "expr", 1, 36);
    assert!(
        !actions5c.iter().any(|a| matches!(
            a,
            CodeActionOrCommand::CodeAction(ca) if ca.title.contains("Unit")
        )),
        "expression-bodied function must not offer removing `: Unit`"
    );
    let actions5d = fetch_actions(src5, 8, false, "loop {", 1, 37);
    assert!(
        !actions5d.iter().any(|a| matches!(
            a,
            CodeActionOrCommand::CodeAction(ca) if ca.title.contains("while (true)")
        )),
        "diverging loop in non-Unit function must not offer `while (true)` conversion (L0088 guard)"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
