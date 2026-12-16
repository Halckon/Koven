//! SPEC-0392 §881–§883 端到端 LSP 集成测试：
//! - §881 `L0122` 调用参数模式不匹配 QuickFix（缺失 `&` 补齐与多余 `&` 移除，支持命名实参并守护非 place 场景）
//! - §882 `L0134` 不可变目标写入 QuickFix（局部 `val` 改 `var`、主构造字段 `val` 改 `var`、非覆写实例方法添加 `inout` receiver）
//! - §883 `L0100` 无效覆写 QuickFix（缺失 `override` 补全、冗余 `override` 删除、非 `public` 覆写可见性修复及契约冲突守护）

use super::*;
use lsp_types::{
    ClientCapabilities, CodeActionClientCapabilities, CodeActionContext, CodeActionKind,
    CodeActionLiteralSupport, CodeActionOrCommand, CodeActionParams, CodeActionResponse,
    CodeActionTriggerKind, DidChangeTextDocumentParams, Range, TextDocumentClientCapabilities,
    TextDocumentContentChangeEvent, TextDocumentIdentifier, TextEdit, Uri,
    VersionedTextDocumentIdentifier, WorkspaceEdit, notification::DidChangeTextDocument,
    request::CodeActionRequest,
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
    format!("file:///batch881/{name}").parse().expect("uri")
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

fn pos_of(text: &str, needle: &str) -> Position {
    let idx = text
        .find(needle)
        .unwrap_or_else(|| panic!("missing needle `{needle}` in:\n{text}"));
    offset_to_pos(text, idx)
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
    if let Some(lsp_types::DocumentChanges::Operations(ops)) = &edit.document_changes {
        return ops
            .iter()
            .filter_map(|op| match op {
                lsp_types::DocumentChangeOperation::Edit(de) if &de.text_document.uri == uri => {
                    Some(de.edits.iter().map(|e| match e {
                        lsp_types::OneOf::Left(te) => te.clone(),
                        lsp_types::OneOf::Right(annotated) => annotated.text_edit.clone(),
                    }))
                }
                _ => None,
            })
            .flatten()
            .collect();
    }
    if let Some(changes) = &edit.changes {
        return changes.get(uri).cloned().unwrap_or_default();
    }
    Vec::new()
}

fn request_quickfixes(
    client: &Connection,
    id: i32,
    uri: &Uri,
    pos: Position,
) -> Vec<lsp_types::CodeAction> {
    let params = CodeActionParams {
        text_document: TextDocumentIdentifier::new(uri.clone()),
        range: Range::new(pos, pos),
        context: CodeActionContext {
            diagnostics: Vec::new(),
            only: Some(vec![CodeActionKind::QUICKFIX]),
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

fn has_diag_code(diags: &PublishDiagnosticsParams, code: &str) -> bool {
    diags
        .diagnostics
        .iter()
        .any(|d| matches!(&d.code, Some(lsp_types::NumberOrString::String(s)) if s == code))
}

/// SPEC-0392 §881: `L0122` QuickFix adds missing `&` (positional & named) and removes unexpected `&`,
/// while skipping non-place expressions where toggling `&` cannot resolve the diagnostic.
#[test]
fn call_argument_mode_l0122_quickfixes_add_and_remove_inout_amp() {
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client);

    // 1. Positional missing `&`: `inc(x)` -> `inc(&x)`
    let src1 = concat!(
        "fun inc(inout target: Int): Unit {\n",
        "    target = target + 1\n",
        "}\n",
        "fun demo(): Int {\n",
        "    var x = 1\n",
        "    inc(x)\n",
        "    return x\n",
        "}\n",
    );
    let uri = test_uri("call_mode.ko");
    let d1 = open_doc(&client, &uri, src1);
    assert!(
        has_diag_code(&d1, "L0122"),
        "expected L0122 on `inc(x)`, got: {:?}",
        d1.diagnostics
    );
    let a1 = request_quickfixes(&client, 2, &uri, pos_of(src1, "x)\n"));
    let qf1 = a1
        .iter()
        .find(|a| a.title == "Add '&' for inout argument")
        .unwrap_or_else(|| panic!("expected Add '&' QuickFix, got: {a1:?}"));
    let fixed1 = apply_edits(src1, &extract_edits_for(qf1.edit.as_ref().unwrap(), &uri));
    assert!(
        fixed1.contains("    inc(&x)\n"),
        "unexpected fixed1:\n{fixed1}"
    );
    let c1 = change_doc(&client, &uri, 2, &fixed1);
    assert!(
        c1.diagnostics.is_empty(),
        "fixed1 clean: {:?}",
        c1.diagnostics
    );

    // 2. Named argument missing `&`: `inc(target = x)` -> `inc(target = &x)`
    let src2 = concat!(
        "fun inc(inout target: Int): Unit {\n",
        "    target = target + 1\n",
        "}\n",
        "fun demo(): Int {\n",
        "    var x = 1\n",
        "    inc(target = x)\n",
        "    return x\n",
        "}\n",
    );
    let d2 = change_doc(&client, &uri, 3, src2);
    assert!(
        has_diag_code(&d2, "L0122"),
        "expected L0122: {:?}",
        d2.diagnostics
    );
    let a2 = request_quickfixes(&client, 3, &uri, pos_of(src2, "target = x"));
    let qf2 = a2
        .iter()
        .find(|a| a.title == "Add '&' for inout argument")
        .unwrap_or_else(|| panic!("expected named Add '&' QuickFix, got: {a2:?}"));
    let fixed2 = apply_edits(src2, &extract_edits_for(qf2.edit.as_ref().unwrap(), &uri));
    assert!(
        fixed2.contains("    inc(target = &x)\n"),
        "unexpected fixed2:\n{fixed2}"
    );
    let c2 = change_doc(&client, &uri, 4, &fixed2);
    assert!(
        c2.diagnostics.is_empty(),
        "fixed2 clean: {:?}",
        c2.diagnostics
    );

    // 3. Unexpected `&` on non-inout parameter: `read(v = & x)` -> `read(v = x)`
    let src3 = concat!(
        "fun read(v: Int): Int = v\n",
        "fun demo(): Int {\n",
        "    var x = 1\n",
        "    return read(v = & x)\n",
        "}\n",
    );
    let d3 = change_doc(&client, &uri, 5, src3);
    assert!(
        has_diag_code(&d3, "L0122"),
        "expected L0122: {:?}",
        d3.diagnostics
    );
    let a3 = request_quickfixes(&client, 4, &uri, pos_of(src3, "& x"));
    let qf3 = a3
        .iter()
        .find(|a| a.title == "Remove unexpected '&'")
        .unwrap_or_else(|| panic!("expected Remove unexpected '&' QuickFix, got: {a3:?}"));
    let fixed3 = apply_edits(src3, &extract_edits_for(qf3.edit.as_ref().unwrap(), &uri));
    assert!(
        fixed3.contains("    return read(v = x)\n"),
        "unexpected fixed3:\n{fixed3}"
    );
    let c3 = change_doc(&client, &uri, 6, &fixed3);
    assert!(
        c3.diagnostics.is_empty(),
        "fixed3 clean: {:?}",
        c3.diagnostics
    );

    // 4. Negative guards: non-place literal passed to `inout` (`inc(42)` and `inc(&42)`) must NOT
    //    offer either QuickFix because toggling `&` cannot make `42` a mutable place.
    let src4 = concat!(
        "fun inc(inout target: Int): Unit {\n",
        "    target = target + 1\n",
        "}\n",
        "fun bad(): Unit {\n",
        "    inc(42)\n",
        "    inc(&42)\n",
        "}\n",
    );
    let d4 = change_doc(&client, &uri, 7, src4);
    assert!(
        has_diag_code(&d4, "L0122"),
        "expected L0122: {:?}",
        d4.diagnostics
    );
    let a4a = request_quickfixes(&client, 5, &uri, pos_of(src4, "42)\n    inc(&42)"));
    assert!(
        !a4a.iter().any(|a| a.title == "Add '&' for inout argument"),
        "must not suggest adding `&` to non-place literal 42: {a4a:?}"
    );
    let a4b = request_quickfixes(&client, 6, &uri, pos_of(src4, "&42"));
    assert!(
        !a4b.iter().any(|a| a.title == "Remove unexpected '&'"),
        "must not suggest removing `&` on inout parameter for &42: {a4b:?}"
    );

    shutdown_server(&client, handle);
}

/// SPEC-0392 §882: `L0134` QuickFix upgrades immutable local `val` / primary-constructor `val` field
/// to `var` or adds `inout` to non-override instance method receivers, compiling cleanly after apply.
#[test]
fn immutable_place_l0134_quickfixes_upgrade_val_field_and_receiver() {
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client);

    let uri = test_uri("immutable_place.ko");

    // 1. Direct assignment to local `val`: `val x = 1; x = 2` -> `var x = 1; x = 2`
    let src1 = concat!(
        "fun demo(): Int {\n",
        "    val x = 1\n",
        "    x = 2\n",
        "    return x\n",
        "}\n",
    );
    let d1 = open_doc(&client, &uri, src1);
    assert!(
        has_diag_code(&d1, "L0134"),
        "expected L0134: {:?}",
        d1.diagnostics
    );
    let a1 = request_quickfixes(&client, 2, &uri, pos_of(src1, "x = 2"));
    let qf1 = a1
        .iter()
        .find(|a| a.title == "Change 'x' from 'val' to 'var'")
        .unwrap_or_else(|| panic!("expected Change 'x' from 'val' to 'var', got: {a1:?}"));
    let fixed1 = apply_edits(src1, &extract_edits_for(qf1.edit.as_ref().unwrap(), &uri));
    assert!(
        fixed1.contains("    var x = 1\n"),
        "unexpected fixed1:\n{fixed1}"
    );
    let c1 = change_doc(&client, &uri, 2, &fixed1);
    assert!(
        c1.diagnostics.is_empty(),
        "fixed1 clean: {:?}",
        c1.diagnostics
    );

    // 2. Passing local `val` to `&n` and calling `inout` method on local `val` value class.
    let src2 = concat!(
        "value class Counter(var count: Int) {\n",
        "    inout fun bump(): Unit {\n",
        "        this.count = this.count + 1\n",
        "    }\n",
        "}\n",
        "fun inc(inout v: Int): Unit { v = v + 1 }\n",
        "fun useBoth(): Int {\n",
        "    val n = 1\n",
        "    inc(&n)\n",
        "    val c = Counter(0)\n",
        "    c.bump()\n",
        "    return n + c.count\n",
        "}\n",
    );
    let d2 = change_doc(&client, &uri, 3, src2);
    assert!(
        has_diag_code(&d2, "L0134"),
        "expected L0134: {:?}",
        d2.diagnostics
    );
    let a2n = request_quickfixes(&client, 3, &uri, pos_of(src2, "&n"));
    let qf2n = a2n
        .iter()
        .find(|a| a.title == "Change 'n' from 'val' to 'var'")
        .unwrap_or_else(|| panic!("expected Change 'n' from 'val' to 'var', got: {a2n:?}"));
    let mid2 = apply_edits(src2, &extract_edits_for(qf2n.edit.as_ref().unwrap(), &uri));
    let d2_mid = change_doc(&client, &uri, 4, &mid2);
    assert!(
        has_diag_code(&d2_mid, "L0134"),
        "expected L0134 on `c.bump()` for val value class: {:?}",
        d2_mid.diagnostics
    );
    let a2c = request_quickfixes(&client, 4, &uri, pos_of(&mid2, "c.bump()"));
    let qf2c = a2c
        .iter()
        .find(|a| a.title == "Change 'c' from 'val' to 'var'")
        .unwrap_or_else(|| panic!("expected Change 'c' from 'val' to 'var', got: {a2c:?}"));
    let fixed2 = apply_edits(&mid2, &extract_edits_for(qf2c.edit.as_ref().unwrap(), &uri));
    let c2 = change_doc(&client, &uri, 5, &fixed2);
    assert!(
        c2.diagnostics.is_empty(),
        "fixed2 clean: {:?}",
        c2.diagnostics
    );

    // 3. Immutable `val` primary-constructor field: `class Box(val v: Int); var b = Box(1); b.v = 2`
    let src3 = concat!(
        "class Box(val v: Int)\n",
        "fun demo(): Int {\n",
        "    var b = Box(1)\n",
        "    b.v = 2\n",
        "    return b.v\n",
        "}\n",
    );
    let d3 = change_doc(&client, &uri, 6, src3);
    assert!(
        has_diag_code(&d3, "L0134"),
        "expected L0134: {:?}",
        d3.diagnostics
    );
    let a3 = request_quickfixes(&client, 5, &uri, pos_of(src3, "b.v = 2"));
    let qf3 = a3
        .iter()
        .find(|a| a.title == "Change field 'v' from 'val' to 'var'")
        .unwrap_or_else(|| panic!("expected Change field 'v' from 'val' to 'var', got: {a3:?}"));
    let fixed3 = apply_edits(src3, &extract_edits_for(qf3.edit.as_ref().unwrap(), &uri));
    assert!(
        fixed3.contains("class Box(var v: Int)\n"),
        "unexpected fixed3:\n{fixed3}"
    );
    let c3 = change_doc(&client, &uri, 7, &fixed3);
    assert!(
        c3.diagnostics.is_empty(),
        "fixed3 clean: {:?}",
        c3.diagnostics
    );

    // 4. Immutable `this` receiver in non-override instance method -> `Make method receiver 'inout'`
    //    while `override fun` must NOT offer it.
    let src4 = concat!(
        "interface Reader {\n",
        "    fun read(): Int\n",
        "}\n",
        "class Counter(var count: Int) : Reader {\n",
        "    fun bump(): Unit {\n",
        "        this.count = this.count + 1\n",
        "    }\n",
        "    override fun read(): Int {\n",
        "        this.count = this.count + 1\n",
        "        return this.count\n",
        "    }\n",
        "}\n",
    );
    let d4 = change_doc(&client, &uri, 8, src4);
    assert!(
        has_diag_code(&d4, "L0134"),
        "expected L0134: {:?}",
        d4.diagnostics
    );
    let a4_bump = request_quickfixes(
        &client,
        6,
        &uri,
        pos_of(src4, "this.count = this.count + 1\n    }\n    override"),
    );
    let qf4 = a4_bump
        .iter()
        .find(|a| a.title == "Make method receiver 'inout'")
        .unwrap_or_else(|| panic!("expected Make method receiver 'inout', got: {a4_bump:?}"));
    let fixed4 = apply_edits(src4, &extract_edits_for(qf4.edit.as_ref().unwrap(), &uri));
    assert!(
        fixed4.contains("    inout fun bump(): Unit {\n"),
        "unexpected fixed4:\n{fixed4}"
    );
    let a4_override = request_quickfixes(
        &client,
        7,
        &uri,
        pos_of(src4, "this.count = this.count + 1\n        return"),
    );
    assert!(
        !a4_override
            .iter()
            .any(|a| a.title == "Make method receiver 'inout'"),
        "must not suggest changing override method receiver to inout: {a4_override:?}"
    );

    // 5. Verify standalone `inout fun bump()` compiles cleanly.
    let src5 = concat!(
        "class Counter(var count: Int) {\n",
        "    fun bump(): Unit {\n",
        "        this.count = this.count + 1\n",
        "    }\n",
        "}\n",
    );
    let _ = change_doc(&client, &uri, 9, src5);
    let a5 = request_quickfixes(&client, 8, &uri, pos_of(src5, "this.count = "));
    let qf5 = a5
        .iter()
        .find(|a| a.title == "Make method receiver 'inout'")
        .expect("inout quickfix");
    let fixed5 = apply_edits(src5, &extract_edits_for(qf5.edit.as_ref().unwrap(), &uri));
    let c5 = change_doc(&client, &uri, 10, &fixed5);
    assert!(
        c5.diagnostics.is_empty(),
        "fixed5 clean: {:?}",
        c5.diagnostics
    );

    shutdown_server(&client, handle);
}

/// SPEC-0392 §883: `L0100` QuickFix adds missing `override`, removes redundant `override` when no
/// matching interface member exists, upgrades non-public `override` visibility to `public`, and
/// avoids removing `override` when the failure is a signature/contract mismatch.
#[test]
fn invalid_override_l0100_quickfixes_add_remove_and_fix_visibility() {
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client);

    let uri = test_uri("invalid_override.ko");

    // 1. Missing `override` (including with `public` and `inout` receiver modifiers).
    let src1 = concat!(
        "interface Counter {\n",
        "    fun value(): Int\n",
        "    inout fun bump(): Unit\n",
        "}\n",
        "class Simple(var n: Int) : Counter {\n",
        "    public fun value(): Int = this.n\n",
        "    inout fun bump(): Unit {\n",
        "        this.n = this.n + 1\n",
        "    }\n",
        "}\n",
    );
    let d1 = open_doc(&client, &uri, src1);
    assert!(
        has_diag_code(&d1, "L0100"),
        "expected L0100 on missing override: {:?}",
        d1.diagnostics
    );
    let a1a = request_quickfixes(&client, 2, &uri, pos_of(src1, "value(): Int = this.n"));
    let qf1a = a1a
        .iter()
        .find(|a| a.title == "Add 'override' modifier")
        .unwrap_or_else(|| panic!("expected Add 'override' modifier on value, got: {a1a:?}"));
    let mid1 = apply_edits(src1, &extract_edits_for(qf1a.edit.as_ref().unwrap(), &uri));
    assert!(
        mid1.contains("    public override fun value(): Int = this.n\n"),
        "unexpected mid1:\n{mid1}"
    );
    let _ = change_doc(&client, &uri, 2, &mid1);
    let a1b = request_quickfixes(&client, 3, &uri, pos_of(&mid1, "bump(): Unit {"));
    let qf1b = a1b
        .iter()
        .find(|a| a.title == "Add 'override' modifier")
        .unwrap_or_else(|| panic!("expected Add 'override' modifier on bump, got: {a1b:?}"));
    let fixed1 = apply_edits(&mid1, &extract_edits_for(qf1b.edit.as_ref().unwrap(), &uri));
    assert!(
        fixed1.contains("    override inout fun bump(): Unit {\n"),
        "unexpected fixed1:\n{fixed1}"
    );
    let c1 = change_doc(&client, &uri, 3, &fixed1);
    assert!(
        c1.diagnostics.is_empty(),
        "fixed1 clean: {:?}",
        c1.diagnostics
    );

    // 2. Redundant `override` with no matching interface target -> `Remove redundant 'override' modifier`.
    let src2 = concat!(
        "class Standalone {\n",
        "    override fun helper(): Int = 1\n",
        "}\n",
    );
    let d2 = change_doc(&client, &uri, 4, src2);
    assert!(
        has_diag_code(&d2, "L0100"),
        "expected L0100: {:?}",
        d2.diagnostics
    );
    let a2 = request_quickfixes(&client, 4, &uri, pos_of(src2, "override fun helper"));
    let qf2 = a2
        .iter()
        .find(|a| a.title == "Remove redundant 'override' modifier")
        .unwrap_or_else(|| panic!("expected Remove redundant 'override' modifier, got: {a2:?}"));
    let fixed2 = apply_edits(src2, &extract_edits_for(qf2.edit.as_ref().unwrap(), &uri));
    assert!(
        fixed2.contains("    fun helper(): Int = 1\n"),
        "unexpected fixed2:\n{fixed2}"
    );
    let c2 = change_doc(&client, &uri, 5, &fixed2);
    assert!(
        c2.diagnostics.is_empty(),
        "fixed2 clean: {:?}",
        c2.diagnostics
    );

    // 3. Non-public `override` -> `Change visibility to 'public'`.
    let src3 = concat!(
        "interface Greeter {\n",
        "    fun greet(): String\n",
        "}\n",
        "class Quiet : Greeter {\n",
        "    private override fun greet(): String = \"hi\"\n",
        "}\n",
    );
    let d3 = change_doc(&client, &uri, 6, src3);
    assert!(
        has_diag_code(&d3, "L0100"),
        "expected L0100: {:?}",
        d3.diagnostics
    );
    let a3 = request_quickfixes(&client, 5, &uri, pos_of(src3, "override fun greet"));
    let qf3 = a3
        .iter()
        .find(|a| a.title == "Change visibility to 'public'")
        .unwrap_or_else(|| panic!("expected Change visibility to 'public', got: {a3:?}"));
    let fixed3 = apply_edits(src3, &extract_edits_for(qf3.edit.as_ref().unwrap(), &uri));
    assert!(
        fixed3.contains("    public override fun greet(): String = \"hi\"\n"),
        "unexpected fixed3:\n{fixed3}"
    );
    let c3 = change_doc(&client, &uri, 7, &fixed3);
    assert!(
        c3.diagnostics.is_empty(),
        "fixed3 clean: {:?}",
        c3.diagnostics
    );

    // 4. Negative guard: contract mismatch (`override fun greet(): Int` vs `String`) must NOT
    //    suggest removing `override` (because removing it would still violate `L0100`).
    let src4 = concat!(
        "interface Greeter {\n",
        "    fun greet(): String\n",
        "}\n",
        "class Broken : Greeter {\n",
        "    override fun greet(): Int = 1\n",
        "}\n",
    );
    let d4 = change_doc(&client, &uri, 8, src4);
    assert!(
        has_diag_code(&d4, "L0100"),
        "expected L0100: {:?}",
        d4.diagnostics
    );
    let a4 = request_quickfixes(&client, 6, &uri, pos_of(src4, "override fun greet"));
    assert!(
        !a4.iter()
            .any(|a| a.title == "Remove redundant 'override' modifier"),
        "must not suggest removing override on contract mismatch: {a4:?}"
    );

    shutdown_server(&client, handle);
}
