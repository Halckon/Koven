//! SPEC-0392 §926–§928 回归测试：
//! - §926: 控制流与类型测试关键字富悬停（`for`/`in`、`when`、`is`/`!is`/`as`/`as?`）
//! - §927: `when (enum)` 分支条件位置智能补全缺失枚举分支
//! - §928: `Add remaining branches` 穷尽补全 QuickFix（枚举含载荷变体与 `Boolean?`，应用后 0 诊断）

use lsp_types::{
    CodeActionClientCapabilities, CodeActionContext, CodeActionKind, CodeActionLiteralSupport,
    CodeActionOrCommand, CodeActionParams, CodeActionResponse, CompletionClientCapabilities,
    CompletionItem, CompletionItemCapability, CompletionParams, CompletionResponse, Hover,
    HoverContents, HoverParams, MarkupContent, Range, TextDocumentClientCapabilities,
    TextDocumentPositionParams, TextEdit, WorkspaceEdit,
    request::{CodeActionRequest, Completion, HoverRequest},
};

use super::*;

fn pos_in(src: &str, needle: &str, col_offset: u32) -> Position {
    let p = position_of(src, needle, 0);
    Position::new(p.line, p.character + col_offset)
}

fn caps_with_snippets_and_code_actions() -> lsp_types::ClientCapabilities {
    lsp_types::ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
            completion: Some(CompletionClientCapabilities {
                completion_item: Some(CompletionItemCapability {
                    snippet_support: Some(true),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            code_action: Some(CodeActionClientCapabilities {
                code_action_literal_support: Some(CodeActionLiteralSupport {
                    code_action_kind: Default::default(),
                }),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn apply_edits(src: &str, edit: &WorkspaceEdit, uri: &lsp_types::Uri) -> String {
    let mut edits: Vec<TextEdit> = edit
        .changes
        .as_ref()
        .and_then(|m| m.get(uri))
        .cloned()
        .unwrap_or_default();
    let line_offsets: Vec<usize> = std::iter::once(0)
        .chain(src.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let to_byte = |pos: Position| -> usize {
        let base = line_offsets[pos.line as usize];
        let tail = &src[base..];
        let mut utf16 = 0u32;
        for (byte_idx, ch) in tail.char_indices() {
            if utf16 >= pos.character {
                return base + byte_idx;
            }
            utf16 += ch.len_utf16() as u32;
        }
        base + tail.len()
    };
    edits.sort_by(|a, b| {
        (b.range.start.line, b.range.start.character)
            .cmp(&(a.range.start.line, a.range.start.character))
    });
    let mut out = src.to_owned();
    for e in edits {
        let s = to_byte(e.range.start);
        let en = to_byte(e.range.end);
        out.replace_range(s..en, &e.new_text);
    }
    out
}

#[test]
fn spec_0392_926_control_flow_and_type_test_keyword_hover() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch926_kw_hover/src/main.ko"
        .parse()
        .expect("uri");
    let src = "\
enum class Color {
    Red,
    Blue
}

interface Node {
    fun kind(): Int
}

class Leaf(val v: Int) : Node {
    override fun kind(): Int = this.v
}

fun demo(nums: List<Int>, c: Color, n: Leaf?): Int {
    var total = 0
    for (item in nums) {
        total = total + item
    }
    val code = when (c) {
        Color.Red -> 1
        Color.Blue -> 2
    }
    val ok = n is Leaf
    val maybe: Leaf? = n as? Leaf
    val extra = if (maybe != null) 1 else 0
    return if (ok) total + code + extra else total + extra
}
";
    initialize_with_capabilities_and_options(
        &client,
        caps_with_snippets_and_code_actions(),
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": src}
            ]
        }}})),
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
            .expect("hover params"),
        );
        let h: Option<Hover> = serde_json::from_value(
            receive_response(&client)
                .response_result
                .expect("hover result"),
        )
        .expect("parse hover");
        let HoverContents::Markup(MarkupContent { value, .. }) = h
            .unwrap_or_else(|| panic!("expected hover at `{needle}`+{col}"))
            .contents
        else {
            panic!("expected markdown hover");
        };
        value
    };

    let for_hover = hover_at(10, "for (item in nums)", 1);
    assert!(
        for_hover.contains("List<Int>") && for_hover.contains("item: Int"),
        "expected iterable and binding types on `for` hover, got:\n{for_hover}"
    );
    let in_hover = hover_at(11, "for (item in nums)", 10);
    assert!(
        in_hover.contains("List<Int>") && in_hover.contains("item: Int"),
        "expected iterable and binding types on `in` hover, got:\n{in_hover}"
    );
    let when_hover = hover_at(12, "when (c)", 1);
    assert!(
        when_hover.contains("Color")
            && when_hover.contains("Int")
            && when_hover.contains("2 branches"),
        "expected subject/result/branch count on `when` hover, got:\n{when_hover}"
    );
    let is_hover = hover_at(13, "n is Leaf", 2);
    assert!(
        is_hover.contains("Leaf?") && is_hover.contains("Leaf") && is_hover.contains("Boolean"),
        "expected source/target/Boolean on `is` hover, got:\n{is_hover}"
    );
    let as_hover = hover_at(14, "n as? Leaf", 2);
    assert!(
        as_hover.contains("Leaf?") && as_hover.contains("Safe cast"),
        "expected source and nullable result type on `as?` hover, got:\n{as_hover}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_927_when_missing_enum_case_completion() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));

    let model_uri: lsp_types::Uri = "file:///batch927_when_comp/src/model/signal.ko"
        .parse()
        .expect("model uri");
    let app_uri: lsp_types::Uri = "file:///batch927_when_comp/src/app/main.ko"
        .parse()
        .expect("app uri");

    let model_src =
        "package model\n\npublic enum class Signal {\n    Go,\n    Wait,\n    Hold(ms: Int)\n}\n";
    let app_src = "\
package app

import model.Signal as Sig

fun classify(s: Sig): Int {
    return when (s) {
        Sig.Go -> 1
        
    }
}

fun exhaustive(s: Sig): Int {
    return when (s) {
        Sig.Go -> 1
        else -> 0
    }
}
";
    initialize_with_capabilities_and_options(
        &client,
        caps_with_snippets_and_code_actions(),
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "model/signal.ko", "uri": model_uri.as_str(), "text": model_src},
                {"root": "src", "logicalPath": "app/main.ko", "uri": app_uri.as_str(), "text": app_src}
            ]
        }}})),
    );
    let _ = receive_publications(&client, 2);

    let complete_at = |req_id: i32, pos: Position| -> Vec<CompletionItem> {
        send_request(
            &client,
            RequestId::from(req_id),
            Completion::METHOD,
            serde_json::to_value(CompletionParams {
                text_document_position: TextDocumentPositionParams::new(
                    TextDocumentIdentifier::new(app_uri.clone()),
                    pos,
                ),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
                context: None,
            })
            .expect("comp params"),
        );
        let resp: Option<CompletionResponse> = serde_json::from_value(
            receive_response(&client)
                .response_result
                .expect("comp result"),
        )
        .expect("parse comp");
        match resp {
            Some(CompletionResponse::Array(items)) => items,
            Some(CompletionResponse::List(list)) => list.items,
            None => Vec::new(),
        }
    };

    let go_line = position_of(app_src, "Sig.Go -> 1", 0).line;
    let items = complete_at(20, Position::new(go_line + 1, 8));
    let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
    assert!(
        labels.contains(&"Sig.Wait -> ..."),
        "expected `Sig.Wait -> ...`, got: {labels:?}"
    );
    assert!(
        labels.contains(&"is Sig.Hold -> ..."),
        "expected `is Sig.Hold -> ...`, got: {labels:?}"
    );
    assert!(
        !labels.iter().any(|l| l.contains("Sig.Go")),
        "must not suggest covered `Sig.Go`: {labels:?}"
    );
    let wait_item = items.iter().find(|i| i.label == "Sig.Wait -> ...").unwrap();
    assert_eq!(wait_item.insert_text.as_deref(), Some("Sig.Wait -> $0"));

    let body_items = complete_at(21, pos_in(app_src, "Sig.Go -> 1", 10));
    assert!(
        !body_items.iter().any(|i| i.label.ends_with(" -> ...")),
        "must not offer when-branch completions after `->`"
    );

    let else_items = complete_at(22, pos_in(app_src, "else -> 0", 0));
    assert!(
        !else_items.iter().any(|i| i.label.ends_with(" -> ...")),
        "must not offer when-branch completions when `else` is present"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_928_code_action_add_remaining_when_branches() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));

    let model_uri: lsp_types::Uri = "file:///batch928_when_fix/src/model/signal.ko"
        .parse()
        .expect("model uri");
    let app_uri: lsp_types::Uri = "file:///batch928_when_fix/src/app/main.ko"
        .parse()
        .expect("app uri");

    let model_src =
        "package model\n\npublic enum class Signal {\n    Go,\n    Wait,\n    Hold(ms: Int)\n}\n";
    let app_src = "\
package app

