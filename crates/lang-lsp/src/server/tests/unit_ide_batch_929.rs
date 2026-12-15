//! SPEC-0392 §929–§931 回归测试：
//! - §929: 函数体形态互转（`Convert to expression body` ↔ `Convert to block body`，支持 `Unit` 函数、保留注释不丢弃）
//! - §930: 语义安全的 `Inline local variable`（`REFACTOR_INLINE`，优先级自动括号、拒绝 `var`/可变依赖/多次副作用调用/循环捕获/变量遮蔽/未使用变量）
//! - §931: 语义安全的 `Remove redundant 'else'`（`then` 必然退出时展平 `else` 或 `else if`，拒绝值表达式/非终止 `then`/外层 `else if`/作用域变量名冲突）

use lsp_types::{
    CodeActionClientCapabilities, CodeActionContext, CodeActionKind, CodeActionLiteralSupport,
    CodeActionOrCommand, CodeActionParams, CodeActionProviderCapability, CodeActionResponse, Range,
    TextDocumentClientCapabilities, TextEdit, WorkspaceEdit, request::CodeActionRequest,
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

fn request_actions(
    client: &Connection,
    req_id: i32,
    uri: &lsp_types::Uri,
    src: &str,
    needle: &str,
    only: Option<Vec<CodeActionKind>>,
) -> CodeActionResponse {
    let p = position_of(src, needle, 0);
    send_request(
        client,
        RequestId::from(req_id),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            range: Range::new(p, p),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only,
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

fn find_action<'a>(
    actions: &'a CodeActionResponse,
    title: &str,
) -> Option<&'a lsp_types::CodeAction> {
    actions.iter().find_map(|a| match a {
        CodeActionOrCommand::CodeAction(ca) if ca.title == title => Some(ca),
        _ => None,
    })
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
        "expected 0 diagnostics after refactor, got: {:?}\nsource:\n{text}",
        diag.diagnostics
    );
}

#[test]
fn spec_0392_929_convert_between_block_and_expression_body() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));

    let uri: lsp_types::Uri = "file:///batch929_fn_body/src/main.ko".parse().expect("uri");
    let src = "\
fun square(x: Int): Int {
    return x * x
}

fun double(x: Int): Int = x + x

fun greet(msg: String): Unit = println(msg)

fun multi(x: Int): Int {
    val y = x + 1
    return y
}

