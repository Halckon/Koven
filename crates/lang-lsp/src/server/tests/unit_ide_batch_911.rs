//! SPEC-0392 §911–§913 回归测试：
//! - §911: LSP 3.17 Pull Diagnostics (`textDocument/diagnostic`) 能力声明、Full/Unchanged 增量校验与单文件/多文件编译单元支持
//! - §912: 控制流出口与循环关键字的 `textDocument/documentHighlight`（`return`/`fun` 按所属函数作用域成组高亮，不跨嵌套 lambda/函数串扰；`while`/`for`/`loop` 与其 `break`/`continue` 按最近循环作用域成组高亮，不跨内外层循环串扰）
//! - §913: `/** ... */` KDoc 块文档注释提取（拒绝普通 `/* ... */` 与空行隔离注释）及 `///` / `/** ... */` 文档在 `hover` 与 `completion`（作用域、成员、跨包自动导入）中的透传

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

#[test]
fn spec_0392_911_pull_diagnostics_full_unchanged_and_updated() {
    use lsp_types::{
        DocumentDiagnosticParams, DocumentDiagnosticReport, DocumentDiagnosticReportResult,
        RelatedFullDocumentDiagnosticReport, RelatedUnchangedDocumentDiagnosticReport,
        request::DocumentDiagnosticRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let init = initialize_returning_result(&client, None);
    assert!(
        init.capabilities.diagnostic_provider.is_some(),
        "server must advertise diagnosticProvider capability"
    );

    let uri: lsp_types::Uri = "file:///batch911_pull_diag/main.ko".parse().expect("uri");
    let broken_src = "\
fun main(): Int {
    return unknownVar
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
                broken_src.to_owned(),
            ),
        })
        .expect("open"),
    );
    let pushed = receive_diagnostics(&client);
    assert!(
        pushed
            .diagnostics
            .iter()
            .any(|d| d.code == Some(lsp_types::NumberOrString::String("L0080".to_owned()))),
        "expected pushed L0080 diagnostic: {:?}",
        pushed.diagnostics
    );

    // 1. Initial pull diagnostic request -> Full report with result_id and matching L0080 item.
    send_request(
        &client,
        RequestId::from(10_i32),
        DocumentDiagnosticRequest::METHOD,
        serde_json::to_value(DocumentDiagnosticParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            identifier: None,
            previous_result_id: None,
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("diag params"),
    );
    let report1: DocumentDiagnosticReportResult = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("diag result"),
    )
    .expect("parse report1");
    let first_id = match report1 {
        DocumentDiagnosticReportResult::Report(DocumentDiagnosticReport::Full(
            RelatedFullDocumentDiagnosticReport {
                full_document_diagnostic_report,
                ..
            },
        )) => {
            assert!(
                full_document_diagnostic_report
                    .items
                    .iter()
                    .any(|d| d.code == Some(lsp_types::NumberOrString::String("L0080".to_owned()))),
                "pull report must contain L0080: {:?}",
                full_document_diagnostic_report.items
            );
            full_document_diagnostic_report
                .result_id
                .expect("pull diagnostic full report must carry result_id")
        }
        other => panic!("expected Full report on initial pull, got {other:?}"),
    };

    // 2. Second pull with matching previous_result_id -> Unchanged report with same result_id.
    send_request(
        &client,
        RequestId::from(11_i32),
        DocumentDiagnosticRequest::METHOD,
        serde_json::to_value(DocumentDiagnosticParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            identifier: None,
            previous_result_id: Some(first_id.clone()),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("diag params 2"),
    );
    let report2: DocumentDiagnosticReportResult = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("diag result 2"),
    )
    .expect("parse report2");
    match report2 {
        DocumentDiagnosticReportResult::Report(DocumentDiagnosticReport::Unchanged(
            RelatedUnchangedDocumentDiagnosticReport {
                unchanged_document_diagnostic_report,
                ..
            },
        )) => {
            assert_eq!(unchanged_document_diagnostic_report.result_id, first_id);
        }
        other => panic!("expected Unchanged report when previous_result_id matches, got {other:?}"),
    }

    // 3. Fix the document via didChange, pull with stale previous_result_id -> Full report (empty items, new result_id).
    let fixed_src = "\
fun main(): Int {
    return 42
}
";
    send_notification(
        &client,
        DidChangeTextDocument::METHOD,
        serde_json::to_value(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier::new(uri.clone(), 2),
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: fixed_src.to_owned(),
            }],
        })
        .expect("change"),
    );
    let pushed2 = receive_diagnostics(&client);
    assert!(pushed2.diagnostics.is_empty());

    send_request(
        &client,
        RequestId::from(12_i32),
        DocumentDiagnosticRequest::METHOD,
        serde_json::to_value(DocumentDiagnosticParams {
            text_document: TextDocumentIdentifier::new(uri),
            identifier: None,
            previous_result_id: Some(first_id.clone()),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("diag params 3"),
    );
    let report3: DocumentDiagnosticReportResult = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("diag result 3"),
    )
    .expect("parse report3");
    match report3 {
        DocumentDiagnosticReportResult::Report(DocumentDiagnosticReport::Full(
            RelatedFullDocumentDiagnosticReport {
                full_document_diagnostic_report,
                ..
            },
        )) => {
            assert!(
                full_document_diagnostic_report.items.is_empty(),
                "expected empty diagnostics after fix: {:?}",
                full_document_diagnostic_report.items
            );
            let new_id = full_document_diagnostic_report
                .result_id
                .expect("new result_id");
            assert_ne!(
                new_id, first_id,
                "result_id must change when diagnostics change"
            );
        }
        other => panic!("expected Full report after document fix, got {other:?}"),
    }

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_911_pull_diagnostics_unit_workspace_mode() {
    use lsp_types::{
        DocumentDiagnosticParams, DocumentDiagnosticReport, DocumentDiagnosticReportResult,
        RelatedFullDocumentDiagnosticReport, request::DocumentDiagnosticRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let a_uri: lsp_types::Uri = "file:///batch911_unit/src/demo/a.ko"
        .parse()
        .expect("uri a");
    let b_uri: lsp_types::Uri = "file:///batch911_unit/src/demo/b.ko"
        .parse()
        .expect("uri b");
    let a_src = "package demo\npublic fun value(): Int { return 1 }\n";
    let b_src = "package demo\nfun bad(): String { return value() }\n";

    let opts = serde_json::json!({"koven": {"sourceSet": {
        "schema": "koven.lsp.source-set",
        "version": 1,
        "roots": ["src"],
        "sources": [
            {"root": "src", "logicalPath": "demo/a.ko", "uri": a_uri.as_str(), "text": a_src},
            {"root": "src", "logicalPath": "demo/b.ko", "uri": b_uri.as_str(), "text": b_src}
        ]
    }}});
    initialize_with_options(&client, Some(opts));
    let _ = receive_publications(&client, 2);

    send_request(
        &client,
        RequestId::from(20_i32),
        DocumentDiagnosticRequest::METHOD,
        serde_json::to_value(DocumentDiagnosticParams {
            text_document: TextDocumentIdentifier::new(b_uri),
            identifier: None,
            previous_result_id: None,
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("diag params"),
    );
    let report: DocumentDiagnosticReportResult = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("diag result"),
    )
    .expect("parse report");
    match report {
        DocumentDiagnosticReportResult::Report(DocumentDiagnosticReport::Full(
            RelatedFullDocumentDiagnosticReport {
                full_document_diagnostic_report,
                ..
            },
        )) => {
            assert!(
                !full_document_diagnostic_report.items.is_empty(),
                "expected type mismatch diagnostic in b.ko"
            );
            assert!(full_document_diagnostic_report.result_id.is_some());
        }
        other => panic!("expected Full report in unit mode, got {other:?}"),
    }

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_912_control_flow_document_highlights_return_and_loops() {
    use lsp_types::{
        DocumentHighlight, DocumentHighlightKind, DocumentHighlightParams,
        TextDocumentPositionParams, request::DocumentHighlightRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch912_cf_hl/main.ko".parse().expect("uri");
    let src = "\
fun outer(flag: Boolean, items: List<Int>): Int {
    if (flag) {
        return 1
    }
    val f: (Int) -> Int = { x ->
        return x + 1
    }
    var i = 0
    while (i < 10) {
        if (i == 2) {
            continue
        }
        for (item in items) {
            if (item == 0) {
                break
            }
            if (item < 0) {
                continue
            }
        }
        if (i == 5) {
            break
        }
        i = i + 1
    }
    return f(i)
}

fun sibling(): Int {
    return 99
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

    // 1. Cursor on `return 1` in `outer` -> highlights `fun` of `outer`, `return 1`, and `return f(i)`.
    // Must NOT include `return x + 1` (nested lambda) or `return 99` (`sibling`).
    let ret1_pos = pos_in(src, "return 1", 2);
    send_request(
        &client,
        RequestId::from(30_i32),
        DocumentHighlightRequest::METHOD,
        serde_json::to_value(DocumentHighlightParams {
            text_document_position_params: TextDocumentPositionParams::new(
                TextDocumentIdentifier::new(uri.clone()),
                ret1_pos,
            ),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("hl params 1"),
    );
    let hl1: Vec<DocumentHighlight> =
        serde_json::from_value(receive_response(&client).response_result.expect("hl1"))
            .expect("parse hl1");
    let outer_fun_pos = pos_in(src, "fun outer", 0);
    let ret1_start = pos_in(src, "return 1", 0);
    let ret_end_start = pos_in(src, "return f(i)", 0);
    let lambda_ret_start = pos_in(src, "return x + 1", 0);
    let sibling_ret_start = pos_in(src, "return 99", 0);
    let starts1: Vec<Position> = hl1.iter().map(|h| h.range.start).collect();
    assert_eq!(
        starts1,
        vec![outer_fun_pos, ret1_start, ret_end_start],
        "expected outer fun + its two returns, got {hl1:?}"
    );
    assert!(!starts1.contains(&lambda_ret_start));
    assert!(!starts1.contains(&sibling_ret_start));
    assert!(
        hl1.iter()
            .all(|h| h.kind == Some(DocumentHighlightKind::TEXT))
    );

    // 2. Cursor on outer `while`'s `continue` -> highlights `while`, outer `continue`, and outer `break`,
    // NOT inner `for` loop's `break`/`continue`.
    let outer_while_start = pos_in(src, "while (i < 10)", 0);
    let outer_continue_start = pos_in(src, "continue\n        }\n        for", 0);
    let outer_break_start = pos_in(src, "break\n        }\n        i = i + 1", 0);
    let inner_for_start = pos_in(src, "for (item in items)", 0);
    let inner_break_start = pos_in(src, "break\n            }\n            if (item < 0)", 0);
    let inner_continue_start = pos_in(src, "continue\n            }\n        }", 0);

    send_request(
        &client,
        RequestId::from(31_i32),
        DocumentHighlightRequest::METHOD,
        serde_json::to_value(DocumentHighlightParams {
            text_document_position_params: TextDocumentPositionParams::new(
                TextDocumentIdentifier::new(uri.clone()),
                Position::new(
                    outer_continue_start.line,
                    outer_continue_start.character + 2,
                ),
            ),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("hl params 2"),
    );
    let hl2: Vec<DocumentHighlight> =
        serde_json::from_value(receive_response(&client).response_result.expect("hl2"))
            .expect("parse hl2");
    let starts2: Vec<Position> = hl2.iter().map(|h| h.range.start).collect();
    assert_eq!(
        starts2,
        vec![outer_while_start, outer_continue_start, outer_break_start],
        "expected outer while + outer continue + outer break, got {hl2:?}"
    );
    assert!(!starts2.contains(&inner_for_start));
    assert!(!starts2.contains(&inner_break_start));
    assert!(!starts2.contains(&inner_continue_start));

    // 3. Cursor on inner `for`'s `break` -> highlights ONLY inner `for` + inner `break` + inner `continue`.
    send_request(
        &client,
        RequestId::from(32_i32),
        DocumentHighlightRequest::METHOD,
        serde_json::to_value(DocumentHighlightParams {
            text_document_position_params: TextDocumentPositionParams::new(
                TextDocumentIdentifier::new(uri),
                Position::new(inner_break_start.line, inner_break_start.character + 1),
            ),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("hl params 3"),
    );
    let hl3: Vec<DocumentHighlight> =
        serde_json::from_value(receive_response(&client).response_result.expect("hl3"))
            .expect("parse hl3");
    let starts3: Vec<Position> = hl3.iter().map(|h| h.range.start).collect();
    assert_eq!(
        starts3,
        vec![inner_for_start, inner_break_start, inner_continue_start],
        "expected inner for + inner break + inner continue, got {hl3:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_913_kdoc_block_comments_hover_and_completion() {
    use lsp_types::{
        CompletionParams, CompletionResponse, Documentation, Hover, HoverContents, HoverParams,
        MarkupContent, TextDocumentPositionParams, request::Completion, request::HoverRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let lib_uri: lsp_types::Uri = "file:///batch913_kdoc/src/util/lib.ko"
        .parse()
        .expect("lib uri");
    let app_uri: lsp_types::Uri = "file:///batch913_kdoc/src/app/app.ko"
        .parse()
        .expect("app uri");

    let lib_src = "\
package util

/**
 * Computes a scaled score.
 *
 * Keeps precision intact.
 */
public fun computeScore(v: Int): Int {
    return v * 10
}
";
    let app_header = "\
package app

/**
 * Represents a documented user profile.
 */
class Profile(val name: String) {
    /** Formats the profile greeting. */
    fun greet(): String {
        return this.name
    }
}

/* Regular non-doc block comment should not appear. */
fun plainHelper(): Int {
    return 1
}

/** Detached KDoc above a blank line should not attach. */

fun detachedHelper(): Int {
    return 2
}

/// Triple-slash doc for local helper.
fun tripleDocHelper(): Int {
    return 3
}
";
    let app_src_owned = format!(
        "{app_header}\nfun caller(p: Profile): Int {{\n    val g = p.greet()\n    val a = plainHelper()\n    val b = detachedHelper()\n    val c = tripleDocHelper()\n    return a + b + c\n}}\n"
    );
    let app_src = app_src_owned.as_str();
    let opts = serde_json::json!({"koven": {"sourceSet": {
        "schema": "koven.lsp.source-set",
        "version": 1,
        "roots": ["src"],
        "sources": [
            {"root": "src", "logicalPath": "util/lib.ko", "uri": lib_uri.as_str(), "text": lib_src},
            {"root": "src", "logicalPath": "app/app.ko", "uri": app_uri.as_str(), "text": app_src}
        ]
    }}});
    initialize_with_options(&client, Some(opts));
    let _ = receive_publications(&client, 2);

    // 1. Hover on `Profile` shows block KDoc.
    send_request(
        &client,
        RequestId::from(40_i32),
        HoverRequest::METHOD,
        serde_json::to_value(HoverParams {
            text_document_position_params: TextDocumentPositionParams::new(
                TextDocumentIdentifier::new(app_uri.clone()),
                pos_in(app_src, "p: Profile", 4),
            ),
            work_done_progress_params: Default::default(),
        })
        .expect("hover profile"),
    );
    let hover_profile: Option<Hover> = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("hover profile result"),
    )
    .expect("parse hover profile");
    let HoverContents::Markup(MarkupContent {
        value: profile_md, ..
    }) = hover_profile.expect("profile hover").contents
    else {
        panic!("expected markdown hover");
    };
    assert!(
        profile_md.contains("Represents a documented user profile."),
        "expected KDoc in Profile hover, got:\n{profile_md}"
    );

    // 2. Hover on `greet` shows single-line KDoc.
    send_request(
        &client,
        RequestId::from(41_i32),
        HoverRequest::METHOD,
        serde_json::to_value(HoverParams {
            text_document_position_params: TextDocumentPositionParams::new(
                TextDocumentIdentifier::new(app_uri.clone()),
                pos_in(app_src, "p.greet()", 3),
            ),
            work_done_progress_params: Default::default(),
        })
        .expect("hover greet"),
    );
    let hover_greet: Option<Hover> = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("hover greet result"),
    )
    .expect("parse hover greet");
    let HoverContents::Markup(MarkupContent {
        value: greet_md, ..
    }) = hover_greet.expect("greet hover").contents
    else {
        panic!("expected markdown hover");
    };
    assert!(
        greet_md.contains("Formats the profile greeting."),
        "expected single-line KDoc in greet hover, got:\n{greet_md}"
    );

    // 3. Hover on `plainHelper` and `detachedHelper` must NOT leak non-doc or detached comments.
    for (req_id, needle, forbidden) in [
        (42_i32, "plainHelper()", "Regular non-doc block comment"),
        (43_i32, "detachedHelper()", "Detached KDoc"),
    ] {
        send_request(
            &client,
            RequestId::from(req_id),
            HoverRequest::METHOD,
            serde_json::to_value(HoverParams {
                text_document_position_params: TextDocumentPositionParams::new(
                    TextDocumentIdentifier::new(app_uri.clone()),
                    pos_in(app_src, needle, 2),
                ),
                work_done_progress_params: Default::default(),
            })
            .expect("hover"),
        );
        let hover: Option<Hover> = serde_json::from_value(
            receive_response(&client)
                .response_result
                .expect("hover result"),
        )
        .expect("parse hover");
        let HoverContents::Markup(MarkupContent { value: md, .. }) =
            hover.expect("hover present").contents
        else {
            panic!("expected markdown hover");
        };
        assert!(
            !md.contains(forbidden),
            "hover for {needle} must not contain `{forbidden}`, got:\n{md}"
        );
    }

    let doc_text = |doc: Option<Documentation>| -> Option<String> {
        match doc? {
            Documentation::String(s) => Some(s),
            Documentation::MarkupContent(m) => Some(m.value),
        }
    };

    // 4. Member completion on `p.gr|` carries KDoc for `greet`.
    let probe_member = format!(
        "{app_header}\nfun caller(p: Profile): Int {{\n    val x = p.gr\n    return 0\n}}\n"
    );
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(
                app_uri.clone(),
                "koven".to_owned(),
                1,
                probe_member.clone(),
            ),
        })
        .expect("open probe member"),
    );
    let _ = receive_publications(&client, 2);
    send_request(
        &client,
        RequestId::from(44_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams::new(
                TextDocumentIdentifier::new(app_uri.clone()),
                pos_in(&probe_member, "p.gr", 4),
            ),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("comp member"),
    );
    let comp_member: CompletionResponse = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("comp member result"),
    )
    .expect("parse comp member");
    let member_items = match comp_member {
        CompletionResponse::Array(a) => a,
        CompletionResponse::List(l) => l.items,
    };
    let greet_item = member_items
        .into_iter()
        .find(|i| i.label == "greet")
        .expect("greet completion item");
    assert!(
        doc_text(greet_item.documentation)
            .is_some_and(|d| d.contains("Formats the profile greeting.")),
        "expected KDoc on member completion `greet`"
    );

    // 5. Scope completion on `tripleDoc|` carries `///` doc comment.
    let probe_scope = format!(
        "{app_header}\nfun caller(p: Profile): Int {{\n    val x = tripleDoc\n    return 0\n}}\n"
    );
    send_notification(
        &client,
        DidChangeTextDocument::METHOD,
        serde_json::to_value(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier::new(app_uri.clone(), 2),
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: probe_scope.clone(),
            }],
        })
        .expect("change probe scope"),
    );
    let _ = receive_publications(&client, 2);
    send_request(
        &client,
        RequestId::from(45_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams::new(
                TextDocumentIdentifier::new(app_uri.clone()),
                pos_in(&probe_scope, "tripleDoc\n", 9),
            ),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("comp scope"),
    );
    let comp_scope: CompletionResponse = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("comp scope result"),
    )
    .expect("parse comp scope");
    let scope_items = match comp_scope {
        CompletionResponse::Array(a) => a,
        CompletionResponse::List(l) => l.items,
    };
    let triple_item = scope_items
        .into_iter()
        .find(|i| i.label == "tripleDocHelper")
        .expect("tripleDocHelper completion item");
    assert!(
        doc_text(triple_item.documentation)
            .is_some_and(|d| d.contains("Triple-slash doc for local helper.")),
        "expected doc comment on scope completion `tripleDocHelper`"
    );

    // 6. Auto-import completion on `computeSc|` carries multi-line KDoc from `lib.ko`.
    let probe_auto = format!(
        "{app_header}\nfun caller(p: Profile): Int {{\n    val x = computeSc\n    return 0\n}}\n"
    );
    send_notification(
        &client,
        DidChangeTextDocument::METHOD,
        serde_json::to_value(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier::new(app_uri.clone(), 3),
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: probe_auto.clone(),
            }],
        })
        .expect("change probe auto"),
    );
    let _ = receive_publications(&client, 2);
    send_request(
        &client,
        RequestId::from(46_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams::new(
                TextDocumentIdentifier::new(app_uri),
                pos_in(&probe_auto, "computeSc\n", 9),
            ),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("comp auto"),
    );
    let comp_auto: CompletionResponse = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("comp auto result"),
    )
    .expect("parse comp auto");
    let auto_items = match comp_auto {
        CompletionResponse::Array(a) => a,
        CompletionResponse::List(l) => l.items,
    };
    let score_item = auto_items
        .into_iter()
        .find(|i| i.label == "computeScore")
        .expect("computeScore auto-import completion item");
    let score_doc = doc_text(score_item.documentation).expect("computeScore documentation");
    assert!(
        score_doc.contains("Computes a scaled score.")
            && score_doc.contains("Keeps precision intact."),
        "expected multi-line KDoc on auto-import completion, got:\n{score_doc}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
