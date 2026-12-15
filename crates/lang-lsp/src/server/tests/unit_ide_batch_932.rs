//! SPEC-0392 §932–§934 回归测试：
//! - §932: 语义安全的 `Extract local variable`（`REFACTOR_EXTRACT`，无冲突命名、应用后零诊断、拒绝空选区/`Unit`/裸变量/已有初始化整体/短路右侧判空依赖）
//! - §933: `if`/`else if`/`else` 链与 `when`/`->`/`else` 分支结构 `documentHighlight`（不跨嵌套串扰）
//! - §934: 多行链式调用中间类型 `inlayHint`（单行链保持静默，多行链每步显示推导结果类型）

use lsp_types::{
    CodeActionClientCapabilities, CodeActionContext, CodeActionKind, CodeActionLiteralSupport,
    CodeActionOrCommand, CodeActionParams, CodeActionProviderCapability, CodeActionResponse,
    DocumentHighlight, DocumentHighlightParams, InlayHint, InlayHintKind, InlayHintLabel,
    InlayHintParams, Range, TextDocumentClientCapabilities, TextDocumentPositionParams, TextEdit,
    WorkspaceEdit,
    request::{CodeActionRequest, DocumentHighlightRequest, InlayHintRequest},
};

use super::*;

fn initialize_returning_result(
    client: &Connection,
    capabilities: lsp_types::ClientCapabilities,
    options: Option<serde_json::Value>,
) -> InitializeResult {
    let mut params = serde_json::to_value(InitializeParams {
        capabilities,
        ..Default::default()
    })
    .expect("params");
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

fn caps_with_code_actions() -> lsp_types::ClientCapabilities {
    lsp_types::ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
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

fn range_of(src: &str, needle: &str) -> Range {
    let start = position_of(src, needle, 0);
    let idx = src.find(needle).expect("needle in src");
    let end_offset = idx + needle.len();
    let prefix = &src[..end_offset];
    let line = prefix.bytes().filter(|b| *b == b'\n').count() as u32;
    let line_start = prefix.rfind('\n').map_or(0, |n| n + 1);
    let col = src[line_start..end_offset].encode_utf16().count() as u32;
    Range::new(start, Position::new(line, col))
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

fn find_action<'a>(
    actions: &'a CodeActionResponse,
    title: &str,
) -> Option<&'a lsp_types::CodeAction> {
    actions.iter().find_map(|a| match a {
        CodeActionOrCommand::CodeAction(ca) if ca.title == title => Some(ca),
        _ => None,
    })
}

fn request_extract(
    client: &Connection,
    req_id: i32,
    uri: &lsp_types::Uri,
    range: Range,
) -> CodeActionResponse {
    send_request(
        client,
        RequestId::from(req_id),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            range,
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::REFACTOR_EXTRACT]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("ca params"),
    );
    serde_json::from_value(receive_response(client).response_result.expect("ca result"))
        .expect("parse ca")
}

fn update_doc_and_assert_clean(
    client: &Connection,
    uri: &lsp_types::Uri,
    version: i32,
    text: &str,
) {
    send_notification(
        client,
        DidChangeTextDocument::METHOD,
        serde_json::to_value(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier::new(uri.clone(), version),
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: text.to_owned(),
            }],
        })
        .expect("didChange"),
    );
    let diag = receive_diagnostics(client);
    assert!(
        diag.diagnostics.is_empty(),
        "expected 0 diagnostics after extract, got: {:?}\nsource:\n{text}",
        diag.diagnostics
    );
}

#[test]
fn spec_0392_932_extract_local_variable() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));

    let uri: lsp_types::Uri = "file:///batch932_extract_val/src/main.ko"
        .parse()
        .expect("uri");
    let src = "\
class Boxed(val v: Int)

fun calc(a: Int, b: Int, c: Int): Int {
    return a * b + c
}

fun avoidCollision(x: Int): Int {
    val value = 10
    return value + (x + 1)
}

