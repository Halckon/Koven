//! PR #837 源码审阅回归测试：
//! 1. `Flip '<op>'`：按优先级补括号（`5 / 2 * 3` -> `3 * (5 / 2)`、`10 - 3 + 2` -> `2 + (10 - 3)`），
//!    并拒绝无法证明无副作用/无陷阱的操作数（`false && probe()`、`f() + g()`、`b != 0 && a / b > 1`、索引与 `!!`）。
//! 2. `Convert 'if' to 'when'`：超过 64 个分支时拒绝提供该动作（绝不截断第 65 分支与最终 `else`），
//!    同时验证恰好 64 分支 + `else` 可完整无损转换并通过复检。

use super::*;
use lsp_types::{
    ClientCapabilities, CodeActionClientCapabilities, CodeActionContext, CodeActionKind,
    CodeActionLiteralSupport, CodeActionOrCommand, CodeActionParams, CodeActionResponse,
    CodeActionTriggerKind, DidChangeTextDocumentParams, Range, TextDocumentClientCapabilities,
    TextDocumentContentChangeEvent, TextDocumentIdentifier, TextEdit, Uri,
    VersionedTextDocumentIdentifier, WorkspaceEdit, notification::DidChangeTextDocument,
    request::CodeActionRequest,
};

pub(super) fn spawn_server() -> (Connection, thread::JoinHandle<()>) {
    let (client, server) = Connection::memory();
    let handle = thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(move || {
            run(server).expect("server exit");
        })
        .expect("spawn server thread");
    (client, handle)
}

