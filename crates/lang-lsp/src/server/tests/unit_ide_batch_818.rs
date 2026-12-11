//! SPEC-0392 §818–§820 回归测试：
//! - §818: 内置类型（`String`）与内建泛型容器/智能指针（`MutableList`/`List`/`MutableMap`/`Box`/`Rc`）成员调用的 `signatureHelp`（含闭合调用、实时未闭合调用与具名/位置参数高亮）
//! - §819: 内置/内建泛型类型成员访问与方法调用（`xs.size`/`xs.add`/`ys.getOrNull`/`m.put`/`m2.consume`/`s.clone`/`b.value`/`b.unbox`/`r.share`）的 `hover`
//! - §820: 顶层函数、类成员方法、伴生对象方法及接口方法声明名上的 `textDocument/typeDefinition`（解包返回类型至底层名义类型声明）

use super::*;

#[test]
fn spec_0392_818_signature_help_on_intrinsic_and_string_member_calls() {
    use lsp_types::{
        SignatureHelp, SignatureHelpParams, TextDocumentPositionParams,
        request::SignatureHelpRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch818_intrinsic_sig_help/main.ko"
        .parse()
        .expect("uri");
    let valid_src = "\
value class Num(val v: Int)

fun demo(
    inout xs: MutableList<Int>,
    inout m: MutableMap<String, Int>,
    s: String,
    r: Rc<Num>
): Int {
    xs.insertAt(0, 1)
    m.put(\"k\", 2)
    val _s2 = s.clone()
    val _r2 = r.share()
    val _live = 0
    return xs.size + m.size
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

    let query_sig = |req_id: i32, pos: Position| -> Option<SignatureHelp> {
        send_request(
            &client,
            RequestId::from(req_id),
            SignatureHelpRequest::METHOD,
            serde_json::to_value(SignatureHelpParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier::new(uri.clone()),
                    position: pos,
                },
                work_done_progress_params: Default::default(),
                context: None,
            })
            .expect("sig req"),
        );
        let val = receive_response(&client).response_result.expect("ok");
        serde_json::from_value(val).expect("sig decode")
    };

    // 1. Closed call `xs.insertAt(0, 1)` at second argument -> param 1 (`element: Int`).
    let pos_insert = {
        let p = position_of(valid_src, "xs.insertAt(0, ", 0);
        Position::new(p.line, p.character + "xs.insertAt(0, ".len() as u32)
    };
    let sig_insert = query_sig(1801, pos_insert).expect("xs.insertAt signature");
    assert_eq!(
        sig_insert.signatures[0].label,
        "fun insertAt(index: Int, element: Int): Unit"
    );
    assert_eq!(sig_insert.active_parameter, Some(1));

    // 2. Closed call `m.put("k", 2)` at second argument -> param 1 (`value: Int`).
    let pos_put = {
        let p = position_of(valid_src, "m.put(\"k\", ", 0);
        Position::new(p.line, p.character + "m.put(\"k\", ".len() as u32)
    };
    let sig_put = query_sig(1802, pos_put).expect("m.put signature");
    assert_eq!(
        sig_put.signatures[0].label,
        "fun put(key: String, value: Int): Unit"
    );
    assert_eq!(sig_put.active_parameter, Some(1));

    // 3. Closed zero-arg calls `s.clone()` and `r.share()`.
    let pos_clone = {
        let p = position_of(valid_src, "s.clone(", 0);
        Position::new(p.line, p.character + "s.clone(".len() as u32)
    };
    let sig_clone = query_sig(1803, pos_clone).expect("s.clone signature");
    assert_eq!(sig_clone.signatures[0].label, "fun clone(): String");

    let pos_share = {
        let p = position_of(valid_src, "r.share(", 0);
        Position::new(p.line, p.character + "r.share(".len() as u32)
    };
    let sig_share = query_sig(1804, pos_share).expect("r.share signature");
    assert_eq!(sig_share.signatures[0].label, "fun share(): Rc<Num>");

    // 4. Live unclosed call `m.withValue("k", ` -> recovered receiver type + param 1 (`action: (borrow Int) -> Unit`).
    let live_with_value = valid_src.replace("val _live = 0", "val _live = m.withValue(\"k\", ");
    send_notification(
        &client,
        DidChangeTextDocument::METHOD,
        serde_json::to_value(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier::new(uri.clone(), 2),
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: live_with_value.clone(),
            }],
        })
        .expect("change 2"),
    );
    let _ = receive_diagnostics(&client);
    let pos_wv = {
        let p = position_of(&live_with_value, "m.withValue(\"k\", ", 0);
        Position::new(p.line, p.character + "m.withValue(\"k\", ".len() as u32)
    };
    let sig_wv = query_sig(1805, pos_wv).expect("m.withValue live signature");
    assert_eq!(
        sig_wv.signatures[0].label,
        "fun withValue(key: String, action: (borrow Int) -> Unit): Boolean"
    );
    assert_eq!(sig_wv.active_parameter, Some(1));

    // 5. Non-callable field `xs.size(` must NOT produce a method signature.
    let live_field_call = valid_src.replace("val _live = 0", "val _live = xs.size(");
    send_notification(
        &client,
        DidChangeTextDocument::METHOD,
        serde_json::to_value(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier::new(uri.clone(), 3),
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: live_field_call.clone(),
            }],
        })
        .expect("change 3"),
    );
    let _ = receive_diagnostics(&client);
    let pos_size = {
        let p = position_of(&live_field_call, "xs.size(", 0);
        Position::new(p.line, p.character + "xs.size(".len() as u32)
    };
    assert!(
        query_sig(1806, pos_size).is_none(),
        "field `xs.size(` must not produce a signatureHelp entry"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_819_hover_on_intrinsic_and_string_members() {
    use lsp_types::{
        Hover, HoverContents, HoverParams, TextDocumentPositionParams, request::HoverRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch819_intrinsic_hover/main.ko"
        .parse()
        .expect("uri");
    let src = "\
value class Num(val v: Int)

fun demo(
    inout xs: MutableList<Int>,
    ys: List<Int?>,
    inout m: MutableMap<String, Int>,
    own m2: MutableMap<String, Int>,
    s: String,
    b1: Box<Num>,
    own b2: Box<Num>,
    r: Rc<Num>
): Int {
    xs.add(1)
    val _g = ys.getOrNull(0)
    m.put(\"k\", 2)
    val localM = m2
    val _frozen = localM.consume()
    val _s2 = s.clone()
    val _v1 = b1.value.v
    val _v2 = b2.unbox().v
    val _r2 = r.share()
    return xs.size + _v1 + _v2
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

    let hover_text = |req_id: i32, needle: &str, member_offset: usize| -> String {
        let p = position_of(src, needle, 0);
        let pos = Position::new(p.line, p.character + member_offset as u32);
        send_request(
            &client,
            RequestId::from(req_id),
            HoverRequest::METHOD,
            serde_json::to_value(HoverParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier::new(uri.clone()),
                    position: pos,
                },
                work_done_progress_params: Default::default(),
            })
            .expect("hover req"),
        );
        let val = receive_response(&client).response_result.expect("ok");
        let hover: Hover = serde_json::from_value(val)
            .unwrap_or_else(|e| panic!("expected hover on `{needle}`: {e}"));
        match hover.contents {
            HoverContents::Markup(m) => m.value,
            other => panic!("unexpected hover contents on `{needle}`: {other:?}"),
        }
    };

    let cases = [
        (1810, "xs.add(1)", 3, "fun add(element: Int): Unit"),
        (
            1811,
            "ys.getOrNull(0)",
            3,
            "fun getOrNull(index: Int): Int?",
        ),
        (
            1812,
            "m.put(\"k\", 2)",
            2,
            "fun put(key: String, value: Int): Unit",
        ),
        (
            1813,
            "localM.consume()",
            7,
            "fun consume(): Map<String, Int>",
        ),
        (1814, "s.clone()", 2, "fun clone(): String"),
        (1815, "b1.value.v", 3, "val value: Num"),
        (1816, "b2.unbox().v", 3, "fun unbox(): Num"),
        (1817, "r.share()", 2, "fun share(): Rc<Num>"),
        (1818, "xs.size", 3, "val size: Int"),
    ];
    for (req_id, needle, offset, expected) in cases {
        let md = hover_text(req_id, needle, offset);
        assert!(
            md.contains(expected),
            "hover on `{needle}` should contain `{expected}`, got:\n{md}"
        );
    }

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_820_type_definition_on_function_and_method_declarations() {
    use lsp_types::{
        GotoDefinitionResponse, TextDocumentPositionParams,
        request::{GotoTypeDefinition, GotoTypeDefinitionParams},
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch820_func_type_def/main.ko"
        .parse()
        .expect("uri");
    let src = "\
value class Point(val x: Int, val y: Int)

interface Source {
    fun current(): Point
}

class Builder {
    fun wrap(own b: Box<Point>): Box<Point> = b

    companion {
        fun zero(p: Point?): Point? = p
    }
}

fun make(own xs: List<Point>): List<Point> = xs

fun count(): Int = 1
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

    let point_decl_pos = position_of(src, "Point(val", 0);

    let query_type_def = |req_id: i32, needle: &str| -> Option<GotoDefinitionResponse> {
        let pos = position_of(src, needle, 0);
        send_request(
            &client,
            RequestId::from(req_id),
            GotoTypeDefinition::METHOD,
            serde_json::to_value(GotoTypeDefinitionParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier::new(uri.clone()),
                    position: pos,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .expect("typeDef req"),
        );
        let val = receive_response(&client).response_result.expect("ok");
        serde_json::from_value(val).expect("typeDef decode")
    };

    for (req_id, needle) in [
        (1820, "make(own"),
        (1821, "wrap(own"),
        (1822, "zero(p"),
        (1823, "current():"),
    ] {
        let resp = query_type_def(req_id, needle)
            .unwrap_or_else(|| panic!("expected typeDefinition on `{needle}`"));
        let GotoDefinitionResponse::Scalar(loc) = resp else {
            panic!("expected scalar location for `{needle}`, got: {resp:?}");
        };
        assert_eq!(loc.uri, uri);
        assert_eq!(
            loc.range.start, point_decl_pos,
            "typeDefinition on `{needle}` should jump to `Point`"
        );
    }

    assert!(
        query_type_def(1824, "count():").is_none(),
        "builtin Int return type should not jump to a nominal typeDefinition"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