fun rejectCases(b: Boxed?, x: Int): Int {
    println(\"hi\")
    val y = x + 2
    if (b != null && b.v > 0) {
        return b.v + y
    }
    return x
}
";
    let init = initialize_returning_result(
        &client,
        caps_with_code_actions(),
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [{"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": src}]
        }}})),
    );
    match &init.capabilities.code_action_provider {
        Some(CodeActionProviderCapability::Options(opts)) => {
            let kinds = opts.code_action_kinds.as_deref().unwrap_or(&[]);
            assert!(
                kinds.contains(&CodeActionKind::REFACTOR_EXTRACT),
                "capabilities should advertise REFACTOR_EXTRACT, got: {kinds:?}"
            );
        }
        other => panic!("expected CodeActionOptions, got: {other:?}"),
    }
    let diag = receive_diagnostics(&client);
    assert!(
        diag.diagnostics.is_empty(),
        "init diag: {:?}",
        diag.diagnostics
    );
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
        .expect("didOpen"),
    );
    let _ = receive_diagnostics(&client);

    // 1. Extract `a * b` from `return a * b + c`
    let acts = request_extract(&client, 10, &uri, range_of(src, "a * b"));
    let ext1 = find_action(&acts, "Extract local variable")
        .unwrap_or_else(|| panic!("expected `Extract local variable` for `a * b`, got: {acts:?}"));
    let src2 = apply_edits(src, ext1.edit.as_ref().expect("edit"), &uri);
    assert!(
        src2.contains("    val value = a * b\n    return value + c"),
        "unexpected extract edit:\n{src2}"
    );
    update_doc_and_assert_clean(&client, &uri, 2, &src2);

    // 2. Collision-free extract (`val value = 10` exists -> must choose `value1`)
    let acts = request_extract(&client, 11, &uri, range_of(&src2, "x + 1"));
    let ext2 = find_action(&acts, "Extract local variable")
        .unwrap_or_else(|| panic!("expected `Extract local variable` for `x + 1`, got: {acts:?}"));
    let src3 = apply_edits(&src2, ext2.edit.as_ref().expect("edit"), &uri);
    assert!(
        src3.contains("val value1 = x + 1"),
        "expected collision-free name `value1`, got:\n{src3}"
    );
    update_doc_and_assert_clean(&client, &uri, 3, &src3);

    // 3. Soundness rejections:
    // - empty selection
    let p = position_of(&src3, "x + 2", 0);
    assert!(
        find_action(
            &request_extract(&client, 12, &uri, Range::new(p, p)),
            "Extract local variable"
        )
        .is_none(),
        "empty selection must not offer extract"
    );
    // - Unit-typed call `println("hi")`
    assert!(
        find_action(
            &request_extract(&client, 13, &uri, range_of(&src3, "println(\"hi\")")),
            "Extract local variable"
        )
        .is_none(),
        "Unit expression must not offer extract"
    );
    // - Entire initializer `x + 2` in `val y = x + 2`
    assert!(
        find_action(
            &request_extract(&client, 14, &uri, range_of(&src3, "x + 2")),
            "Extract local variable"
        )
        .is_none(),
        "entire local initializer must not offer extract"
    );
    // - Short-circuit null-guarded RHS `b.v > 0` in `b != null && b.v > 0`
    assert!(
        find_action(
            &request_extract(&client, 15, &uri, range_of(&src3, "b.v > 0")),
            "Extract local variable"
        )
        .is_none(),
        "short-circuit RHS depending on null guard must not offer extract"
    );
    // - Bare variable name `x` in `return x`
    let rx_start = position_of(&src3, "return x", 0);
    let bare_x = Range::new(
        Position::new(rx_start.line, rx_start.character + 7),
        Position::new(rx_start.line, rx_start.character + 8),
    );
    assert!(
        find_action(
            &request_extract(&client, 16, &uri, bare_x),
            "Extract local variable"
        )
        .is_none(),
        "bare variable name must not offer extract"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_933_if_else_and_when_branch_highlights() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));

    let uri: lsp_types::Uri = "file:///batch933_branch_hl/src/main.ko"
        .parse()
        .expect("uri");
    let src = "\
fun classify(x: Int, y: Int): Int {
    if (x < 0) {
        if (y < 0) {
            return -2
        }
        return -1
    } else if (x == 0) {
        return 0
    } else {
        return 1
    }
}

