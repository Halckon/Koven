//! SPEC-0392 §830–§832 端到端 LSP 回归测试（implementation 反向/调用点解析、多行折叠与 typeDefinition）。

use super::*;
use lsp_types::{
    FoldingRange, FoldingRangeKind, FoldingRangeParams, GotoDefinitionResponse, Location,
    TextDocumentIdentifier, TextDocumentPositionParams,
    request::{
        FoldingRangeRequest, GotoImplementation, GotoImplementationParams, GotoTypeDefinition,
        GotoTypeDefinitionParams,
    },
};

fn open_doc(client: &Connection, uri: &lsp_types::Uri, text: &str) {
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
    let _ = receive_diagnostics(client);
}

#[test]
fn implementation_from_override_method_and_concrete_call_finds_all_sibling_implementations() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch830_impl_override/main.ko"
        .parse()
        .expect("uri");
    let source = concat!(
        "package app\n",
        "interface Greeter {\n",
        "    fun greet(): Int\n",
        "}\n",
        "class Alpha : Greeter {\n",
        "    public override fun greet(): Int = 1\n",
        "    public fun helper(): Int = 0\n",
        "}\n",
        "class Beta : Greeter {\n",
        "    public override fun greet(): Int = 2\n",
        "}\n",
        "class Wrapper(val inner: Alpha) : Greeter by inner\n",
        "fun demo(a: Alpha): Int {\n",
        "    val x = a.greet()\n",
        "    return x + a.helper()\n",
        "}\n",
    );
    open_doc(&client, &uri, source);

    let request_impls = |id: i32, needle: &str, occ: usize, col_delta: u32| -> Vec<Location> {
        let base = position_of(source, needle, occ);
        let pos = Position::new(base.line, base.character + col_delta);
        send_request(
            &client,
            RequestId::from(id),
            GotoImplementation::METHOD,
            serde_json::to_value(GotoImplementationParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: pos,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .expect("implementation params"),
        );
        let resp = receive_response(&client);
        let res: Option<GotoDefinitionResponse> =
            serde_json::from_value(resp.response_result.expect("implementation result"))
                .expect("typed implementation");
        match res {
            None => Vec::new(),
            Some(GotoDefinitionResponse::Scalar(loc)) => vec![loc],
            Some(GotoDefinitionResponse::Array(locs)) => locs,
            Some(GotoDefinitionResponse::Link(links)) => links
                .into_iter()
                .map(|l| Location::new(l.target_uri, l.target_selection_range))
                .collect(),
        }
    };

    let alpha_line = position_of(source, "public override fun greet(): Int = 1", 0).line;
    let beta_line = position_of(source, "public override fun greet(): Int = 2", 0).line;
    let wrapper_line = position_of(source, "by inner", 0).line;

    // 1. Cursor on `override fun greet` in Alpha must find Alpha, Beta, and Wrapper delegation.
    let from_override = request_impls(10, "public override fun greet(): Int = 1", 0, 20);
    let override_lines: Vec<u32> = from_override.iter().map(|l| l.range.start.line).collect();
    assert_eq!(
        override_lines,
        vec![alpha_line, beta_line, wrapper_line],
        "implementation from override method must list all implementations + delegations, got {from_override:?}"
    );

    // 2. Cursor on concrete call site `a.greet()` must also find Alpha, Beta, and Wrapper delegation.
    let from_call = request_impls(11, "a.greet()", 0, 2);
    let call_lines: Vec<u32> = from_call.iter().map(|l| l.range.start.line).collect();
    assert_eq!(
        call_lines,
        vec![alpha_line, beta_line, wrapper_line],
        "implementation from concrete override call site must list all implementations, got {from_call:?}"
    );

    // 3. Non-overriding concrete method `helper` must still return empty.
    let from_helper = request_impls(12, "a.helper()", 0, 2);
    assert!(
        from_helper.is_empty(),
        "non-overriding concrete method must not return implementations, got {from_helper:?}"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

#[test]
fn folding_ranges_cover_multiline_primary_constructor_calls_and_if_conditions() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch831_folding_extra/main.ko"
        .parse()
        .expect("uri");
    let source = concat!(
        "package app\n",
        "class Config(\n",
        "    val host: String,\n",
        "    val port: Int\n",
        ") {\n",
        "    fun label(): String = host\n",
        "}\n",
        "fun build(a: Boolean, b: Boolean): Config {\n",
        "    if (\n",
        "        a &&\n",
        "        b\n",
        "    ) {\n",
        "        return Config(\n",
        "            host = \"prod\",\n",
        "            port = 443\n",
        "        )\n",
        "    }\n",
        "    return Config(\n",
        "        host = \"dev\",\n",
        "        port = 8080\n",
        "    )\n",
        "}\n",
    );
    open_doc(&client, &uri, source);

    send_request(
        &client,
        RequestId::from(20_i32),
        FoldingRangeRequest::METHOD,
        serde_json::to_value(FoldingRangeParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("foldingRange params"),
    );
    let resp = receive_response(&client);
    let ranges: Option<Vec<FoldingRange>> =
        serde_json::from_value(resp.response_result.expect("foldingRange result"))
            .expect("typed foldingRange");
    let ranges = ranges.unwrap_or_default();

    let has_region = |start: u32, end: u32| -> bool {
        ranges.iter().any(|r| {
            r.kind == Some(FoldingRangeKind::Region) && r.start_line == start && r.end_line == end
        })
    };

    // 1. Multi-line primary constructor `(` on line 1 .. `)` on line 4 -> end_line 3.
    let ctor_start = position_of(source, "class Config(", 0).line;
    let ctor_close = position_of(source, ") {", 0).line;
    assert!(
        has_region(ctor_start, ctor_close - 1),
        "expected folding region for multi-line primary constructor ({ctor_start}..{}), got {ranges:?}",
        ctor_close - 1
    );

    // 2. Multi-line `if (\n a &&\n b\n ) { ... }` starting at `if (` line through body close - 1.
    let if_start = position_of(source, "if (", 0).line;
    let if_close = position_of(source, "    }\n    return", 0).line;
    assert!(
        has_region(if_start, if_close - 1),
        "expected folding region for multi-line `if` expression ({if_start}..{}), got {ranges:?}",
        if_close - 1
    );

    // 3. Multi-line `Config(\n host = "dev",\n port = 8080\n )` call expression.
    let call_start = position_of(source, "return Config(", 1).line;
    let call_close = position_of(source, "port = 8080\n    )", 0).line + 1;
    assert!(
        has_region(call_start, call_close - 1),
        "expected folding region for multi-line call ({call_start}..{}), got {ranges:?}",
        call_close - 1
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

#[test]
fn type_definition_resolves_function_method_declarations_and_generic_method_calls() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch832_typedef_callable/main.ko"
        .parse()
        .expect("uri");
    let source = concat!(
        "package app\n",
        "value class Point(val x: Int)\n",
        "class Box<T: Copyable>(val item: T) {\n",
        "    public fun unwrap(): T = item\n",
        "}\n",
        "interface Repo {\n",
        "    fun fetch(): Point\n",
        "}\n",
        "class Factory {\n",
        "    public fun makePoint(): Point = Point(1)\n",
        "    companion {\n",
        "        public fun create(): Point = Point(3)\n",
        "    }\n",
        "}\n",
        "fun <T: Copyable> identity(x: T): T = x\n",
        "fun buildPoint(): Point = Point(2)\n",
        "fun demo(box: Box<Point>, f: Factory): Point {\n",
        "    val a = box.unwrap()\n",
        "    val b = f.makePoint()\n",
        "    val c = identity(Point(4))\n",
        "    return buildPoint()\n",
        "}\n",
    );
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: uri.clone(),
                language_id: "koven".to_owned(),
                version: 1,
                text: source.to_owned(),
            },
        })
        .expect("didOpen"),
    );
    let diags = receive_diagnostics(&client);
    assert!(
        diags.diagnostics.is_empty(),
        "expected clean test source, got {:?}",
        diags.diagnostics
    );

    let point_decl_pos = position_of(source, "Point", 0);
    let request_typedef = |id: i32, needle: &str, occ: usize, col_delta: u32| -> Option<Location> {
        let base = position_of(source, needle, occ);
        let pos = Position::new(base.line, base.character + col_delta);
        send_request(
            &client,
            RequestId::from(id),
            GotoTypeDefinition::METHOD,
            serde_json::to_value(GotoTypeDefinitionParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: pos,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .expect("typeDefinition params"),
        );
        let resp = receive_response(&client);
        let res: Option<GotoDefinitionResponse> =
            serde_json::from_value(resp.response_result.expect("typeDefinition result"))
                .expect("typed typeDefinition");
        match res {
            Some(GotoDefinitionResponse::Scalar(loc)) => Some(loc),
            Some(GotoDefinitionResponse::Array(mut locs)) => locs.pop(),
            _ => None,
        }
    };

    // 1. Cursor on top-level function declaration `buildPoint` -> jumps to `Point`.
    let loc1 = request_typedef(30, "fun buildPoint", 0, 4)
        .expect("typeDefinition on function declaration must jump to nominal return type");
    assert_eq!(loc1.range.start, point_decl_pos);

    // 2. Cursor on interface abstract method declaration `fetch` -> jumps to `Point`.
    let loc2 = request_typedef(31, "fun fetch", 0, 4)
        .expect("typeDefinition on interface method declaration must jump to nominal return type");
    assert_eq!(loc2.range.start, point_decl_pos);

    // 3. Cursor on companion method declaration `create` -> jumps to `Point`.
    let loc3 = request_typedef(32, "public fun create", 0, 11)
        .expect("typeDefinition on companion method declaration must jump to nominal return type");
    assert_eq!(loc3.range.start, point_decl_pos);

    // 4. Cursor on generic free-function call callee `identity` in `identity(Point(4))` -> jumps to `Point`.
    let loc4 = request_typedef(33, "identity(Point(4))", 0, 2).expect(
        "typeDefinition on generic call callee must jump to substituted nominal return type",
    );
    assert_eq!(loc4.range.start, point_decl_pos);

    // 5. Cursor on generic method call `unwrap` in `box.unwrap()` -> jumps to substituted `Point`.
    let loc5 = request_typedef(34, "box.unwrap()", 0, 4)
        .expect("typeDefinition on generic method call must jump to substituted nominal type");
    assert_eq!(loc5.range.start, point_decl_pos);

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}