pub(super) fn shutdown_server(client: &Connection, handle: thread::JoinHandle<()>) {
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

pub(super) fn test_uri(name: &str) -> Uri {
    format!("file:///pr837/{name}").parse().expect("uri")
}

pub(super) fn initialize_server(client: &Connection) -> InitializeResult {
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

pub(super) fn open_doc(
    client: &Connection,
    uri: &Uri,
    text: &str,
) -> lsp_types::PublishDiagnosticsParams {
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

pub(super) fn change_doc(
    client: &Connection,
    uri: &Uri,
    version: i32,
    text: &str,
) -> lsp_types::PublishDiagnosticsParams {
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

pub(super) fn request_code_actions(
    client: &Connection,
    id: i32,
    uri: &Uri,
    range: Range,
    only: Option<Vec<CodeActionKind>>,
) -> Vec<lsp_types::CodeAction> {
    client
        .sender
        .send(Message::Request(Request {
            id: RequestId::from(id),
            method: CodeActionRequest::METHOD.to_owned(),
            params: serde_json::to_value(CodeActionParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                range,
                context: CodeActionContext {
                    diagnostics: Vec::new(),
                    only,
                    trigger_kind: Some(CodeActionTriggerKind::INVOKED),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .expect("code action params"),
        }))
        .expect("send codeAction");
    let Message::Response(response) = client
        .receiver
        .recv_timeout(TIMEOUT)
        .expect("codeAction resp")
    else {
        panic!("expected codeAction response");
    };
    let parsed: Option<CodeActionResponse> =
        serde_json::from_value(response.response_result.expect("codeAction result"))
            .expect("codeAction typed");
    parsed
        .unwrap_or_default()
        .into_iter()
        .filter_map(|item| match item {
            CodeActionOrCommand::CodeAction(ca) => Some(ca),
            CodeActionOrCommand::Command(_) => None,
        })
        .collect()
}

fn pos_of(text: &str, needle: &str, occurrence: usize) -> Position {
    let byte = text
        .match_indices(needle)
        .nth(occurrence)
        .map(|(i, _)| i)
        .unwrap_or_else(|| panic!("needle {needle:?} #{occurrence} not found in:\n{text}"));
    byte_to_position(text, byte)
}

fn byte_to_position(text: &str, byte_offset: usize) -> Position {
    let prefix = &text[..byte_offset];
    let line = prefix.matches('\n').count() as u32;
    let line_start = prefix.rfind('\n').map_or(0, |i| i + 1);
    let character = text[line_start..byte_offset].encode_utf16().count() as u32;
    Position::new(line, character)
}

fn position_to_byte(text: &str, pos: Position) -> usize {
    let mut line = 0u32;
    let mut line_start = 0usize;
    for (idx, ch) in text.char_indices() {
        if line == pos.line {
            break;
        }
        if ch == '\n' {
            line += 1;
            line_start = idx + 1;
        }
    }
    let rest = &text[line_start..];
    let mut utf16 = 0u32;
    for (rel, ch) in rest.char_indices() {
        if utf16 >= pos.character {
            return line_start + rel;
        }
        utf16 += ch.len_utf16() as u32;
    }
    line_start + rest.len()
}

fn apply_workspace_edit(text: &str, edit: &WorkspaceEdit) -> String {
    let mut edits: Vec<TextEdit> = Vec::new();
    if let Some(changes) = &edit.changes {
        for list in changes.values() {
            edits.extend(list.iter().cloned());
        }
    }
    if let Some(lsp_types::DocumentChanges::Edits(doc_edits)) = &edit.document_changes {
        for doc_edit in doc_edits {
            for e in &doc_edit.edits {
                if let lsp_types::OneOf::Left(te) = e {
                    edits.push(te.clone());
                }
            }
        }
    }
    let mut spans: Vec<(usize, usize, String)> = edits
        .into_iter()
        .map(|te| {
            (
                position_to_byte(text, te.range.start),
                position_to_byte(text, te.range.end),
                te.new_text,
            )
        })
        .collect();
    spans.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    let mut out = text.to_owned();
    for (start, end, new_text) in spans {
        out.replace_range(start..end, &new_text);
    }
    out
}

#[test]
fn pr837_flip_binary_precedence_and_purity_guards() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. Precedence preservation: `5 / 2 * 3` must become `3 * (5 / 2)`, NOT `3 * 5 / 2`.
    let src_prec = "\
fun math(a: Int, b: Int, c: Int): Int {
    val x = 5 / 2 * 3
    val y = 10 - 3 + 2
    val z = a * b + c
    return x + y + z
}
";
    let uri_prec = test_uri("flip_prec.ko");
    let d_prec = open_doc(&client, &uri_prec, src_prec);
    assert!(d_prec.diagnostics.is_empty(), "{:?}", d_prec.diagnostics);

    let mul_pos = pos_of(src_prec, "* 3", 0);
    let acts_mul = request_code_actions(
        &client,
        10,
        &uri_prec,
        Range::new(mul_pos, mul_pos),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let flip_mul = acts_mul
        .iter()
        .find(|a| a.title == "Flip '*'")
        .unwrap_or_else(|| {
            panic!(
                "expected Flip '*' on pure 5 / 2 * 3, got: {:?}",
                acts_mul.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let upd_mul = apply_workspace_edit(src_prec, flip_mul.edit.as_ref().expect("edit"));
    assert!(
        upd_mul.contains("val x = 3 * (5 / 2)"),
        "expected parenthesized 3 * (5 / 2) to preserve integer result 6:\n{upd_mul}"
    );
    let after_mul = change_doc(&client, &uri_prec, 2, &upd_mul);
    assert!(
        after_mul.diagnostics.is_empty(),
        "expected 0 diagnostics:\n{upd_mul}\n{:?}",
        after_mul.diagnostics
    );

    // `10 - 3 + 2` -> `2 + (10 - 3)`
    let _ = change_doc(&client, &uri_prec, 3, src_prec);
    let add1_pos = pos_of(src_prec, "+ 2", 0);
    let acts_add1 = request_code_actions(
        &client,
        11,
        &uri_prec,
        Range::new(add1_pos, add1_pos),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let flip_add1 = acts_add1
        .iter()
        .find(|a| a.title == "Flip '+'")
        .expect("expected Flip '+' on 10 - 3 + 2");
    let upd_add1 = apply_workspace_edit(src_prec, flip_add1.edit.as_ref().expect("edit"));
    assert!(
        upd_add1.contains("val y = 2 + (10 - 3)"),
        "expected parenthesized 2 + (10 - 3):\n{upd_add1}"
    );
    let after_add1 = change_doc(&client, &uri_prec, 4, &upd_add1);
    assert!(
        after_add1.diagnostics.is_empty(),
        "{:?}",
        after_add1.diagnostics
    );

    // Higher-precedence child `a * b + c` -> `c + a * b` (no extra parens needed).
    let _ = change_doc(&client, &uri_prec, 5, src_prec);
    let add2_pos = pos_of(src_prec, "+ c", 0);
    let acts_add2 = request_code_actions(
        &client,
        12,
        &uri_prec,
        Range::new(add2_pos, add2_pos),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let flip_add2 = acts_add2
        .iter()
        .find(|a| a.title == "Flip '+'")
        .expect("expected Flip '+' on a * b + c");
    let upd_add2 = apply_workspace_edit(src_prec, flip_add2.edit.as_ref().expect("edit"));
    assert!(
        upd_add2.contains("val z = c + a * b"),
        "expected c + a * b without redundant parens:\n{upd_add2}"
    );
    let after_add2 = change_doc(&client, &uri_prec, 6, &upd_add2);
    assert!(
        after_add2.diagnostics.is_empty(),
        "{:?}",
        after_add2.diagnostics
    );

    // 2. Evaluation behavior / short-circuiting / trap guards.
    let src_impure = "\
fun probe(): Boolean = true
fun side(n: Int): Int = n + 1
fun guards(a: Int, b: Int, p: Int?, xs: List<Int>, i: Int, f1: Boolean, f2: Boolean): Boolean {
    val c1 = false && probe()
    val c2 = probe() || true
    val c3 = side(1) + side(2)
    val c4 = b != 0 && a / b > 1
    val c5 = i >= 0 && xs[i] == 0
    val c6 = f1 && p!! > 0
    val pureOk = f1 && f2
    return c1 || c2 || c3 > 0 || c4 || c5 || c6 || pureOk
}
";
    let uri_impure = test_uri("flip_purity_guards.ko");
    let d_impure = open_doc(&client, &uri_impure, src_impure);
    assert!(
        d_impure.diagnostics.is_empty(),
        "{:?}",
        d_impure.diagnostics
    );

    for (req_id, needle, label) in [
        (20, "&& probe()", "false && probe()"),
        (21, "|| true", "probe() || true"),
        (22, "+ side(2)", "side(1) + side(2)"),
        (23, "&& a / b", "b != 0 && a / b > 1"),
        (24, "&& xs[i]", "i >= 0 && xs[i] == 0"),
        (25, "&& p!!", "p != null && p!! > 0"),
    ] {
        let pos = pos_of(src_impure, needle, 0);
        let acts = request_code_actions(
            &client,
            req_id,
            &uri_impure,
            Range::new(pos, pos),
            Some(vec![CodeActionKind::REFACTOR_REWRITE]),
        );
        assert!(
            !acts.iter().any(|a| a.title.starts_with("Flip ")),
            "must NOT offer Flip for impure/trapping {label}, got: {:?}",
            acts.iter().map(|a| &a.title).collect::<Vec<_>>()
        );
    }

    // Pure `f1 && f2` IS safe to flip.
    let pure_pos = pos_of(src_impure, "&& f2", 0);
    let acts_pure = request_code_actions(
        &client,
        26,
        &uri_impure,
        Range::new(pure_pos, pure_pos),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let flip_pure = acts_pure
        .iter()
        .find(|a| a.title == "Flip '&&'")
        .unwrap_or_else(|| {
            panic!(
                "expected Flip '&&' on pure f1 && f2, got: {:?}",
                acts_pure.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let upd_pure = apply_workspace_edit(src_impure, flip_pure.edit.as_ref().expect("edit"));
    assert!(
        upd_pure.contains("val pureOk = f2 && f1"),
        "expected f2 && f1:\n{upd_pure}"
    );
    let after_pure = change_doc(&client, &uri_impure, 2, &upd_pure);
    assert!(
        after_pure.diagnostics.is_empty(),
        "{:?}",
        after_pure.diagnostics
    );

    shutdown_server(&client, handle);
}

fn build_if_chain_source(branch_count: usize) -> String {
    let mut s = String::from("fun classify(x: Int): Int {\n    return ");
    for i in 0..branch_count {
        if i == 0 {
            s.push_str(&format!("if (x == {i}) {{\n        {i}\n    }}"));
        } else {
            s.push_str(&format!(" else if (x == {i}) {{\n        {i}\n    }}"));
        }
    }
    s.push_str(" else {\n        -1\n    }\n}\n");
    s
}

#[test]
fn pr837_if_to_when_64_branch_cap_does_not_truncate() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. 65 `if`/`else if` branches + final `else`: exceeds 64-branch cap -> MUST NOT offer action.
    let src_65 = build_if_chain_source(65);
    let uri_65 = test_uri("if_chain_65.ko");
    let d_65 = open_doc(&client, &uri_65, &src_65);
    assert!(d_65.diagnostics.is_empty(), "{:?}", d_65.diagnostics);

    let pos_65 = pos_of(&src_65, "if (x == 0)", 0);
    let acts_65 = request_code_actions(
        &client,
        30,
        &uri_65,
        Range::new(pos_65, pos_65),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    assert!(
        !acts_65.iter().any(|a| a.title == "Convert 'if' to 'when'"),
        "must NOT offer Convert 'if' to 'when' when branch count exceeds 64 cap: {:?}",
        acts_65.iter().map(|a| &a.title).collect::<Vec<_>>()
    );

    // 2. Exactly 64 `if`/`else if` branches + final `else`: within cap -> converts losslessly.
    let src_64 = build_if_chain_source(64);
    let uri_64 = test_uri("if_chain_64.ko");
    let d_64 = open_doc(&client, &uri_64, &src_64);
    assert!(d_64.diagnostics.is_empty(), "{:?}", d_64.diagnostics);

    let pos_64 = pos_of(&src_64, "if (x == 0)", 0);
    let acts_64 = request_code_actions(
        &client,
        31,
        &uri_64,
        Range::new(pos_64, pos_64),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let conv_64 = acts_64
        .iter()
        .find(|a| a.title == "Convert 'if' to 'when'")
        .unwrap_or_else(|| {
            panic!(
                "expected Convert 'if' to 'when' on 64-branch chain, got: {:?}",
                acts_64.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let upd_64 = apply_workspace_edit(&src_64, conv_64.edit.as_ref().expect("edit"));
    assert!(
        upd_64.contains("when (x)")
            && upd_64.contains("0 -> 0")
            && upd_64.contains("63 -> 63")
            && upd_64.contains("else -> -1"),
        "expected all 64 branches + else preserved:\n{upd_64}"
    );
    let after_64 = change_doc(&client, &uri_64, 2, &upd_64);
    assert!(
        after_64.diagnostics.is_empty(),
        "expected 0 diagnostics after lossless 64-branch conversion: {:?}",
        after_64.diagnostics
    );

    shutdown_server(&client, handle);
}

#[test]
fn pr837_flip_logical_guards_null_and_type_narrowing() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    let src = "\
class Box(val v: Int)
enum class Maybe {
    None,
    Some(x: Int)
}
fun narrowingGuards(a: Box?, b: Box?, e: Maybe, flag: Boolean): Boolean {
    val n1 = b != null && b.v > 0
    val n2 = null != b && b.v > 0
    val n3 = b == null || b.v > 0
    val n4 = !(b == null) && b.v > 0
    val n5 = (b != null && flag) && b.v > 0
    val t1 = b is Box && b.v > 0
    val t2 = b !is Box || b.v > 0
    val t3 = e is Maybe.Some && e.x > 0
    val t4 = e !is Maybe.Some || e.x > 0
    val rev = b?.v == 1 && b != null
    val indep = a != null && b != null
    return n1 || n2 || n3 || n4 || n5 || t1 || t2 || t3 || t4 || rev || indep
}
";
    let uri = test_uri("flip_narrowing_guards.ko");
    let d_init = open_doc(&client, &uri, src);
    assert!(
        d_init.diagnostics.is_empty(),
        "seed narrowing cases must type-check cleanly: {:?}",
        d_init.diagnostics
    );

    for (req_id, needle, label) in [
        (40, "b != null && b.v", "b != null && b.v > 0"),
        (41, "null != b && b.v", "null != b && b.v > 0"),
        (42, "b == null || b.v", "b == null || b.v > 0"),
        (43, "!(b == null) && b.v", "!(b == null) && b.v > 0"),
        (44, "flag) && b.v", "(b != null && flag) && b.v > 0"),
        (45, "b is Box && b.v", "b is Box && b.v > 0"),
        (46, "b !is Box || b.v", "b !is Box || b.v > 0"),
        (47, "e is Maybe.Some && e.x", "e is Maybe.Some && e.x > 0"),
        (48, "e !is Maybe.Some || e.x", "e !is Maybe.Some || e.x > 0"),
        (49, "b?.v == 1 && b != null", "b?.v == 1 && b != null"),
    ] {
        // Place cursor directly on the `&&` or `||` operator token.
        let op_offset = needle
            .find("&&")
            .or_else(|| needle.find("||"))
            .expect("logical op in needle");
        let base = pos_of(src, needle, 0);
        let pos = Position::new(base.line, base.character + op_offset as u32);
        let acts = request_code_actions(
            &client,
            req_id,
            &uri,
            Range::new(pos, pos),
            Some(vec![CodeActionKind::REFACTOR_REWRITE]),
        );
        assert!(
            !acts
                .iter()
                .any(|a| a.title == "Flip '&&'" || a.title == "Flip '||'"),
            "must NOT offer logical Flip when narrowing/null-check depends on operand order ({label}), got: {:?}",
            acts.iter().map(|a| &a.title).collect::<Vec<_>>()
        );
    }

    // Independent null checks `a != null && b != null` have no cross-operand narrowing dependency.
    let indep_base = pos_of(src, "a != null && b != null", 0);
    let indep_pos = Position::new(indep_base.line, indep_base.character + 10);
    let acts_indep = request_code_actions(
        &client,
        50,
        &uri,
        Range::new(indep_pos, indep_pos),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let flip_indep = acts_indep
        .iter()
        .find(|a| a.title == "Flip '&&'")
        .unwrap_or_else(|| {
            panic!(
                "expected Flip '&&' on independent `a != null && b != null`, got: {:?}",
                acts_indep.iter().map(|a| &a.title).collect::<Vec<_>>()
            )
        });
    let upd_indep = apply_workspace_edit(src, flip_indep.edit.as_ref().expect("edit"));
    assert!(
        upd_indep.contains("val indep = b != null && a != null"),
        "expected flipped independent null checks:\n{upd_indep}"
    );
    let after_indep = change_doc(&client, &uri, 2, &upd_indep);
    assert!(
        after_indep.diagnostics.is_empty(),
        "flipped independent null checks must compile cleanly: {:?}",
        after_indep.diagnostics
    );

    shutdown_server(&client, handle);
}

#[test]
fn pr837_soundness_audit_guards_compile_safety() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1..5 & 7..8: Negative guards — each case must compile cleanly initially and MUST NOT offer the unsafe refactor.
    let neg_cases: &[(&str, &str, &str, usize, &str)] = &[
        (
            "if_to_when_narrow.ko",
            "class Box(val v: Int)\nfun f(b: Box?): Int {\n    if (b == null) {\n        return 0\n    } else if (b.v > 0) {\n        return b.v\n    } else {\n        return -1\n    }\n}\n",
            "if (b == null)",
            0,
            "Convert 'if' to 'when'",
        ),
        (
            "safe_call_elvis.ko",
            "class Box(val v: Int)\nfun f(b: Box): Int = b?.v ?: 0\n",
            "?.",
            0,
            "Replace unnecessary '?.' with '.'",
        ),
        (
            "safe_call_untyped_var.ko",
            "class Box(val v: Int)\nfun f(b: Box) {\n    var x = b?.v\n    x = null\n}\n",
            "?.",
            0,
            "Replace unnecessary '?.' with '.'",
        ),
        (
            "lift_ret_non_exh_when.ko",
            "fun pick(x: Int): Int {\n    when (x) {\n        1 -> return 10\n        2 -> return 20\n    }\n    return 30\n}\n",
            "when (x)",
            0,
            "Lift 'return' out of 'when'",
        ),
        (
            "when_to_if_enum_no_else.ko",
            "enum class Color { Red, Blue }\nfun code(c: Color): Int = when (c) {\n    Color.Red -> 1\n    Color.Blue -> 2\n}\n",
            "when (c)",
            0,
            "Convert 'when' to 'if'",
        ),
        (
            "when_to_if_bool_no_else.ko",
            "fun pick(b: Boolean): Int = when (b) {\n    true -> 1\n    false -> 2\n}\n",
            "when (b)",
            0,
            "Convert 'when' to 'if'",
        ),
        (
            "unit_expr_nonunit.ko",
            "fun compute(): Int = 42\nfun run(): Unit {\n    compute()\n}\n",
            "compute()",
            0,
            "Convert to expression body",
        ),
        (
            "unit_expr_if_no_else.ko",
            "fun nop(): Unit {}\nfun run(flag: Boolean): Unit {\n    if (flag) {\n        nop()\n    }\n}\n",
            "if (flag)",
            0,
            "Convert to expression body",
        ),
        (
            "unit_expr_when_no_else.ko",
            "fun nop(): Unit {}\nfun run(x: Int): Unit {\n    when (x) {\n        1 -> nop()\n    }\n}\n",
            "when (x)",
            0,
            "Convert to expression body",
        ),
        (
            "parens_return_glue.ko",
            "fun f(x: Int): Int {\n    return(x)\n}\n",
            "(x)",
            0,
            "Remove redundant parentheses",
        ),
        (
            "parens_for_in_glue.ko",
            "fun f(xs: List<Int>) {\n    for (x in(xs)) {\n    }\n}\n",
            "(xs)",
            0,
            "Remove redundant parentheses",
        ),
        (
            "parens_double_assoc.ko",
            "fun f(a: Double, b: Double, c: Double): Double = a + (b + c)\n",
            "(b + c)",
            0,
            "Remove redundant parentheses",
        ),
        (
            "lift_assign_local_only.ko",
            "fun f(flag: Boolean) {\n    if (flag) {\n        var x = 1\n        x = 2\n    } else {\n        var x = 3\n        x = 4\n    }\n}\n",
            "if (flag)",
            0,
            "Lift assignment out of 'if'",
        ),
        (
            "lift_assign_shadowing.ko",
            "fun f(flag: Boolean): Int {\n    var x = 0\n    if (flag) {\n        var x = 10\n        x = 20\n    } else {\n        x = 30\n    }\n    return x\n}\n",
            "if (flag)",
            0,
            "Lift assignment out of 'if'",
        ),
        (
            "lift_assign_recv_rebind.ko",
            "class Box(var v: Int)\nfun f(flag: Boolean) {\n    var b = Box(0)\n    if (flag) {\n        b = Box(1)\n        b.v = 2\n    } else {\n        b.v = 3\n    }\n}\n",
            "if (flag)",
            0,
            "Lift assignment out of 'if'",
        ),
    ];

    let mut req_id = 60i32;
    for &(name, src, needle, occ, forbidden_title) in neg_cases {
        let uri = test_uri(name);
        let d0 = open_doc(&client, &uri, src);
        assert!(
            d0.diagnostics.is_empty(),
            "{name}: seed must be clean, got: {:?}",
            d0.diagnostics
        );
        let pos = pos_of(src, needle, occ);
        let acts = request_code_actions(
            &client,
            req_id,
            &uri,
            Range::new(pos, pos),
            Some(vec![CodeActionKind::REFACTOR_REWRITE]),
        );
        req_id += 1;
        assert!(
            !acts.iter().any(|a| a.title == forbidden_title),
            "{name}: must NOT offer {forbidden_title:?}, got: {:?}",
            acts.iter().map(|a| &a.title).collect::<Vec<_>>()
        );
    }

    // Positive soundness checks: precedence-preserving rewrites & float NaN negation must compile with 0 diagnostics.
    let pos_cases: &[(&str, &str, &str, usize, &str, &str)] = &[
        (
            "elvis_to_if_eq_parens.ko",
            "fun f(x: Int?): Boolean = x ?: 0 == 0\n",
            "?:",
            0,
            "Convert '?:' to 'if'",
            "(if (x != null) x else 0) == 0",
        ),
        (
            "if_to_elvis_cmp_parens.ko",
            "fun f(a: Boolean?, x: Int): Boolean = if (a != null) a else x > 0\n",
            "if (a != null)",
            0,
            "Convert 'if' to '?:'",
            "a ?: (x > 0)",
        ),
        (
            "if_to_elvis_or_parens.ko",
            "fun f(a: Boolean?, b: Boolean, c: Boolean): Boolean = if (a != null) a else b || c\n",
            "if (a != null)",
            0,
            "Convert 'if' to '?:'",
            "a ?: (b || c)",
        ),
        (
            "bool_paren_or_and.ko",
            "fun f(a: Boolean, b: Boolean, c: Boolean): Boolean = ((a) || (b)) == true && c\n",
            "== true",
            0,
            "Simplify boolean expression",
            "((a) || (b)) && c",
        ),
        (
            "bool_nospace_or_and.ko",
            "fun f(a: Boolean, b: Boolean, c: Boolean): Boolean = (a||b) == true && c\n",
            "== true",
            0,
            "Simplify boolean expression",
            "(a||b) && c",
        ),
        (
            "invert_if_double_nan.ko",
            "fun f(x: Double): Int {\n    if (x < 0.0) {\n        return 1\n    } else {\n        return 2\n    }\n}\n",
            "if (x < 0.0)",
            0,
            "Invert 'if' condition",
            "if (!(x < 0.0))",
        ),
        (
            "demorgan_double_nan.ko",
            "fun f(x: Double, y: Double): Boolean = !(x < 0.0 && y > 1.0)\n",
            "&&",
            0,
            "Apply De Morgan's law",
            "!(x < 0.0) || !(y > 1.0)",
        ),
        (
            "when_to_if_stmt_no_else.ko",
            "fun nop(): Unit {}\nfun run(x: Int): Unit {\n    when (x) {\n        1 -> nop()\n        2 -> nop()\n    }\n}\n",
            "when (x)",
            0,
            "Convert 'when' to 'if'",
            "if (x == 1)",
        ),
        (
            "parens_bitwise_assoc.ko",
            "fun f(a: Int, b: Int, c: Int): Int = a xor (b xor c)\n",
            "(b xor c)",
            0,
            "Remove redundant parentheses",
            "= a xor b xor c",
        ),
    ];

    for &(name, src, needle, occ, expected_title, expected_substr) in pos_cases {
        let uri = test_uri(name);
        let d0 = open_doc(&client, &uri, src);
        assert!(
            d0.diagnostics.is_empty(),
            "{name}: seed must be clean, got: {:?}",
            d0.diagnostics
        );
        let pos = pos_of(src, needle, occ);
        let acts = request_code_actions(
            &client,
            req_id,
            &uri,
            Range::new(pos, pos),
            Some(vec![CodeActionKind::REFACTOR_REWRITE]),
        );
        req_id += 1;
        let act = acts
            .iter()
            .find(|a| a.title == expected_title)
            .unwrap_or_else(|| {
                panic!(
                    "{name}: expected {expected_title:?}, got: {:?}",
                    acts.iter().map(|a| &a.title).collect::<Vec<_>>()
                )
            });
        let updated = apply_workspace_edit(src, act.edit.as_ref().expect("edit"));
        assert!(
            updated.contains(expected_substr),
            "{name}: expected {expected_substr:?} in:\n{updated}"
        );
        let d1 = change_doc(&client, &uri, 2, &updated);
        assert!(
            d1.diagnostics.is_empty(),
            "{name}: refactored code must compile cleanly:\n{updated}\ndiags: {:?}",
            d1.diagnostics
        );
    }

    shutdown_server(&client, handle);
}

#[test]
fn pr837_if_to_when_mutable_subject_and_duplicate_guards() {
    let (client, handle) = spawn_server();
    initialize_server(&client);

    // 1. Mutable / side-effecting LHS (`bump(&x) == x`) or RHS (`x == bump(&x)`):
    //    must NOT hoist `when (x)`; must fall back to subjectless `when { ... }` preserving order.
    let src_mut = "\
fun bump(inout v: Int): Int {
    v = v + 1
    return v
}
fun testLhs(inout x: Int): Int {
    if (bump(&x) == x) {
        return 10
    } else if (x == 2) {
        return 20
    } else {
        return 30
    }
}
fun testRhs(inout x: Int): Int {
    if (x == bump(&x)) {
        return 10
    } else if (x == 2) {
        return 20
    } else {
        return 30
    }
}
";
    let uri_mut = test_uri("if_to_when_mut_subject.ko");
    let d_mut = open_doc(&client, &uri_mut, src_mut);
    assert!(d_mut.diagnostics.is_empty(), "{:?}", d_mut.diagnostics);

    let lhs_pos = pos_of(src_mut, "if (bump(&x) == x)", 0);
    let acts_lhs = request_code_actions(
        &client,
        80,
        &uri_mut,
        Range::new(lhs_pos, lhs_pos),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let conv_lhs = acts_lhs
        .iter()
        .find(|a| a.title == "Convert 'if' to 'when'")
        .expect("expected subjectless Convert 'if' to 'when' for bump(&x) == x");
    let upd_lhs = apply_workspace_edit(src_mut, conv_lhs.edit.as_ref().expect("edit"));
    assert!(
        !upd_lhs.contains("when (x)")
            && upd_lhs.contains("when {")
            && upd_lhs.contains("bump(&x) == x ->")
            && upd_lhs.contains("x == 2 ->"),
        "must fall back to subjectless when without hoisting x:\n{upd_lhs}"
    );
    let after_lhs = change_doc(&client, &uri_mut, 2, &upd_lhs);
    assert!(
        after_lhs.diagnostics.is_empty(),
        "{:?}",
        after_lhs.diagnostics
    );

    let _ = change_doc(&client, &uri_mut, 3, src_mut);
    let rhs_pos = pos_of(src_mut, "if (x == bump(&x))", 0);
    let acts_rhs = request_code_actions(
        &client,
        81,
        &uri_mut,
        Range::new(rhs_pos, rhs_pos),
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let conv_rhs = acts_rhs
        .iter()
        .find(|a| a.title == "Convert 'if' to 'when'")
        .expect("expected subjectless Convert 'if' to 'when' for x == bump(&x)");
    let upd_rhs = apply_workspace_edit(src_mut, conv_rhs.edit.as_ref().expect("edit"));
    assert!(
        !upd_rhs.contains("when (x)")
            && upd_rhs.contains("when {")
            && upd_rhs.contains("x == bump(&x) ->")
            && upd_rhs.contains("x == 2 ->"),
        "must fall back to subjectless when without hoisting x:\n{upd_rhs}"
    );
    let after_rhs = change_doc(&client, &uri_mut, 4, &upd_rhs);
    assert!(
        after_rhs.diagnostics.is_empty(),
        "{:?}",
        after_rhs.diagnostics
    );

    // 2. Duplicate comparisons must NOT offer `Convert 'if' to 'when'`.
    let dup_cases: &[(&str, &str, &str)] = &[
        (
            "dup_same_eq.ko",
            "fun f(x: Int): Int {\n    if (x == 1) {\n        return 10\n    } else if (x == 1) {\n        return 20\n    } else {\n        return 30\n    }\n}\n",
            "if (x == 1)",
        ),
        (
            "dup_swapped_eq.ko",
            "fun f(x: Int): Int {\n    if (x == 1) {\n        return 10\n    } else if (1 == x) {\n        return 20\n    } else {\n        return 30\n    }\n}\n",
            "if (x == 1)",
        ),
        (
            "dup_bool_cond.ko",
            "fun f(flag: Boolean): Int {\n    if (flag) {\n        return 10\n    } else if (flag) {\n        return 20\n    } else {\n        return 30\n    }\n}\n",
            "if (flag)",
        ),
    ];
    for (idx, &(name, src, needle)) in dup_cases.iter().enumerate() {
        let uri = test_uri(name);
        let d0 = open_doc(&client, &uri, src);
        assert!(d0.diagnostics.is_empty(), "{name}: {:?}", d0.diagnostics);
        let pos = pos_of(src, needle, 0);
        let acts = request_code_actions(
            &client,
            90 + idx as i32,
            &uri,
            Range::new(pos, pos),
            Some(vec![CodeActionKind::REFACTOR_REWRITE]),
        );
        assert!(
            !acts.iter().any(|a| a.title == "Convert 'if' to 'when'"),
            "{name}: must NOT offer Convert 'if' to 'when' on duplicate comparisons, got: {:?}",
            acts.iter().map(|a| &a.title).collect::<Vec<_>>()
        );
    }

    shutdown_server(&client, handle);
}
