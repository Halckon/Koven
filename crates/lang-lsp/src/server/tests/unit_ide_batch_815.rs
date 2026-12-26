//! SPEC-0392 §815–§817 回归测试：
//! - §815: 实例方法内未闭合裸调用（经 Pass 2 恢复后）`signatureHelp` 优先解析外层实例成员方法与函数型字段（排除 `companion` 内实例成员）
//! - §816: `MutableList` / `MutableMap` 变更操作（`add`/`clear`/`removeAt`/`removeLast`/`removeFirst`/`insertAt`/`put`/`remove`）接收者在 `documentHighlight` 标为 `WRITE` 且在 `semanticTokens` 带 `modification` 修饰符
//! - §817: 内置容器/智能指针/字符串接收者（`MutableList`/`List`/`MutableMap`/`Map`/`String`/`Box`/`Rc` 等）`.` 补全提供类型参数替换后的字段与方法

use super::*;

#[test]
fn spec_0392_815_signature_help_on_unclosed_bare_enclosing_member_call() {
    use lsp_types::{
        SignatureHelp, SignatureHelpParams, TextDocumentPositionParams,
        request::SignatureHelpRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch815_enclosing_member_sig/main.ko"
        .parse()
        .expect("uri");
    let valid_src = "\
fun bump(text: String): Int = 1

class Counter(val base: Int, val onTick: (Int, Boolean) -> Int) {
    fun bump(delta: Int, scale: Int): Int = base + delta * scale

    fun run(): Int {
        val a = 0
        val next = 2
        return a + next
    }

    companion {
        fun make(): Int {
            val c = 0
            val next = 2
            return c + next
        }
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
                valid_src.to_owned(),
            ),
        })
        .expect("open"),
    );
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    // 1. Unclosed bare call `val a = bump(` above `val next = 2` (and `val a = bump(1, 2 + `):
    //    Pass 2 replaces `bump(` with `0    `; bare-call fallback MUST prefer enclosing instance
    //    method over top-level `bump(text: String)`.
    let live_method = valid_src.replace("val a = 0", "val a = bump(1, 2 + ");
    send_notification(
        &client,
        DidChangeTextDocument::METHOD,
        serde_json::to_value(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier::new(uri.clone(), 2),
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: live_method.clone(),
            }],
        })
        .expect("change 1"),
    );
    let _ = receive_diagnostics(&client);

    let pos1 = {
        let p = position_of(&live_method, "bump(1, 2 + ", 0);
        Position::new(p.line, p.character + "bump(1, 2 + ".len() as u32)
    };
    send_request(
        &client,
        RequestId::from(1701_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: pos1,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sig1"),
    );
    let sig1: SignatureHelp =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("sig help 1");
    assert!(
        sig1.signatures
            .iter()
            .any(|s| s.label.contains("fun bump(delta: Int, scale: Int): Int")),
        "expected enclosing instance method `bump(delta: Int, scale: Int)`, got: {:?}",
        sig1.signatures
    );
    assert_eq!(sig1.active_parameter, Some(1));

    // 2. Unclosed bare call to enclosing instance function-typed field `onTick(1, 2 + `.
    let live_field = valid_src.replace("val a = 0", "val a = onTick(1, 2 + ");
    send_notification(
        &client,
        DidChangeTextDocument::METHOD,
        serde_json::to_value(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier::new(uri.clone(), 3),
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: live_field.clone(),
            }],
        })
        .expect("change 2"),
    );
    let _ = receive_diagnostics(&client);

    let pos2 = {
        let p = position_of(&live_field, "onTick(1, 2 + ", 0);
        Position::new(p.line, p.character + "onTick(1, 2 + ".len() as u32)
    };
    send_request(
        &client,
        RequestId::from(1702_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: pos2,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sig2"),
    );
    let sig2: SignatureHelp =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("sig help 2");
    assert!(
        sig2.signatures
            .iter()
            .any(|s| s.label.contains("onTick") && s.label.contains("Boolean")),
        "expected enclosing field `onTick` signature, got: {:?}",
        sig2.signatures
    );
    assert_eq!(sig2.active_parameter, Some(1));

    // 3. Inside `companion`, bare `bump(` must NOT see instance `bump(delta: Int, scale: Int)`.
    let live_companion = valid_src.replace("val c = 0", "val c = bump(");
    send_notification(
        &client,
        DidChangeTextDocument::METHOD,
        serde_json::to_value(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier::new(uri.clone(), 4),
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: live_companion.clone(),
            }],
        })
        .expect("change 3"),
    );
    let _ = receive_diagnostics(&client);

    let pos3 = {
        let p = position_of(&live_companion, "bump(", 0);
        Position::new(p.line, p.character + "bump(".len() as u32)
    };
    send_request(
        &client,
        RequestId::from(1703_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri),
                position: pos3,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sig3"),
    );
    let sig3: SignatureHelp =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("sig help 3");
    assert!(
        sig3.signatures
            .iter()
            .any(|s| s.label.contains("fun bump(text: String): Int")),
        "companion bare `bump(` should resolve to top-level `bump(text: String)`, got: {:?}",
        sig3.signatures
    );
    assert!(
        sig3.signatures
            .iter()
            .all(|s| !s.label.contains("delta: Int")),
        "companion bare `bump(` must not include instance method, got: {:?}",
        sig3.signatures
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_816_mutating_container_and_map_receiver_marked_write_and_modification() {
    use lsp_types::{
        DocumentHighlight, DocumentHighlightKind, DocumentHighlightParams, SemanticTokensParams,
        SemanticTokensResult, TextDocumentPositionParams,
        request::{DocumentHighlightRequest, SemanticTokensFullRequest},
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch816_mutating_intrinsics/main.ko"
        .parse()
        .expect("uri");
    let src = "\
fun demo(inout xs: MutableList<Int>, inout m: MutableMap<String, Int>): Int {
    xs.add(1)
    xs.insertAt(0, 2)
    val a = xs.removeAt(0)
    val b = xs.removeLast()
    val c = xs.removeFirst()
    xs.clear()
    m.put(\"k\", a + b + c)
    val old = m.remove(\"k\")
    val n = xs.size + m.size
    return if (old != null) { n } else { 0 }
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

    // 1. DocumentHighlight on `xs`: all 6 mutating calls must be WRITE, while `xs.size` stays READ.
    let xs_decl_pos = position_of(src, "xs: MutableList", 0);
    send_request(
        &client,
        RequestId::from(1710_i32),
        DocumentHighlightRequest::METHOD,
        serde_json::to_value(DocumentHighlightParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: xs_decl_pos,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("highlight xs"),
    );
    let xs_hl: Vec<DocumentHighlight> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("xs highlights");
    for needle in [
        "xs.add(1)",
        "xs.insertAt(0, 2)",
        "xs.removeAt(0)",
        "xs.removeLast()",
        "xs.removeFirst()",
        "xs.clear()",
    ] {
        let p = position_of(src, needle, 0);
        let h = xs_hl
            .iter()
            .find(|h| h.range.start == p)
            .unwrap_or_else(|| panic!("missing highlight for `{needle}` in {xs_hl:?}"));
        assert_eq!(
            h.kind,
            Some(DocumentHighlightKind::WRITE),
            "`{needle}` receiver should be WRITE"
        );
    }
    let xs_read_pos = position_of(src, "xs.size", 0);
    let xs_read = xs_hl
        .iter()
        .find(|h| h.range.start == xs_read_pos)
        .expect("xs.size highlight");
    assert_eq!(
        xs_read.kind,
        Some(DocumentHighlightKind::READ),
        "`xs.size` receiver should remain READ"
    );

    // 2. DocumentHighlight on `m`: `m.put` and `m.remove` must be WRITE, while `m.size` stays READ.
    let m_decl_pos = position_of(src, "m: MutableMap", 0);
    send_request(
        &client,
        RequestId::from(1711_i32),
        DocumentHighlightRequest::METHOD,
        serde_json::to_value(DocumentHighlightParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: m_decl_pos,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("highlight m"),
    );
    let m_hl: Vec<DocumentHighlight> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("m highlights");
    for needle in ["m.put(", "m.remove("] {
        let p = position_of(src, needle, 0);
        let h = m_hl
            .iter()
            .find(|h| h.range.start == p)
            .unwrap_or_else(|| panic!("missing highlight for `{needle}` in {m_hl:?}"));
        assert_eq!(
            h.kind,
            Some(DocumentHighlightKind::WRITE),
            "`{needle}` receiver should be WRITE"
        );
    }
    let m_read_pos = position_of(src, "m.size", 0);
    let m_read = m_hl
        .iter()
        .find(|h| h.range.start == m_read_pos)
        .expect("m.size highlight");
    assert_eq!(
        m_read.kind,
        Some(DocumentHighlightKind::READ),
        "`m.size` receiver should remain READ"
    );

    // 3. SemanticTokens: `xs` in `xs.add(1)` and `m` in `m.put(...)` carry MOD_MODIFICATION (bit 2 = 1 << 2 = 4),
    //    while read sites (`xs.size`, `m.size`) do not.
    send_request(
        &client,
        RequestId::from(1712_i32),
        SemanticTokensFullRequest::METHOD,
        serde_json::to_value(SemanticTokensParams {
            text_document: TextDocumentIdentifier::new(uri),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("semantic tokens"),
    );
    let SemanticTokensResult::Tokens(tokens) =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("tokens")
    else {
        panic!("expected full tokens");
    };
    let mut abs_tokens = Vec::new();
    let (mut line, mut ch) = (0u32, 0u32);
    for t in &tokens.data {
        if t.delta_line > 0 {
            line += t.delta_line;
            ch = t.delta_start;
        } else {
            ch += t.delta_start;
        }
        abs_tokens.push((line, ch, t.length, t.token_modifiers_bitset));
    }
    const MOD_MODIFICATION: u32 = 1 << 2;
    for needle in ["xs.add(1)", "m.put("] {
        let p = position_of(src, needle, 0);
        let tok = abs_tokens
            .iter()
            .find(|&&(l, c, _, _)| l == p.line && c == p.character)
            .unwrap_or_else(|| panic!("missing semantic token at `{needle}`"));
        assert_ne!(
            tok.3 & MOD_MODIFICATION,
            0,
            "expected MOD_MODIFICATION on `{needle}`, modifiers={}",
            tok.3
        );
    }
    for needle in ["xs.size", "m.size"] {
        let p = position_of(src, needle, 0);
        let tok = abs_tokens
            .iter()
            .find(|&&(l, c, _, _)| l == p.line && c == p.character)
            .unwrap_or_else(|| panic!("missing semantic token at `{needle}`"));
        assert_eq!(
            tok.3 & MOD_MODIFICATION,
            0,
            "did not expect MOD_MODIFICATION on read `{needle}`, modifiers={}",
            tok.3
        );
    }

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_817_dot_completion_on_intrinsic_and_string_receivers() {
    use lsp_types::{
        CompletionItemKind, CompletionParams, CompletionResponse, TextDocumentPositionParams,
        request::Completion,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch817_intrinsic_completions/main.ko"
        .parse()
        .expect("uri");
    let base = "\
value class Num(val v: Int)

fun demo(
    inout xs: MutableList<Int>,
    ys: List<Int?>,
    inout m: MutableMap<String, Int>,
    s: String,
    b: Box<Num>,
    r: Rc<Num>
): Int {
    val _a = 0
    return 0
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
                base.to_owned(),
            ),
        })
        .expect("open"),
    );
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    let query_dot = |version: i32, req_id: i32, expr: &str| {
        let edited = base.replace("val _a = 0", &format!("val _a = {expr}"));
        send_notification(
            &client,
            DidChangeTextDocument::METHOD,
            serde_json::to_value(DidChangeTextDocumentParams {
                text_document: VersionedTextDocumentIdentifier::new(uri.clone(), version),
                content_changes: vec![TextDocumentContentChangeEvent {
                    range: None,
                    range_length: None,
                    text: edited.clone(),
                }],
            })
            .expect("change"),
        );
        let _ = receive_diagnostics(&client);
        let pos = {
            let p = position_of(&edited, expr, 0);
            Position::new(p.line, p.character + expr.len() as u32)
        };
        send_request(
            &client,
            RequestId::from(req_id),
            Completion::METHOD,
            serde_json::to_value(CompletionParams {
                text_document_position: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier::new(uri.clone()),
                    position: pos,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
                context: None,
            })
            .expect("completion"),
        );
        let resp = receive_response(&client);
        let Some(CompletionResponse::Array(items)) =
            serde_json::from_value(resp.response_result.expect("ok")).expect("comp")
        else {
            panic!("expected completion array for `{expr}`");
        };
        items
    };

    // 1. MutableList<Int>
    let xs_items = query_dot(2, 1720, "xs.");
    let xs_add = xs_items
        .iter()
        .find(|i| i.label == "add")
        .unwrap_or_else(|| panic!("missing `add` on MutableList<Int>: {xs_items:?}"));
    assert_eq!(xs_add.kind, Some(CompletionItemKind::METHOD));
    assert_eq!(xs_add.detail.as_deref(), Some("(element: Int) -> Unit"));
    let xs_size = xs_items.iter().find(|i| i.label == "size").expect("size");
    assert_eq!(xs_size.kind, Some(CompletionItemKind::FIELD));
    assert_eq!(xs_size.detail.as_deref(), Some("Int"));
    let xs_get = xs_items
        .iter()
        .find(|i| i.label == "getOrNull")
        .expect("getOrNull");
    assert_eq!(xs_get.detail.as_deref(), Some("(index: Int) -> Int?"));
    // SPEC-1398：首尾查询与 getOrNull 同样只在元素 Copyable 时提供。
    for name in ["firstOrNull", "lastOrNull"] {
        let item = xs_items.iter().find(|i| i.label == name).expect(name);
        assert_eq!(item.detail.as_deref(), Some("() -> Int?"));
    }

    // 2. List<Int?> must not emit double `?` (`Int??`), and must not offer mutating `add`.
    let ys_items = query_dot(3, 1721, "ys.");
    let ys_get = ys_items
        .iter()
        .find(|i| i.label == "getOrNull")
        .expect("ys.getOrNull");
    assert_eq!(ys_get.detail.as_deref(), Some("(index: Int) -> Int?"));
    assert!(
        ys_items.iter().all(|i| i.label != "add"),
        "immutable List must not offer `add`"
    );

    // 3. MutableMap<String, Int>
    let m_items = query_dot(4, 1722, "m.");
    let m_put = m_items
        .iter()
        .find(|i| i.label == "put")
        .unwrap_or_else(|| panic!("missing `put` on MutableMap<String, Int>: {m_items:?}"));
    assert_eq!(
        m_put.detail.as_deref(),
        Some("(key: String, value: Int) -> Unit")
    );
    let m_consume = m_items
        .iter()
        .find(|i| i.label == "consume")
        .expect("consume");
    assert_eq!(m_consume.detail.as_deref(), Some("() -> Map<String, Int>"));

    // 4. String
    let s_items = query_dot(5, 1723, "s.");
    let s_clone = s_items
        .iter()
        .find(|i| i.label == "clone")
        .unwrap_or_else(|| panic!("missing `clone` on String: {s_items:?}"));
    assert_eq!(s_clone.detail.as_deref(), Some("() -> String"));

    // 5. Box<Num> & Rc<Num>
    let b_items = query_dot(6, 1724, "b.");
    assert_eq!(
        b_items
            .iter()
            .find(|i| i.label == "value")
            .and_then(|i| i.detail.as_deref()),
        Some("Num")
    );
    assert_eq!(
        b_items
            .iter()
            .find(|i| i.label == "unbox")
            .and_then(|i| i.detail.as_deref()),
        Some("() -> Num")
    );
    let r_items = query_dot(7, 1725, "r.");
    assert_eq!(
        r_items
            .iter()
            .find(|i| i.label == "value")
            .and_then(|i| i.detail.as_deref()),
        Some("Num")
    );
    assert_eq!(
        r_items
            .iter()
            .find(|i| i.label == "share")
            .and_then(|i| i.detail.as_deref()),
        Some("() -> Rc<Num>")
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