fun commented(x: Int): Int {
    // preserve comment
    return x
}
";
    initialize_with_capabilities_and_options(
        &client,
        caps_with_code_actions(),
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

    // 1. Block -> Expression (`square`)
    let acts = request_actions(
        &client,
        10,
        &uri,
        src,
        "return x * x",
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let to_expr = find_action(&acts, "Convert to expression body")
        .unwrap_or_else(|| panic!("expected `Convert to expression body`, got: {acts:?}"));
    let src2 = apply_edits(src, to_expr.edit.as_ref().expect("edit"), &uri);
    assert!(
        src2.contains("fun square(x: Int): Int = x * x"),
        "unexpected expression body conversion:\n{src2}"
    );
    update_doc_and_assert_clean(&client, &uri, 2, &src2);

    // 2. Expression -> Block (`double`, non-Unit -> inserts `return`)
    let acts = request_actions(
        &client,
        11,
        &uri,
        &src2,
        "= x + x",
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let to_block = find_action(&acts, "Convert to block body")
        .unwrap_or_else(|| panic!("expected `Convert to block body`, got: {acts:?}"));
    let src3 = apply_edits(&src2, to_block.edit.as_ref().expect("edit"), &uri);
    assert!(
        src3.contains("fun double(x: Int): Int {\n    return x + x\n}"),
        "unexpected block body conversion:\n{src3}"
    );
    update_doc_and_assert_clean(&client, &uri, 3, &src3);

    // 3. Expression -> Block (`greet`, Unit -> no `return`)
    let acts = request_actions(
        &client,
        12,
        &uri,
        &src3,
        "= println(msg)",
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let to_unit_block = find_action(&acts, "Convert to block body")
        .unwrap_or_else(|| panic!("expected `Convert to block body` for Unit fn, got: {acts:?}"));
    let src4 = apply_edits(&src3, to_unit_block.edit.as_ref().expect("edit"), &uri);
    assert!(
        src4.contains("fun greet(msg: String): Unit {\n    println(msg)\n}"),
        "unexpected Unit block body conversion:\n{src4}"
    );
    update_doc_and_assert_clean(&client, &uri, 4, &src4);

    // 4. Multi-statement & commented blocks must NOT offer `Convert to expression body`.
    let multi_acts = request_actions(
        &client,
        13,
        &uri,
        &src4,
        "return y",
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    assert!(
        find_action(&multi_acts, "Convert to expression body").is_none(),
        "multi-statement function must not convert to expression body"
    );
    let comment_acts = request_actions(
        &client,
        14,
        &uri,
        &src4,
        "return x\n}",
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    assert!(
        find_action(&comment_acts, "Convert to expression body").is_none(),
        "commented block must not silently drop comments"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_930_inline_local_variable() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));

    let uri: lsp_types::Uri = "file:///batch930_inline_val/src/main.ko"
        .parse()
        .expect("uri");
    let src = "\
fun compute(n: Int): Int = n * 3

fun okPrecedence(a: Int, b: Int): Int {
    val sum = a + b
    return sum * 2
}

fun okPureMulti(x: Int): Int {
    val inc = x + 1
    return inc + inc
}

fun rejectMutable(a: Int): Int {
    var m = a + 1
    return m
}

fun rejectMutatedDep(): Int {
    var counter = 0
    val snap = counter + 1
    counter = 10
    return snap
}

fun rejectMultiCall(a: Int): Int {
    val once = compute(a)
    return once + once
}

fun rejectLoopCall(a: Int, nums: List<Int>): Int {
    val cached = compute(a)
    var total = 0
    for (i in nums) {
        total = total + cached + i
    }
    return total
}

fun rejectShadowed(a: Int, flag: Boolean): Int {
    val shifted = a + 1
    if (flag) {
        val a = 99
        return shifted + a
    }
    return 0
}

fun rejectUnused(): Int {
    val dead = 42
    return 0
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
                kinds.contains(&CodeActionKind::REFACTOR_INLINE),
                "capabilities should advertise REFACTOR_INLINE, got: {kinds:?}"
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

    // 1. Precedence-preserving single-use inline (`val sum = a + b` -> `return (a + b) * 2`)
    let acts = request_actions(
        &client,
        20,
        &uri,
        src,
        "val sum = a + b",
        Some(vec![CodeActionKind::REFACTOR_INLINE]),
    );
    let inline_sum = find_action(&acts, "Inline local variable")
        .unwrap_or_else(|| panic!("expected `Inline local variable` for `sum`, got: {acts:?}"));
    let src2 = apply_edits(src, inline_sum.edit.as_ref().expect("edit"), &uri);
    assert!(
        !src2.contains("val sum =") && src2.contains("return (a + b) * 2"),
        "expected parenthesized inline for `sum`, got:\n{src2}"
    );
    update_doc_and_assert_clean(&client, &uri, 2, &src2);

    // 2. Pure multi-use inline (`val inc = x + 1`)
    let acts = request_actions(
        &client,
        21,
        &uri,
        &src2,
        "val inc = x + 1",
        Some(vec![CodeActionKind::REFACTOR_INLINE]),
    );
    let inline_inc = find_action(&acts, "Inline local variable")
        .unwrap_or_else(|| panic!("expected `Inline local variable` for `inc`, got: {acts:?}"));
    let src3 = apply_edits(&src2, inline_inc.edit.as_ref().expect("edit"), &uri);
    assert!(
        !src3.contains("val inc ="),
        "expected `val inc` removed:\n{src3}"
    );
    update_doc_and_assert_clean(&client, &uri, 3, &src3);

    // 3. Soundness rejections
    for (req_id, needle) in [
        (22, "var m = a + 1"),
        (23, "val snap = counter + 1"),
        (24, "val once = compute(a)"),
        (25, "val cached = compute(a)"),
        (26, "val shifted = a + 1"),
        (27, "val dead = 42"),
    ] {
        let rej = request_actions(
            &client,
            req_id,
            &uri,
            &src3,
            needle,
            Some(vec![CodeActionKind::REFACTOR_INLINE]),
        );
        assert!(
            find_action(&rej, "Inline local variable").is_none(),
            "must NOT offer `Inline local variable` on `{needle}`, got: {rej:?}"
        );
    }

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_931_remove_redundant_else() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));

    let uri: lsp_types::Uri = "file:///batch931_redundant_else/src/main.ko"
        .parse()
        .expect("uri");
    let src = "\
fun clamp(x: Int): Int {
    if (x < 0) {
        return 0
    } else {
        val doubled = x * 2
        return doubled
    }
}

fun sign(x: Int): Int {
    if (x < 0) {
        return -1
    } else if (x == 0) {
        return 0
    } else {
        return 1
    }
}

fun valueExpr(flag: Boolean): Int {
    val r = if (flag) {
        1
    } else {
        2
    }
    return r
}

fun nonExiting(flag: Boolean): Int {
    var total = 0
    if (flag) {
        total = 1
    } else {
        total = 2
    }
    return total
}

fun collidingScope(flag: Boolean): Int {
    if (flag) {
        return 0
    } else {
        val z = 1
        val _ignored = z
    }
    val z = 2
    return z
}
";
    initialize_with_capabilities_and_options(
        &client,
        caps_with_code_actions(),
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

    // 1. Unwrap redundant `else { ... }` in `clamp`
    let acts = request_actions(
        &client,
        30,
        &uri,
        src,
        "else {\n        val doubled",
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let fix1 = find_action(&acts, "Remove redundant 'else'")
        .unwrap_or_else(|| panic!("expected `Remove redundant 'else'` in clamp, got: {acts:?}"));
    let src2 = apply_edits(src, fix1.edit.as_ref().expect("edit"), &uri);
    assert!(
        src2.contains(
            "    if (x < 0) {\n        return 0\n    }\n    val doubled = x * 2\n    return doubled"
        ),
        "unexpected unwrap in clamp:\n{src2}"
    );
    update_doc_and_assert_clean(&client, &uri, 2, &src2);

    // 2. Inner `else if (x == 0)` must NOT offer `Remove redundant 'else'` while attached to outer `else`
    let inner_acts = request_actions(
        &client,
        31,
        &uri,
        &src2,
        "else {\n        return 1",
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    assert!(
        find_action(&inner_acts, "Remove redundant 'else'").is_none(),
        "nested `else if` must not flatten its own `else` while still chained to outer `if`: {inner_acts:?}"
    );

    // 3. Outer `if (x < 0)` in `sign` -> turns `else if` into standalone `if`
    let outer_acts = request_actions(
        &client,
        32,
        &uri,
        &src2,
        "else if (x == 0)",
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let fix2 = find_action(&outer_acts, "Remove redundant 'else'").unwrap_or_else(|| {
        panic!("expected `Remove redundant 'else'` on outer if, got: {outer_acts:?}")
    });
    let src3 = apply_edits(&src2, fix2.edit.as_ref().expect("edit"), &uri);
    assert!(
        src3.contains("    if (x < 0) {\n        return -1\n    }\n    if (x == 0) {"),
        "unexpected `else if` unwrap:\n{src3}"
    );
    update_doc_and_assert_clean(&client, &uri, 3, &src3);

    // 4. Soundness rejections: value-context `if`, non-exiting `then`, scope collision
    for (req_id, needle) in [
        (33, "val r = if (flag)"),
        (34, "total = 1"),
        (35, "val _ignored = z"),
    ] {
        let rej = request_actions(
            &client,
            req_id,
            &uri,
            &src3,
            needle,
            Some(vec![CodeActionKind::REFACTOR_REWRITE]),
        );
        assert!(
            find_action(&rej, "Remove redundant 'else'").is_none(),
            "must NOT offer `Remove redundant 'else'` at `{needle}`, got: {rej:?}"
        );
    }

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