fun matchNested(a: Int, b: Boolean): Int {
    return when (a) {
        0 -> when (b) {
            true -> 10
            false -> 20
        }
        1 -> 30
        else -> 40
    }
}
";
    initialize_with_capabilities_and_options(
        &client,
        lsp_types::ClientCapabilities::default(),
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [{"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": src}]
        }}})),
    );
    let diag = receive_diagnostics(&client);
    assert!(
        diag.diagnostics.is_empty(),
        "init diag: {:?}",
        diag.diagnostics
    );

    let highlights_at = |req_id: i32, needle: &str, col_off: u32| -> Vec<DocumentHighlight> {
        let p = position_of(src, needle, 0);
        send_request(
            &client,
            RequestId::from(req_id),
            DocumentHighlightRequest::METHOD,
            serde_json::to_value(DocumentHighlightParams {
                text_document_position_params: TextDocumentPositionParams::new(
                    TextDocumentIdentifier::new(uri.clone()),
                    Position::new(p.line, p.character + col_off),
                ),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .expect("hl params"),
        );
        serde_json::from_value::<Option<Vec<DocumentHighlight>>>(
            receive_response(&client).response_result.expect("hl res"),
        )
        .expect("parse hl")
        .unwrap_or_default()
    };

    // 1. `if`/`else if`/`else` chain highlights exactly 4 tokens (outer if, else, if, else), excluding inner `if (y < 0)`
    let if_hls = highlights_at(20, "if (x < 0)", 1);
    let if_lines: Vec<u32> = if_hls.iter().map(|h| h.range.start.line).collect();
    let inner_if_line = position_of(src, "if (y < 0)", 0).line;
    assert_eq!(
        if_hls.len(),
        4,
        "expected 4 highlights for outer if/else-if/else chain, got: {if_hls:?}"
    );
    assert!(
        !if_lines.contains(&inner_if_line),
        "must not leak into inner nested `if (y < 0)`: {if_hls:?}"
    );

    // Clicking on final `else` produces the exact same 4 chain highlights
    let else_hls = highlights_at(21, "} else {\n        return 1", 3);
    assert_eq!(
        else_hls.len(),
        4,
        "clicking `else` should highlight full chain: {else_hls:?}"
    );

    // 2. Outer `when (a)` highlights `when`, 3 `->` arrows, and `else` = 5 highlights; excludes inner `when (b)`
    let when_hls = highlights_at(22, "when (a)", 1);
    let inner_when_line = position_of(src, "true -> 10", 0).line;
    assert_eq!(
        when_hls.len(),
        5,
        "expected 5 highlights (`when` + 3 `->` + `else`) for outer when, got: {when_hls:?}"
    );
    assert!(
        !when_hls
            .iter()
            .any(|h| h.range.start.line == inner_when_line),
        "outer `when` highlights must not leak into inner `when (b)`: {when_hls:?}"
    );

    // 3. Clicking `->` on `true -> 10` highlights inner `when (b)` + its 2 `->` arrows = 3 highlights
    let inner_arrow_hls = highlights_at(23, "true -> 10", 5);
    assert_eq!(
        inner_arrow_hls.len(),
        3,
        "expected 3 highlights (`when` + 2 `->`) for inner when, got: {inner_arrow_hls:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_934_multiline_method_chain_inlay_hints() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));

    let uri: lsp_types::Uri = "file:///batch934_chain_hints/src/main.ko"
        .parse()
        .expect("uri");
    let src = "\
class Label(val text: String) {
    fun size(): Int = 42
}

class Step(val n: Int) {
    fun label(): Label = Label(\"ok\")
}

class Seed(val init: Int) {
    fun next(): Step = Step(this.init + 1)
}

fun pipeline(seed: Seed): Int {
    val out: Int = seed
        .next()
        .label()
        .size()
    val oneLine: Int = seed.next().label().size()
    return out + oneLine
}
";
    initialize_with_capabilities_and_options(
        &client,
        lsp_types::ClientCapabilities::default(),
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [{"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": src}]
        }}})),
    );
    let diag = receive_diagnostics(&client);
    assert!(
        diag.diagnostics.is_empty(),
        "init diag: {:?}",
        diag.diagnostics
    );

    let line_count = src.lines().count() as u32;
    send_request(
        &client,
        RequestId::from(30),
        InlayHintRequest::METHOD,
        serde_json::to_value(InlayHintParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            range: Range::new(Position::new(0, 0), Position::new(line_count, 0)),
            work_done_progress_params: Default::default(),
        })
        .expect("ih params"),
    );
    let hints: Vec<InlayHint> = serde_json::from_value::<Option<Vec<InlayHint>>>(
        receive_response(&client).response_result.expect("ih res"),
    )
    .expect("parse ih")
    .unwrap_or_default();

    let next_line = position_of(src, ".next()\n", 0).line;
    let label_line = position_of(src, ".label()\n", 0).line;
    let size_line = position_of(src, ".size()\n", 0).line;
    let one_line = position_of(src, "val oneLine", 0).line;

    let label_str = |h: &InlayHint| match &h.label {
        InlayHintLabel::String(s) => s.clone(),
        InlayHintLabel::LabelParts(parts) => {
            parts.iter().map(|p| p.value.as_str()).collect::<String>()
        }
    };

    assert!(
        hints.iter().any(|h| h.position.line == next_line
            && h.kind == Some(InlayHintKind::TYPE)
            && label_str(h).contains("Step")),
        "expected `: Step` chain hint on `.next()` line {next_line}, got: {hints:?}"
    );
    assert!(
        hints.iter().any(|h| h.position.line == label_line
            && h.kind == Some(InlayHintKind::TYPE)
            && label_str(h).contains("Label")),
        "expected `: Label` chain hint on `.label()` line {label_line}, got: {hints:?}"
    );
    assert!(
        hints.iter().any(|h| h.position.line == size_line
            && h.kind == Some(InlayHintKind::TYPE)
            && label_str(h).contains("Int")),
        "expected `: Int` chain hint on `.size()` line {size_line}, got: {hints:?}"
    );
    assert!(
        !hints.iter().any(|h| h.position.line == one_line),
        "single-line chain must not emit chain hints on line {one_line}, got: {hints:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
