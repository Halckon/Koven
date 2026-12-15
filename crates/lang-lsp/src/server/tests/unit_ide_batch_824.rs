//! SPEC-0392 §824–§826 回归测试：
//! - §824: `this` 表达式在 `textDocument/documentHighlight` 中按所属方法作用域高亮全部 `this` 出现位置，区分 `inout` 接收者写入（`WRITE`）与普通读取（`READ`），且不跨方法串扰
//! - §825: `textDocument/selectionRange`（智能扩展选区）能力声明与多光标层级选区链（标识符 → 表达式 → 语句/成员 → 类/函数 → 整文件）
//! - §826: `super<Iface>.member(...)` 中 `super` 关键字的 `textDocument/hover`（展示实例化后的目标父接口类型）与 `textDocument/typeDefinition`（跳转到父接口声明，且不污染 `prepareRename`）

use super::*;

fn pos_in(src: &str, needle: &str, col_offset: u32) -> Position {
    let p = position_of(src, needle, 0);
    Position::new(p.line, p.character + col_offset)
}

#[test]
fn spec_0392_824_document_highlight_on_this_scoped_with_write_read() {
    use lsp_types::{
        DocumentHighlight, DocumentHighlightKind, DocumentHighlightParams,
        TextDocumentPositionParams, request::DocumentHighlightRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch824_this_hl/main.ko".parse().expect("uri");
    let src = "\
class Counter(var n: Int) {
    inout fun bump() {
        this.n = this.n + 1
    }

    inout fun bumpAndRead(): Int {
        this.bump()
        val first = this.n
        return first + this.n
    }

    fun readOnly(): Int {
        return this.n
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
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    // Highlight `this` inside `bumpAndRead`: should return 3 highlights (1 WRITE on `this.bump()`, 2 READs),
    // and must NOT include `this` from `bump` or `readOnly`.
    let pos_bump_and_read = pos_in(src, "this.bump()", 0);
    send_request(
        &client,
        RequestId::from(1930_i32),
        DocumentHighlightRequest::METHOD,
        serde_json::to_value(DocumentHighlightParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: pos_bump_and_read,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("hl req"),
    );
    let highlights: Vec<DocumentHighlight> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("hl decode");
    assert_eq!(
        highlights.len(),
        3,
        "expected 3 `this` highlights in `bumpAndRead`, got: {highlights:?}"
    );
    let expected_write = pos_in(src, "this.bump()", 0);
    let expected_read_1 = pos_in(src, "val first = this.n", 12);
    let expected_read_2 = pos_in(src, "return first + this.n", 15);
    assert_eq!(highlights[0].range.start, expected_write);
    assert_eq!(
        highlights[0].kind,
        Some(DocumentHighlightKind::WRITE),
        "expected WRITE on inout receiver `this.bump()`, got: {:?}",
        highlights[0]
    );
    assert_eq!(highlights[1].range.start, expected_read_1);
    assert_eq!(highlights[1].kind, Some(DocumentHighlightKind::READ));
    assert_eq!(highlights[2].range.start, expected_read_2);
    assert_eq!(highlights[2].kind, Some(DocumentHighlightKind::READ));

    // Highlight `this` inside `readOnly`: should return only 1 READ highlight.
    send_request(
        &client,
        RequestId::from(1931_i32),
        DocumentHighlightRequest::METHOD,
        serde_json::to_value(DocumentHighlightParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri),
                position: pos_in(src, "return this.n", 7),
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("hl req 2"),
    );
    let highlights2: Vec<DocumentHighlight> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("hl decode 2");
    assert_eq!(
        highlights2.len(),
        1,
        "expected 1 `this` highlight in `readOnly`, got: {highlights2:?}"
    );
    assert_eq!(highlights2[0].kind, Some(DocumentHighlightKind::READ));

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_825_selection_range_smart_expand() {
    use lsp_types::{
        SelectionRange, SelectionRangeParams, SelectionRangeProviderCapability,
        request::SelectionRangeRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));

    send_request(
        &client,
        RequestId::from(1_i32),
        Initialize::METHOD,
        serde_json::to_value(InitializeParams::default()).expect("init"),
    );
    let init_res: InitializeResult =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("init res");
    assert!(
        matches!(
            init_res.capabilities.selection_range_provider,
            Some(SelectionRangeProviderCapability::Simple(true))
        ),
        "expected selection_range_provider = true, got: {:?}",
        init_res.capabilities.selection_range_provider
    );
    send_notification(
        &client,
        Initialized::METHOD,
        serde_json::to_value(InitializedParams {}).expect("initialized"),
    );

    let uri: lsp_types::Uri = "file:///batch825_sel_range/main.ko".parse().expect("uri");
    let src = "\
class Boxed(val v: Int) {
    fun compute(a: Int): Int {
        val total = this.v + a
        return total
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
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    let pos_v = pos_in(src, "this.v + a", 5); // on `v`
    let pos_total = pos_in(src, "return total", 7); // on `total`
    send_request(
        &client,
        RequestId::from(1940_i32),
        SelectionRangeRequest::METHOD,
        serde_json::to_value(SelectionRangeParams {
            text_document: TextDocumentIdentifier::new(uri),
            positions: vec![pos_v, pos_total],
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("sel req"),
    );
    let ranges: Vec<SelectionRange> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("sel decode");
    assert_eq!(ranges.len(), 2, "expected 1 selection chain per position");

    // Walk chain for `v` in `this.v + a`: verify strictly monotonic nesting and >= 5 levels
    // (e.g., `v` -> `this.v` -> `this.v + a` -> `val total = ...` -> block/fun -> class -> file).
    let mut chain = Vec::new();
    let mut cur = Some(&ranges[0]);
    while let Some(sr) = cur {
        chain.push(sr.range);
        cur = sr.parent.as_deref();
    }
    assert!(
        chain.len() >= 5,
        "expected rich nested selection chain (>= 5 levels), got {}: {chain:?}",
        chain.len()
    );
    assert_eq!(chain[0].start, pos_v);
    assert_eq!(
        chain[0].end,
        Position::new(pos_v.line, pos_v.character + 1),
        "innermost selection should be `v`"
    );
    for pair in chain.windows(2) {
        let child = pair[0];
        let parent = pair[1];
        assert!(
            parent.start <= child.start && child.end <= parent.end && parent != child,
            "parent {parent:?} must strictly enclose child {child:?}"
        );
    }
    let outermost = *chain.last().expect("outermost");
    assert_eq!(outermost.start, Position::new(0, 0));

    // Verify second position (`total` in `return total`) also starts on `total`.
    assert_eq!(ranges[1].range.start, pos_total);
    assert_eq!(
        ranges[1].range.end,
        Position::new(pos_total.line, pos_total.character + 5)
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_826_hover_and_type_definition_on_super_keyword() {
    use lsp_types::{
        GotoDefinitionParams, GotoDefinitionResponse, Hover, HoverContents, HoverParams,
        PrepareRenameResponse, TextDocumentPositionParams,
        request::{GotoTypeDefinition, HoverRequest, PrepareRenameRequest},
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch826_super_hover/main.ko".parse().expect("uri");
    let src = "\
interface Base {
    fun tag(): Int = 1
}

interface GenericBase<T> {
    fun weight(): Int = 2
}

class Impl : Base, GenericBase<Int> {
    override fun tag(): Int = super<Base>.tag() + 10
    override fun weight(): Int = super<GenericBase<Int>>.weight() + 20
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

    let pos_super_base = pos_in(src, "super<Base>.tag()", 1);
    send_request(
        &client,
        RequestId::from(1950_i32),
        HoverRequest::METHOD,
        serde_json::to_value(HoverParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: pos_super_base,
            },
            work_done_progress_params: Default::default(),
        })
        .expect("hover base"),
    );
    let hover_base: Hover =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("hover base decode");
    let HoverContents::Markup(m_base) = hover_base.contents else {
        panic!("expected markup hover");
    };
    assert!(
        m_base.value.contains("super: Base"),
        "expected `super: Base`, got:\n{}",
        m_base.value
    );

    let pos_super_gen = pos_in(src, "super<GenericBase<Int>>.weight()", 2);
    send_request(
        &client,
        RequestId::from(1951_i32),
        HoverRequest::METHOD,
        serde_json::to_value(HoverParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: pos_super_gen,
            },
            work_done_progress_params: Default::default(),
        })
        .expect("hover generic"),
    );
    let hover_gen: Hover =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("hover gen decode");
    let HoverContents::Markup(m_gen) = hover_gen.contents else {
        panic!("expected markup hover");
    };
    assert!(
        m_gen.value.contains("super: GenericBase<Int>"),
        "expected `super: GenericBase<Int>`, got:\n{}",
        m_gen.value
    );

    // `typeDefinition` on `super` in `super<GenericBase<Int>>.weight()` should jump to `interface GenericBase`.
    send_request(
        &client,
        RequestId::from(1952_i32),
        GotoTypeDefinition::METHOD,
        serde_json::to_value(GotoDefinitionParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: pos_super_gen,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("typedef req"),
    );
    let td: Option<GotoDefinitionResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("typedef decode");
    let Some(GotoDefinitionResponse::Scalar(loc)) = td else {
        panic!("expected Scalar typeDefinition on `super`, got: {td:?}");
    };
    assert_eq!(loc.range.start, pos_in(src, "interface GenericBase", 10));

    // `prepareRename` on `super` must remain None.
    send_request(
        &client,
        RequestId::from(1953_i32),
        PrepareRenameRequest::METHOD,
        serde_json::to_value(TextDocumentPositionParams {
            text_document: TextDocumentIdentifier::new(uri),
            position: pos_super_base,
        })
        .expect("prepare rename"),
    );
    let prep: Option<PrepareRenameResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("prep decode");
    assert!(
        prep.is_none(),
        "prepareRename on `super` must return None, got: {prep:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
