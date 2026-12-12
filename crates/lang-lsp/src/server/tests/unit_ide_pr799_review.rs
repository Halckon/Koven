//! PR #799 静态审查 5 项 P2 修复回归测试：
//! 1. `Map.withValue` 签名修正为 `withValue(key: K, action: (borrow V) -> Unit): Boolean`
//! 2. `List`/`MutableList`/`Array` 的 `getOrNull` 与 `Map`/`MutableMap` 的 `get` 遵循 `Copyable`（及 `Map.get` 非可空值）约束
//! 3. `signatureHelp` 在同名局部非函数绑定遮蔽类实例方法时不再错误回退到实例方法
//! 4. `textDocument/selectionRange` 在 token 边界 `a|+b` 选中 `+` 而非左侧相邻的 `a`
//! 5. 泛型构造调用悬停保留主构造字段的 `var` 可变性关键字而非硬编码 `val`

use super::*;

#[test]
fn pr799_p2_1_map_with_value_signature_matches_v072_spec() {
    use lsp_types::{
        CompletionParams, CompletionResponse, Hover, HoverContents, HoverParams, SignatureHelp,
        SignatureHelpParams, TextDocumentPositionParams,
        request::{Completion, HoverRequest, SignatureHelpRequest},
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///pr799_p2_1_with_value/main.ko"
        .parse()
        .expect("uri");
    let src = "\
fun demo(m: Map<String, Int>): Boolean {
    return m.withValue(\"k\", { v -> val _x = v })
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

    // 1. Hover on `withValue`
    let p_hover = position_of(src, "withValue", 0);
    send_request(
        &client,
        RequestId::from(2001_i32),
        HoverRequest::METHOD,
        serde_json::to_value(HoverParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: p_hover,
            },
            work_done_progress_params: Default::default(),
        })
        .expect("hover req"),
    );
    let hover: Hover =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("hover decode");
    let HoverContents::Markup(m) = hover.contents else {
        panic!("expected markup hover");
    };
    assert!(
        m.value
            .contains("fun withValue(key: String, action: (borrow Int) -> Unit): Boolean"),
        "unexpected hover for Map.withValue:\n{}",
        m.value
    );

    // 2. Signature help on `m.withValue("k", { ... })`
    let p_sig = {
        let p = position_of(src, "withValue(\"k\", ", 0);
        Position::new(p.line, p.character + "withValue(\"k\", ".len() as u32)
    };
    send_request(
        &client,
        RequestId::from(2002_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: p_sig,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sig req"),
    );
    let sig: SignatureHelp =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("sig decode");
    assert_eq!(
        sig.signatures[0].label,
        "fun withValue(key: String, action: (borrow Int) -> Unit): Boolean"
    );

    // 3. Completion detail on `m.withV|`
    let live_src = "\
fun demo(m: Map<String, Int>): Boolean {
    return m.withV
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
                text: live_src.to_owned(),
            }],
        })
        .expect("change"),
    );
    let _ = receive_diagnostics(&client);
    let p_comp = {
        let p = position_of(live_src, "m.withV", 0);
        Position::new(p.line, p.character + "m.withV".len() as u32)
    };
    send_request(
        &client,
        RequestId::from(2003_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri),
                position: p_comp,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("comp req"),
    );
    let resp: CompletionResponse =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("comp decode");
    let items = match resp {
        CompletionResponse::Array(items) => items,
        CompletionResponse::List(list) => list.items,
    };
    let wv = items
        .iter()
        .find(|i| i.label == "withValue")
        .expect("withValue completion item");
    assert_eq!(
        wv.detail.as_deref(),
        Some("(key: String, action: (borrow Int) -> Unit) -> Boolean")
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn pr799_p2_2_container_completion_respects_copyable_and_non_nullable_constraints() {
    use lsp_types::{
        CompletionParams, CompletionResponse, TextDocumentPositionParams, request::Completion,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///pr799_p2_2_copyable/main.ko".parse().expect("uri");
    let src = "\
value class Pair(val a: Int, val b: Int)
value class Named(val label: String)

fun f1(moveList: List<String>) {
    val _a = moveList.
}
fun f2(copyList: List<Pair>) {
    val _a = copyList.
}
fun f3(moveValList: MutableList<Named>) {
    val _a = moveValList.
}
fun <C: Copyable> f4(copyTpList: List<C>) {
    val _a = copyTpList.
}
fun <M> f5(moveTpList: List<M>) {
    val _a = moveTpList.
}
fun f6(moveMap: Map<Int, String>) {
    val _a = moveMap.
}
fun f7(nullMap: Map<Int, Int?>) {
    val _a = nullMap.
}
fun f8(copyMap: Map<Int, Int>) {
    val _a = copyMap.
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
    let _ = receive_diagnostics(&client);

    let labels_after = |req_id: i32, needle: &str| -> Vec<String> {
        let p = position_of(src, needle, 0);
        let pos = Position::new(p.line, p.character + needle.len() as u32);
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
            .expect("comp req"),
        );
        let resp: CompletionResponse =
            serde_json::from_value(receive_response(&client).response_result.expect("ok"))
                .expect("comp decode");
        let items = match resp {
            CompletionResponse::Array(items) => items,
            CompletionResponse::List(list) => list.items,
        };
        items.into_iter().map(|i| i.label).collect()
    };

    let move_list = labels_after(2010, "moveList.");
    assert!(move_list.contains(&"size".to_owned()));
    assert!(
        !move_list.contains(&"getOrNull".to_owned()),
        "List<String> must not suggest getOrNull: {move_list:?}"
    );

    let copy_list = labels_after(2011, "copyList.");
    assert!(
        copy_list.contains(&"getOrNull".to_owned()),
        "List<Pair> (Copyable value class) should suggest getOrNull: {copy_list:?}"
    );

    let move_val_list = labels_after(2012, "moveValList.");
    assert!(
        !move_val_list.contains(&"getOrNull".to_owned()),
        "MutableList<Named> (contains String) must not suggest getOrNull: {move_val_list:?}"
    );

    let copy_tp_list = labels_after(2013, "copyTpList.");
    assert!(
        copy_tp_list.contains(&"getOrNull".to_owned()),
        "List<C: Copyable> should suggest getOrNull: {copy_tp_list:?}"
    );

    let move_tp_list = labels_after(2014, "moveTpList.");
    assert!(
        !move_tp_list.contains(&"getOrNull".to_owned()),
        "List<M> (unconstrained) must not suggest getOrNull: {move_tp_list:?}"
    );

    let move_map = labels_after(2015, "moveMap.");
    assert!(move_map.contains(&"withValue".to_owned()));
    assert!(
        !move_map.contains(&"get".to_owned()),
        "Map<Int, String> must not suggest get: {move_map:?}"
    );

    let null_map = labels_after(2016, "nullMap.");
    assert!(null_map.contains(&"withValue".to_owned()));
    assert!(
        !null_map.contains(&"get".to_owned()),
        "Map<Int, Int?> (nullable value) must not suggest get: {null_map:?}"
    );

    let copy_map = labels_after(2017, "copyMap.");
    assert!(
        copy_map.contains(&"get".to_owned()),
        "Map<Int, Int> should suggest get: {copy_map:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn pr799_p2_3_signature_help_does_not_leak_shadowed_instance_method() {
    use lsp_types::{
        SignatureHelp, SignatureHelpParams, TextDocumentPositionParams,
        request::SignatureHelpRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///pr799_p2_3_shadow/main.ko".parse().expect("uri");
    let src = "\
class Runner {
    fun run(x: Int): Int = x + 1

    fun test(): Int {
        val run = 1
        return run(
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
    let _ = receive_diagnostics(&client);

    let pos = {
        let p = position_of(src, "return run(", 0);
        Position::new(p.line, p.character + "return run(".len() as u32)
    };
    send_request(
        &client,
        RequestId::from(2020_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri),
                position: pos,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sig req"),
    );
    let sig: Option<SignatureHelp> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("sig decode");
    assert!(
        sig.is_none(),
        "local `val run = 1` shadows `fun run(x: Int)`, so signatureHelp must be None, got: {sig:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn pr799_p2_4_selection_range_at_token_boundary_picks_right_token() {
    use lsp_types::{SelectionRange, SelectionRangeParams, request::SelectionRangeRequest};

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///pr799_p2_4_boundary/main.ko".parse().expect("uri");
    let src = "\
fun add(a: Int, b: Int): Int = a+b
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

    let pos_plus = {
        let p = position_of(src, "a+b", 0);
        Position::new(p.line, p.character + 1)
    };
    send_request(
        &client,
        RequestId::from(2030_i32),
        SelectionRangeRequest::METHOD,
        serde_json::to_value(SelectionRangeParams {
            text_document: TextDocumentIdentifier::new(uri),
            positions: vec![pos_plus],
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("sel req"),
    );
    let ranges: Vec<SelectionRange> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("sel decode");
    assert_eq!(ranges.len(), 1);
    assert_eq!(
        ranges[0].range.start, pos_plus,
        "at `a|+b`, innermost selection should start at `+`, not `a`: {:?}",
        ranges[0]
    );
    assert_eq!(
        ranges[0].range.end,
        Position::new(pos_plus.line, pos_plus.character + 1),
        "at `a|+b`, innermost selection should be `+`: {:?}",
        ranges[0]
    );
    let parent = ranges[0].parent.as_deref().expect("parent `a+b`");
    assert_eq!(parent.range.start, position_of(src, "a+b", 0));

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn pr799_p2_5_generic_constructor_hover_preserves_var_mutability() {
    use lsp_types::{
        Hover, HoverContents, HoverParams, TextDocumentPositionParams, request::HoverRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///pr799_p2_5_var_field/main.ko".parse().expect("uri");
    let src = "\
class Cell<T: Copyable>(val id: Int, var value: T)

fun demo(): Cell<Int> = Cell(1, 42)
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

    let pos = position_of(src, "Cell(1, 42)", 0);
    send_request(
        &client,
        RequestId::from(2040_i32),
        HoverRequest::METHOD,
        serde_json::to_value(HoverParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri),
                position: pos,
            },
            work_done_progress_params: Default::default(),
        })
        .expect("hover req"),
    );
    let hover: Hover =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("hover decode");
    let HoverContents::Markup(m) = hover.contents else {
        panic!("expected markup hover");
    };
    assert!(
        m.value.contains("class Cell(val id: Int, var value: Int)"),
        "expected `var value: Int` in generic constructor hover, got:\n{}",
        m.value
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
