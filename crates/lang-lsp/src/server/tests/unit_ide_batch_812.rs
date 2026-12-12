//! SPEC-0392 §812–§814 回归测试：
//! - §812: `super<Repo<Int>>.echo(item)` 处 `textDocument/hover` 按实现类泛型实参替换接口类型参数
//! - §813: 泛型顶层函数调用（`id(42)`）与泛型成员方法调用（`b.combine(n, true)`）处 `textDocument/hover` 替换调用点泛型类型实参
//! - §814: 泛型类构造调用（`Box(42)`、`Box<Int>(7)`）处 `textDocument/hover` 替换构造点泛型类型实参

use super::*;

#[test]
fn spec_0392_812_hover_on_super_generic_interface_method_substitutes_type_args() {
    use lsp_types::{
        Hover, HoverContents, HoverParams, TextDocumentPositionParams, request::HoverRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch812_super_generic_hover/main.ko"
        .parse()
        .expect("uri");
    let src = "\
interface Repo<E : Copyable> {
    public fun echo(item: E): E = item
}

class IntRepo : Repo<Int> {
    public override fun echo(item: Int): Int = super<Repo<Int>>.echo(item)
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

    let super_pos = {
        let p = position_of(src, "super<Repo<Int>>.echo(item)", 0);
        Position::new(p.line, p.character + "super<Repo<Int>>.".len() as u32 + 1)
    };
    send_request(
        &client,
        RequestId::from(1601_i32),
        HoverRequest::METHOD,
        serde_json::to_value(HoverParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri),
                position: super_pos,
            },
            work_done_progress_params: Default::default(),
        })
        .expect("hover super"),
    );
    let resp = receive_response(&client);
    let hover: Hover = serde_json::from_value(resp.response_result.expect("ok")).expect("hover");
    let HoverContents::Markup(m) = hover.contents else {
        panic!("expected markup");
    };
    assert!(
        m.value.contains("fun echo(item: Int): Int"),
        "expected substituted `fun echo(item: Int): Int` on `super<Repo<Int>>.echo(item)`, got:\n{}",
        m.value
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_813_hover_on_generic_function_and_method_call_substitutes_call_type_args() {
    use lsp_types::{
        Hover, HoverContents, HoverParams, TextDocumentPositionParams, request::HoverRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch813_generic_call_hover/main.ko"
        .parse()
        .expect("uri");
    let src = "\
fun <T : Copyable> id(x: T): T = x

class Box<T : Copyable>(val item: T) {
    fun <U : Copyable> combine(a: T, b: U): U = b
}

fun demo(b: Box<Int>): Int {
    val n = id(42)
    val flag = b.combine(n, true)
    return if (flag) { n } else { 0 }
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

    // 1. Hover `id` in `id(42)` -> `fun id(x: Int): Int`.
    let id_pos = position_of(src, "id(42)", 0);
    send_request(
        &client,
        RequestId::from(1610_i32),
        HoverRequest::METHOD,
        serde_json::to_value(HoverParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: id_pos,
            },
            work_done_progress_params: Default::default(),
        })
        .expect("hover id"),
    );
    let hover1: Hover =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("hover1");
    let HoverContents::Markup(m1) = hover1.contents else {
        panic!("expected markup");
    };
    assert!(
        m1.value.contains("fun id(x: Int): Int"),
        "expected substituted `fun id(x: Int): Int` on `id(42)`, got:\n{}",
        m1.value
    );

    // 2. Hover `combine` in `b.combine(n, true)` -> `fun combine(a: Int, b: Boolean): Boolean`.
    let comb_pos = {
        let p = position_of(src, "b.combine(n, true)", 0);
        Position::new(p.line, p.character + 3)
    };
    send_request(
        &client,
        RequestId::from(1611_i32),
        HoverRequest::METHOD,
        serde_json::to_value(HoverParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: comb_pos,
            },
            work_done_progress_params: Default::default(),
        })
        .expect("hover combine"),
    );
    let hover2: Hover =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("hover2");
    let HoverContents::Markup(m2) = hover2.contents else {
        panic!("expected markup");
    };
    assert!(
        m2.value
            .contains("fun combine(a: Int, b: Boolean): Boolean"),
        "expected substituted `fun combine(a: Int, b: Boolean): Boolean` on `b.combine(n, true)`, got:\n{}",
        m2.value
    );

    // 3. Hover `id` at declaration site still shows generic `<T : Copyable>`.
    let decl_pos = position_of(src, "id(x: T)", 0);
    send_request(
        &client,
        RequestId::from(1612_i32),
        HoverRequest::METHOD,
        serde_json::to_value(HoverParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri),
                position: decl_pos,
            },
            work_done_progress_params: Default::default(),
        })
        .expect("hover decl"),
    );
    let hover3: Hover =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("hover3");
    let HoverContents::Markup(m3) = hover3.contents else {
        panic!("expected markup");
    };
    assert!(
        m3.value.contains("fun <T : Copyable> id(x: T): T"),
        "declaration hover should keep generic signature, got:\n{}",
        m3.value
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_814_hover_on_generic_constructor_call_substitutes_type_args() {
    use lsp_types::{
        Hover, HoverContents, HoverParams, TextDocumentPositionParams, request::HoverRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch814_generic_ctor_hover/main.ko"
        .parse()
        .expect("uri");
    let src = "\
class Box<T : Copyable>(val item: T)

fun demo(): Int {
    val a = Box(42)
    val b = Box<Int>(7)
    return a.item + b.item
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

    // 1. Hover `Box` in `Box(42)` -> `class Box(val item: Int)`.
    let pos1 = position_of(src, "Box(42)", 0);
    send_request(
        &client,
        RequestId::from(1620_i32),
        HoverRequest::METHOD,
        serde_json::to_value(HoverParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: pos1,
            },
            work_done_progress_params: Default::default(),
        })
        .expect("hover Box(42)"),
    );
    let hover1: Hover =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("hover1");
    let HoverContents::Markup(m1) = hover1.contents else {
        panic!("expected markup");
    };
    assert!(
        m1.value.contains("class Box(val item: Int)"),
        "expected substituted `class Box(val item: Int)` on `Box(42)`, got:\n{}",
        m1.value
    );

    // 2. Hover `Box` in `Box<Int>(7)` -> `class Box(val item: Int)`.
    let pos2 = position_of(src, "Box<Int>(7)", 0);
    send_request(
        &client,
        RequestId::from(1621_i32),
        HoverRequest::METHOD,
        serde_json::to_value(HoverParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: pos2,
            },
            work_done_progress_params: Default::default(),
        })
        .expect("hover Box<Int>(7)"),
    );
    let hover2: Hover =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("hover2");
    let HoverContents::Markup(m2) = hover2.contents else {
        panic!("expected markup");
    };
    assert!(
        m2.value.contains("class Box(val item: Int)"),
        "expected substituted `class Box(val item: Int)` on `Box<Int>(7)`, got:\n{}",
        m2.value
    );

    // 3. Hover `Box` at declaration keeps generic `<T : Copyable>`.
    let decl_pos = position_of(src, "Box<T", 0);
    send_request(
        &client,
        RequestId::from(1622_i32),
        HoverRequest::METHOD,
        serde_json::to_value(HoverParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri),
                position: decl_pos,
            },
            work_done_progress_params: Default::default(),
        })
        .expect("hover decl"),
    );
    let hover3: Hover =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("hover3");
    let HoverContents::Markup(m3) = hover3.contents else {
        panic!("expected markup");
    };
    assert!(
        m3.value.contains("class Box<T : Copyable>(val item: T)"),
        "declaration hover should keep generic signature, got:\n{}",
        m3.value
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
