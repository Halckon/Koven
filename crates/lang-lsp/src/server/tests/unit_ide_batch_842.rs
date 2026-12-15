//! SPEC-0392 §842–§844 端到端 LSP 回归测试（SelectionRange、SemanticTokens/range + 具名实参高亮、CallHierarchy 双向调用图）。

use super::*;
use lsp_types::{
    CallHierarchyIncomingCall, CallHierarchyIncomingCallsParams, CallHierarchyItem,
    CallHierarchyOutgoingCall, CallHierarchyOutgoingCallsParams, CallHierarchyPrepareParams,
    CallHierarchyServerCapability, Range, SelectionRange, SelectionRangeParams,
    SelectionRangeProviderCapability, SemanticTokenType, SemanticTokensRangeParams,
    SemanticTokensRangeResult, SemanticTokensServerCapabilities, SymbolKind,
    TextDocumentIdentifier, TextDocumentPositionParams,
    request::{
        CallHierarchyIncomingCalls, CallHierarchyOutgoingCalls, CallHierarchyPrepare,
        SelectionRangeRequest, SemanticTokensRangeRequest,
    },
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

fn test_uri(name: &str) -> lsp_types::Uri {
    format!("file:///batch842/{name}").parse().expect("uri")
}

fn initialize_server(client: &Connection, options: Option<serde_json::Value>) -> InitializeResult {
    let mut params = serde_json::to_value(InitializeParams::default()).expect("params");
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

fn open_doc(client: &Connection, uri: &lsp_types::Uri, text: &str) -> PublishDiagnosticsParams {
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

fn position_of(text: &str, needle: &str) -> Position {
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
    let start = offset_of(range.start);
    let end = offset_of(range.end);
    &text[start..end]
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

/// SPEC-0392 §842: `textDocument/selectionRange` 智能扩选，且在 `a+b` 的 `+` 边界准确选中 `+` 而非前一个 token `a`。
#[test]
fn selection_range_expands_monotonically_and_respects_token_boundaries() {
    let (client, handle) = spawn_server();
    let init = initialize_server(&client, None);
    assert_eq!(
        init.capabilities.selection_range_provider,
        Some(SelectionRangeProviderCapability::Simple(true)),
        "server must advertise selectionRangeProvider"
    );

    let uri = test_uri("selection.ko");
    let src = "\
package demo

fun calc(a: Int, b: Int): Int {
    val total = a+b
    return total
}
";
    let diag = open_doc(&client, &uri, src);
    assert!(diag.diagnostics.is_empty(), "got {:?}", diag.diagnostics);

    // Cursor directly at `+` in `a+b` (boundary between `a` and `+`), plus cursor at end of `total` before newline.
    let plus_pos = position_of(src, "+b");
    let return_total_start = position_of(src, "return total");
    let total_end = Position::new(
        return_total_start.line,
        return_total_start.character + "return total".len() as u32,
    );

    let results: Option<Vec<SelectionRange>> = serde_json::from_value(send_request_value(
        &client,
        2,
        SelectionRangeRequest::METHOD,
        serde_json::to_value(SelectionRangeParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            positions: vec![plus_pos, total_end],
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("selectionRange params"),
    ))
    .expect("selectionRange result");
    let results = results.expect("selection ranges");
    assert_eq!(results.len(), 2);

    // Chain 1: cursor at `+` in `a+b` -> MUST start at `+`, then `a+b`, then enclosing stmt/block/fun/file.
    let mut chain_plus = Vec::new();
    let mut cur = Some(&results[0]);
    while let Some(sr) = cur {
        chain_plus.push(sr.range);
        cur = sr.parent.as_deref();
    }
    assert!(
        chain_plus.len() >= 4,
        "expected multi-level expansion chain, got {chain_plus:?}"
    );
    assert_eq!(
        slice_range(src, chain_plus[0]),
        "+",
        "at token boundary `a+b`, cursor on `+` must select `+` (not `a`)"
    );
    assert!(
        chain_plus.iter().any(|&r| slice_range(src, r) == "a+b"),
        "expected `a+b` in chain: {:?}",
        chain_plus
            .iter()
            .map(|&r| slice_range(src, r))
            .collect::<Vec<_>>()
    );
    // Strict monotonic nesting check across the entire parent chain.
    for pair in chain_plus.windows(2) {
        let child = pair[0];
        let parent = pair[1];
        assert!(
            (parent.start.line, parent.start.character)
                <= (child.start.line, child.start.character)
                && (child.end.line, child.end.character) <= (parent.end.line, parent.end.character)
                && parent != child,
            "parent {parent:?} must strictly enclose child {child:?}"
        );
    }

    // Chain 2: cursor at end of `total` (touching newline) falls back cleanly to `total`.
    assert_eq!(slice_range(src, results[1].range), "total");

    shutdown_server(&client, handle);
}

/// SPEC-0392 §843: `textDocument/semanticTokens/range` 视口范围语义高亮与具名实参 `parameter` 高亮。
#[test]
fn semantic_tokens_range_filters_to_viewport_and_highlights_named_arguments() {
    let (client, handle) = spawn_server();
    let init = initialize_server(&client, None);

    let legend = match init.capabilities.semantic_tokens_provider {
        Some(SemanticTokensServerCapabilities::SemanticTokensOptions(opts)) => {
            assert_eq!(
                opts.range,
                Some(true),
                "server must advertise semanticTokensProvider.range = true"
            );
            opts.legend
        }
        other => panic!("unexpected semantic_tokens_provider: {other:?}"),
    };
    let param_type_idx = legend
        .token_types
        .iter()
        .position(|t| *t == SemanticTokenType::PARAMETER)
        .expect("PARAMETER token type in legend") as u32;

    let uri = test_uri("sem_range.ko");
    let src = "\
package demo

fun topBefore(): Int = 1

fun connect(host: String, port: Int): Int = port

fun caller(): Int {
    return connect(host = \"localhost\", port = 8080)
}

fun bottomAfter(): Int = 2
";
    let diag = open_doc(&client, &uri, src);
    assert!(diag.diagnostics.is_empty(), "got {:?}", diag.diagnostics);

    let caller_line = position_of(src, "fun caller").line;
    let call_line = position_of(src, "return connect").line;
    let range = Range::new(
        Position::new(caller_line, 0),
        Position::new(call_line + 1, 0),
    );

    let resp: Option<SemanticTokensRangeResult> = serde_json::from_value(send_request_value(
        &client,
        2,
        SemanticTokensRangeRequest::METHOD,
        serde_json::to_value(SemanticTokensRangeParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            range,
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("semanticTokens/range params"),
    ))
    .expect("semanticTokens/range result");
    let tokens = match resp.expect("semantic tokens range response") {
        SemanticTokensRangeResult::Tokens(t) => t.data,
        other => panic!("expected full Tokens variant, got {other:?}"),
    };
    assert!(!tokens.is_empty(), "expected non-empty range tokens");

    // Decode absolute positions and texts.
    let mut line = 0u32;
    let mut col = 0u32;
    let mut decoded: Vec<(u32, u32, u32, String)> = Vec::new();
    for tok in tokens {
        if tok.delta_line > 0 {
            line += tok.delta_line;
            col = tok.delta_start;
        } else {
            col += tok.delta_start;
        }
        let text = slice_range(
            src,
            Range::new(
                Position::new(line, col),
                Position::new(line, col + tok.length),
            ),
        )
        .to_owned();
        decoded.push((line, col, tok.token_type, text));
    }

    // All returned tokens must lie within the requested viewport range (no `topBefore` or `bottomAfter`).
    assert!(
        decoded
            .iter()
            .all(|(l, _, _, _)| *l >= caller_line && *l <= call_line + 1),
        "tokens escaped requested viewport range {caller_line}..={}: {decoded:?}",
        call_line + 1
    );
    assert!(
        !decoded
            .iter()
            .any(|(_, _, _, t)| t == "topBefore" || t == "bottomAfter"),
        "out-of-range symbols must be excluded: {decoded:?}"
    );
    // Named argument labels `host` and `port` on `call_line` must be highlighted as PARAMETER.
    assert!(
        decoded
            .iter()
            .any(|(l, _, tt, t)| *l == call_line && *tt == param_type_idx && t == "host"),
        "expected named argument `host` to have PARAMETER token, got {decoded:?}"
    );
    assert!(
        decoded
            .iter()
            .any(|(l, _, tt, t)| *l == call_line && *tt == param_type_idx && t == "port"),
        "expected named argument `port` to have PARAMETER token, got {decoded:?}"
    );

    shutdown_server(&client, handle);
}

/// SPEC-0392 §844: `textDocument/prepareCallHierarchy` + `incomingCalls` / `outgoingCalls` 跨文件双向调用层次。
#[test]
fn call_hierarchy_prepare_incoming_and_outgoing_work_cross_file() {
    let math_uri = test_uri("math.ko");
    let app_uri = test_uri("app.ko");
    let math_src = "\
package math

public fun leaf(x: Int): Int = x + 1

public fun middle(x: Int): Int {
    return leaf(x) * 2
}
";
    let app_src = "\
package app

import math.leaf
import math.middle

fun entry(): Int {
    val a = middle(1)
    val b = middle(2)
    return a + b + leaf(3)
}
";
    let source_set = serde_json::json!({
        "koven": {
            "sourceSet": {
                "schema": "koven.lsp.source-set",
                "version": 1,
                "roots": ["src"],
                "sources": [
                    {"root": "src", "logicalPath": "math/math.ko", "uri": math_uri.as_str(), "text": math_src},
                    {"root": "src", "logicalPath": "app/app.ko", "uri": app_uri.as_str(), "text": app_src}
                ]
            }
        }
    });

    let (client, handle) = spawn_server();
    let init = initialize_server(&client, Some(source_set));
    let pubs = receive_publications(&client, 2);
    assert!(
        pubs.iter().all(|p| p.diagnostics.is_empty()),
        "expected clean sourceSet, got {pubs:?}"
    );
    assert_eq!(
        init.capabilities.call_hierarchy_provider,
        Some(CallHierarchyServerCapability::Simple(true)),
        "server must advertise callHierarchyProvider"
    );

    // 1. Prepare call hierarchy from call site `middle(1)` in app.ko -> resolves to `middle` in math.ko.
    let call_middle_pos = position_of(app_src, "middle(1)");
    let prepared: Option<Vec<CallHierarchyItem>> = serde_json::from_value(send_request_value(
        &client,
        2,
        CallHierarchyPrepare::METHOD,
        serde_json::to_value(CallHierarchyPrepareParams {
            text_document_position_params: TextDocumentPositionParams::new(
                TextDocumentIdentifier::new(app_uri.clone()),
                call_middle_pos,
            ),
            work_done_progress_params: Default::default(),
        })
        .expect("prepare params"),
    ))
    .expect("prepare result");
    let prepared = prepared.expect("prepared items");
    assert_eq!(prepared.len(), 1);
    let middle_item = prepared[0].clone();
    assert_eq!(middle_item.name, "middle");
    assert_eq!(middle_item.kind, SymbolKind::FUNCTION);
    assert_eq!(middle_item.uri, math_uri);

    // 2. Incoming calls to `middle` -> `entry` in app.ko with 2 call ranges.
    let incoming: Option<Vec<CallHierarchyIncomingCall>> =
        serde_json::from_value(send_request_value(
            &client,
            3,
            CallHierarchyIncomingCalls::METHOD,
            serde_json::to_value(CallHierarchyIncomingCallsParams {
                item: middle_item.clone(),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .expect("incoming params"),
        ))
        .expect("incoming result");
    let incoming = incoming.expect("incoming calls");
    assert_eq!(
        incoming.len(),
        1,
        "expected 1 caller (entry), got {incoming:?}"
    );
    assert_eq!(incoming[0].from.name, "entry");
    assert_eq!(incoming[0].from.uri, app_uri);
    assert_eq!(
        incoming[0].from_ranges.len(),
        2,
        "entry calls middle twice: {:?}",
        incoming[0].from_ranges
    );

    // 3. Outgoing calls from `middle` -> `leaf` in math.ko with 1 call range.
    let outgoing: Option<Vec<CallHierarchyOutgoingCall>> =
        serde_json::from_value(send_request_value(
            &client,
            4,
            CallHierarchyOutgoingCalls::METHOD,
            serde_json::to_value(CallHierarchyOutgoingCallsParams {
                item: middle_item,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .expect("outgoing params"),
        ))
        .expect("outgoing result");
    let outgoing = outgoing.expect("outgoing calls");
    assert_eq!(
        outgoing.len(),
        1,
        "expected 1 callee (leaf), got {outgoing:?}"
    );
    assert_eq!(outgoing[0].to.name, "leaf");
    assert_eq!(outgoing[0].to.uri, math_uri);
    assert_eq!(outgoing[0].from_ranges.len(), 1);

    // 4. Incoming calls to `leaf` -> both `middle` (math.ko) and `entry` (app.ko).
    let leaf_item = outgoing[0].to.clone();
    let leaf_incoming: Option<Vec<CallHierarchyIncomingCall>> =
        serde_json::from_value(send_request_value(
            &client,
            5,
            CallHierarchyIncomingCalls::METHOD,
            serde_json::to_value(CallHierarchyIncomingCallsParams {
                item: leaf_item,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .expect("leaf incoming params"),
        ))
        .expect("leaf incoming result");
    let leaf_incoming = leaf_incoming.expect("leaf incoming");
    let mut caller_names: Vec<String> = leaf_incoming.into_iter().map(|c| c.from.name).collect();
    caller_names.sort();
    assert_eq!(caller_names, vec!["entry".to_owned(), "middle".to_owned()]);

    shutdown_server(&client, handle);
}
