//! SPEC-0392 §917–§919 回归测试：
//! - §917: LSP 3.17 `completionItem/resolve`（声明 `resolveProvider: true`，为顶层/成员/跨包自动导入补全项附带解析元数据，解析后补全完整声明头、包路径与 KDoc Markdown 文档）
//! - §918: 类型守卫后缀补全（`.if` / `.not` 仅对 `Boolean` 接收者触发，`.not` 对复合表达式自动补括号保优先级，`.return` / `.val` / `.var` 仅在语句起始表达式触发，拒绝类型/包名接收者与 `?.`，且应用编辑后零诊断）
//! - §919: 控制流关键字与数值/字符字面量富悬停（`return` 显示所属函数头，`break`/`continue` 显示所属循环头，整型/浮点/字符字面量显示推导类型及十六进制或 Unicode 码位）

use lsp_types::{CompletionTextEdit, TextEdit};

use super::*;

fn pos_in(src: &str, needle: &str, col_offset: u32) -> Position {
    let p = position_of(src, needle, 0);
    Position::new(p.line, p.character + col_offset)
}

fn initialize_returning_result(
    client: &Connection,
    options: Option<serde_json::Value>,
    snippet_support: bool,
) -> InitializeResult {
    let mut params = serde_json::to_value(InitializeParams::default()).expect("params");
    if snippet_support {
        params["capabilities"]["textDocument"]["completion"]["completionItem"]["snippetSupport"] =
            serde_json::json!(true);
    }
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

fn apply_edit(src: &str, edit: &TextEdit) -> String {
    let start = lsp_pos_to_byte(src, edit.range.start);
    let end = lsp_pos_to_byte(src, edit.range.end);
    let mut out = src.to_owned();
    out.replace_range(start..end, &edit.new_text);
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
fn spec_0392_917_completion_item_resolve_enriches_header_package_and_docs() {
    use lsp_types::{
        CompletionItem, CompletionParams, CompletionResponse, Documentation,
        TextDocumentPositionParams, request::Completion, request::ResolveCompletionItem,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));

    let lib_uri: lsp_types::Uri = "file:///batch917_comp_resolve/src/math/calc.ko"
        .parse()
        .expect("lib uri");
    let app_uri: lsp_types::Uri = "file:///batch917_comp_resolve/src/app/main.ko"
        .parse()
        .expect("app uri");

    let lib_src = "\
package math

/**
 * Multiplies two integers safely.
 */
public fun multiplyPair(a: Int, b: Int): Int {
    return a * b
}
";
    let app_src = "\
package app

fun demo(): Int {
    val x = multiplyPa
    return 0
}
";
    let opts = serde_json::json!({"koven": {"sourceSet": {
        "schema": "koven.lsp.source-set",
        "version": 1,
        "roots": ["src"],
        "sources": [
            {"root": "src", "logicalPath": "math/calc.ko", "uri": lib_uri.as_str(), "text": lib_src},
            {"root": "src", "logicalPath": "app/main.ko", "uri": app_uri.as_str(), "text": app_src}
        ]
    }}});
    let init = initialize_returning_result(&client, Some(opts), false);
    assert_eq!(
        init.capabilities
            .completion_provider
            .as_ref()
            .and_then(|c| c.resolve_provider),
        Some(true),
        "server must advertise completionProvider.resolveProvider = true"
    );
    let _ = receive_publications(&client, 2);

    send_request(
        &client,
        RequestId::from(10_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams::new(
                TextDocumentIdentifier::new(app_uri),
                pos_in(app_src, "multiplyPa", 10),
            ),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("comp params"),
    );
    let comp: CompletionResponse = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("comp result"),
    )
    .expect("parse comp");
    let items = match comp {
        CompletionResponse::Array(a) => a,
        CompletionResponse::List(l) => l.items,
    };
    let item = items
        .into_iter()
        .find(|i| i.label == "multiplyPair")
        .expect("expected multiplyPair completion item");
    assert!(
        item.data.is_some(),
        "declaration completion item must carry resolve data"
    );

    send_request(
        &client,
        RequestId::from(11_i32),
        ResolveCompletionItem::METHOD,
        serde_json::to_value(item).expect("resolve params"),
    );
    let resolved: CompletionItem = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("resolve result"),
    )
    .expect("parse resolved");
    let doc = match resolved.documentation.expect("resolved documentation") {
        Documentation::String(s) => s,
        Documentation::MarkupContent(m) => m.value,
    };
    assert!(
        doc.contains("`package math`")
            && doc.contains("public fun multiplyPair(a: Int, b: Int): Int")
            && doc.contains("Multiplies two integers safely."),
        "expected package, full declaration header, and KDoc in resolved completion item, got:\n{doc}"
    );

    // Resolving an item without `data` returns it gracefully unmodified.
    let plain = CompletionItem {
        label: "custom".to_owned(),
        ..CompletionItem::default()
    };
    send_request(
        &client,
        RequestId::from(12_i32),
        ResolveCompletionItem::METHOD,
        serde_json::to_value(&plain).expect("plain resolve"),
    );
    let resolved_plain: CompletionItem = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("plain result"),
    )
    .expect("parse plain");
    assert_eq!(resolved_plain.label, "custom");

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_918_postfix_completions_type_guarded_and_sound() {
    use lsp_types::{
        CompletionItem, CompletionParams, CompletionResponse, TextDocumentPositionParams,
        request::Completion,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///batch918_postfix/src/app/main.ko"
        .parse()
        .expect("uri");
    let base_src = "package app\nfun seed(): Int { return 0 }\n";
    let opts = serde_json::json!({"koven": {"sourceSet": {
        "schema": "koven.lsp.source-set",
        "version": 1,
        "roots": ["src"],
        "sources": [
            {"root": "src", "logicalPath": "app/main.ko", "uri": uri.as_str(), "text": base_src}
        ]
    }}});
    let _ = initialize_returning_result(&client, Some(opts), false);
    let _ = receive_publications(&client, 1);

    let fetch_items = |src: &str, version: i32, open: bool, needle: &str, col: u32, req_id: i32| {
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
        let msg = client.receiver.recv_timeout(TIMEOUT).expect("notif");
        if let Message::Notification(n) = msg {
            assert_eq!(
                n.method,
                PublishDiagnostics::METHOD,
                "src={src:?} notif={n:?}"
            );
        }
        send_request(
            &client,
            RequestId::from(req_id),
            Completion::METHOD,
            serde_json::to_value(CompletionParams {
                text_document_position: TextDocumentPositionParams::new(
                    TextDocumentIdentifier::new(uri.clone()),
                    pos_in(src, needle, col),
                ),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
                context: None,
            })
            .expect("comp"),
        );
        let resp: CompletionResponse = serde_json::from_value(
            receive_response(&client)
                .response_result
                .expect("comp result"),
        )
        .expect("parse comp");
        match resp {
            CompletionResponse::Array(a) => a,
            CompletionResponse::List(l) => l.items,
        }
    };

    let extract_edit = |items: &[CompletionItem], label: &str| -> TextEdit {
        let item = items
            .iter()
            .find(|i| i.label == label)
            .unwrap_or_else(|| panic!("missing postfix item `{label}` in {items:?}"));
        match item.text_edit.as_ref().expect("postfix text_edit") {
            CompletionTextEdit::Edit(e) => e.clone(),
            CompletionTextEdit::InsertAndReplace(_) => panic!("expected simple Edit"),
        }
    };

    // 1. Boolean expression `.not` works in value position and applies cleanly with zero diagnostics.
    let src1 = "\
package app
fun check(flag: Boolean): Boolean {
    val inv = flag.
    return inv
}
";
    let items1 = fetch_items(src1, 1, true, "flag.", 5, 20);
    let not_edit = extract_edit(&items1, "not");
    // Statement-only `.val` must NOT be offered inside `val inv = flag.no`.
    assert!(
        !items1.iter().any(|i| i.label == "val"),
        "statement-only `.val` must not appear on RHS of val initializer"
    );
    let applied1 = apply_edit(src1, &not_edit);
    assert!(applied1.contains("val inv = !flag"), "{applied1}");
    send_notification(
        &client,
        DidChangeTextDocument::METHOD,
        serde_json::to_value(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier::new(uri.clone(), 2),
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: applied1,
            }],
        })
        .expect("apply 1"),
    );
    assert!(receive_diagnostics(&client).diagnostics.is_empty());

    // 2. Statement-position `score.` offers `.return`, NOT `.if`/`.not` (receiver is Int, not Boolean!).
    let src2 = "\
package app
fun compute(score: Int): Int {
    score.
}
";
    let items2 = fetch_items(src2, 3, false, "score.", 6, 21);
    assert!(
        !items2.iter().any(|i| i.label == "if" || i.label == "not"),
        "Int receiver must not offer Boolean postfix `.if`/`.not`: {items2:?}"
    );
    let ret_edit = extract_edit(&items2, "return");
    let applied2 = apply_edit(src2, &ret_edit);
    assert!(applied2.contains("return score"), "{applied2}");
    send_notification(
        &client,
        DidChangeTextDocument::METHOD,
        serde_json::to_value(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier::new(uri.clone(), 4),
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: applied2,
            }],
        })
        .expect("apply 2"),
    );
    assert!(receive_diagnostics(&client).diagnostics.is_empty());

    // 3. Statement-position Boolean `ready.if` offers `.if` and applies cleanly with zero diagnostics.
    let src3 = "\
package app
fun act(ready: Boolean) {
    ready.if
}
";
    let items3 = fetch_items(src3, 5, false, "ready.if", 8, 22);
    let if_edit = extract_edit(&items3, "if");
    let applied3 = apply_edit(src3, &if_edit);
    assert!(applied3.contains("if (ready)"), "{applied3}");
    send_notification(
        &client,
        DidChangeTextDocument::METHOD,
        serde_json::to_value(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier::new(uri.clone(), 6),
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: applied3,
            }],
        })
        .expect("apply 3"),
    );
    assert!(receive_diagnostics(&client).diagnostics.is_empty());

    // 4. Nominal type receiver `Box.` must NOT offer postfix `.val`/`.var`.
    let src4 = "\
package app
class Box(val x: Int)
fun demo() {
    Box.
}
";
    let items4 = fetch_items(src4, 7, false, "Box.", 4, 23);
    assert!(
        !items4.iter().any(|i| i.label == "val" || i.label == "var"),
        "nominal type receiver must not offer postfix `.val`/`.var`: {items4:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_919_keyword_and_literal_hover() {
    use lsp_types::{
        Hover, HoverContents, HoverParams, MarkupContent, TextDocumentPositionParams,
        request::HoverRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch919_kw_lit_hover/main.ko"
        .parse()
        .expect("uri");
    let src = "\
fun compute(limit: Int): Int {
    val dec = 255
    val big = 100L
    val ratio = 3.5
    val ch = 'A'
    var i = 0
    while (i < limit) {
        if (i == 1) {
            continue
        }
        if (i == 5) {
            break
        }
        i = i + 1
    }
    return dec + i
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
            .expect("hover params"),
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

    // 1. `return` hover shows enclosing function header.
    let ret_md = hover_at(30, "return dec + i", 2);
    assert!(
        ret_md.contains("fun compute(limit: Int): Int"),
        "expected enclosing function header on return hover, got:\n{ret_md}"
    );

    // 2. `break` and `continue` hover show enclosing `while` loop header.
    let cont_md = hover_at(31, "continue", 2);
    assert!(
        cont_md.contains("while (i < limit)"),
        "expected enclosing while header on continue hover, got:\n{cont_md}"
    );
    let brk_md = hover_at(32, "break", 2);
    assert!(
        brk_md.contains("while (i < limit)"),
        "expected enclosing while header on break hover, got:\n{brk_md}"
    );

    // 3. Integer literal `255` shows `Int` and hex `0xff`.
    let int_md = hover_at(33, "255", 1);
    assert!(
        int_md.contains("Int") && int_md.contains("0xff"),
        "expected Int + hex on 255 hover, got:\n{int_md}"
    );

    // 4. Long literal `100L` shows `Long` and `0x64`.
    let long_md = hover_at(34, "100L", 1);
    assert!(
        long_md.contains("Long") && long_md.contains("0x64"),
        "expected Long + hex on 100L hover, got:\n{long_md}"
    );

    // 5. Float literal `3.5` shows `Double`.
    let flt_md = hover_at(35, "3.5", 1);
    assert!(
        flt_md.contains("Double"),
        "expected Double on 3.5 hover, got:\n{flt_md}"
    );

    // 6. Char literal `'A'` shows `Char` and Unicode code point `U+0041`.
    let ch_md = hover_at(36, "'A'", 1);
    assert!(
        ch_md.contains("Char") && ch_md.contains("U+0041"),
        "expected Char + U+0041 on 'A' hover, got:\n{ch_md}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