import model.Signal as Sig

fun classify(s: Sig): Int {
    return when (s) {
        Sig.Go -> 1
    }
}

fun checkBool(flag: Boolean?): Int {
    return when (flag) {
        true -> 1
    }
}

fun alreadyExhaustive(b: Boolean): Int {
    return when (b) {
        true -> 1
        false -> 0
    }
}
";
    initialize_with_capabilities_and_options(
        &client,
        caps_with_snippets_and_code_actions(),
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "model/signal.ko", "uri": model_uri.as_str(), "text": model_src},
                {"root": "src", "logicalPath": "app/main.ko", "uri": app_uri.as_str(), "text": app_src}
            ]
        }}})),
    );
    let _ = receive_publications(&client, 2);
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(
                app_uri.clone(),
                "koven".to_owned(),
                1,
                app_src.to_owned(),
            ),
        })
        .expect("didOpen"),
    );
    let _ = receive_publications(&client, 2);

    let request_qf = |req_id: i32, src: &str, needle: &str| -> CodeActionResponse {
        let p = position_of(src, needle, 0);
        send_request(
            &client,
            RequestId::from(req_id),
            CodeActionRequest::METHOD,
            serde_json::to_value(CodeActionParams {
                text_document: TextDocumentIdentifier::new(app_uri.clone()),
                range: Range::new(p, p),
                context: CodeActionContext {
                    diagnostics: Vec::new(),
                    only: Some(vec![CodeActionKind::QUICKFIX]),
                    trigger_kind: None,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .expect("ca params"),
        );
        serde_json::from_value(
            receive_response(&client)
                .response_result
                .expect("ca result"),
        )
        .expect("parse ca")
    };

    let enum_actions = request_qf(30, app_src, "when (s)");
    let enum_fix = enum_actions
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Add remaining branches" => Some(ca),
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected `Add remaining branches`, got: {enum_actions:?}"));
    let after_enum = apply_edits(app_src, enum_fix.edit.as_ref().expect("edit"), &app_uri);
    assert!(
        after_enum.contains("Sig.Wait -> error(\"TODO\")")
            && after_enum.contains("is Sig.Hold -> error(\"TODO\")"),
        "expected alias-preserving unit & payload branches, got:\n{after_enum}"
    );

    send_notification(
        &client,
        DidChangeTextDocument::METHOD,
        serde_json::to_value(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier::new(app_uri.clone(), 2),
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: after_enum.clone(),
            }],
        })
        .expect("didChange 2"),
    );
    let _ = receive_publications(&client, 2);

    let bool_actions = request_qf(31, &after_enum, "when (flag)");
    let bool_fix = bool_actions
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Add remaining branches" => Some(ca),
            _ => None,
        })
        .unwrap_or_else(|| {
            panic!("expected `Add remaining branches` for Boolean?, got: {bool_actions:?}")
        });
    let after_both = apply_edits(&after_enum, bool_fix.edit.as_ref().expect("edit"), &app_uri);
    assert!(
        after_both.contains("false -> error(\"TODO\")")
            && after_both.contains("null -> error(\"TODO\")"),
        "expected `false` and `null` branches, got:\n{after_both}"
    );

    send_notification(
        &client,
        DidChangeTextDocument::METHOD,
        serde_json::to_value(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier::new(app_uri.clone(), 3),
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: after_both.clone(),
            }],
        })
        .expect("didChange 3"),
    );
    let pubs = receive_publications(&client, 2);
    for p in &pubs {
        assert!(
            p.diagnostics.is_empty(),
            "expected 0 diagnostics after applying fixes for {:?}: {:?}\nsrc:\n{after_both}",
            p.uri,
            p.diagnostics
        );
    }

    let exh_actions = request_qf(32, &after_both, "when (b)");
    assert!(
        !exh_actions.iter().any(|a| matches!(
            a,
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Add remaining branches"
        )),
        "exhaustive when must not offer `Add remaining branches`, got: {exh_actions:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
