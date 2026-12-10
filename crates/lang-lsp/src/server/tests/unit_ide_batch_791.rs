//! SPEC-0392 §791+ 端到端 LSP 回归测试。

use super::*;
use lsp_types::{
    SemanticTokensParams, SemanticTokensResult, TextDocumentIdentifier,
    request::SemanticTokensFullRequest,
};

fn decode_semantic_tokens(tokens: &[lsp_types::SemanticToken]) -> Vec<(u32, u32, u32, u32, u32)> {
    let mut line = 0u32;
    let mut col = 0u32;
    let mut out = Vec::with_capacity(tokens.len());
    for tok in tokens {
        if tok.delta_line > 0 {
            line += tok.delta_line;
            col = tok.delta_start;
        } else {
            col += tok.delta_start;
        }
        out.push((
            line,
            col,
            tok.length,
            tok.token_type,
            tok.token_modifiers_bitset,
        ));
    }
    out
}

#[test]
fn semantic_tokens_marks_object_const_val_as_static_and_readonly() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///workspace/app/object_const.ko"
        .parse()
        .expect("uri");
    let source = concat!(
        "package app\n",
        "public object Config {\n",
        "    public const val MAX_RETRIES: Int = 3\n",
        "}\n",
        "fun demo(): Int = Config.MAX_RETRIES\n",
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
    let _ = receive_diagnostics(&client);

    send_request(
        &client,
        RequestId::from(10_i32),
        SemanticTokensFullRequest::METHOD,
        serde_json::to_value(SemanticTokensParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("semanticTokens params"),
    );
    let response = receive_response(&client);
    let result: Option<SemanticTokensResult> =
        serde_json::from_value(response.response_result.expect("semanticTokens result"))
            .expect("typed semanticTokens");
    let SemanticTokensResult::Tokens(tokens) = result.expect("tokens") else {
        panic!("expected full tokens");
    };
    let decoded = decode_semantic_tokens(&tokens.data);

    let decl_pos = position_of(source, "MAX_RETRIES", 0);
    let ref_pos = position_of(source, "MAX_RETRIES", 1);

    let decl_tok = decoded
        .iter()
        .find(|&&(l, c, _, _, _)| l == decl_pos.line && c == decl_pos.character)
        .copied()
        .expect("MAX_RETRIES declaration token");
    let ref_tok = decoded
        .iter()
        .find(|&&(l, c, _, _, _)| l == ref_pos.line && c == ref_pos.character)
        .copied()
        .expect("MAX_RETRIES reference token");

    const TT_VARIABLE: u32 = 10;
    const MOD_DECLARATION: u32 = 1 << 0;
    const MOD_READONLY: u32 = 1 << 1;
    const MOD_STATIC: u32 = 1 << 3;

    assert_eq!(decl_tok.3, TT_VARIABLE);
    assert_ne!(decl_tok.4 & MOD_DECLARATION, 0);
    assert_ne!(decl_tok.4 & MOD_READONLY, 0);
    assert_ne!(
        decl_tok.4 & MOD_STATIC,
        0,
        "singleton object `const val` declaration must carry STATIC modifier"
    );

    assert_eq!(ref_tok.3, TT_VARIABLE);
    assert_eq!(ref_tok.4 & MOD_DECLARATION, 0);
    assert_ne!(ref_tok.4 & MOD_READONLY, 0);
    assert_ne!(
        ref_tok.4 & MOD_STATIC,
        0,
        "singleton object `const val` reference must carry STATIC modifier"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

fn request_hover_text(
    client: &Connection,
    id: RequestId,
    uri: &lsp_types::Uri,
    position: Position,
) -> Option<String> {
    send_request(
        client,
        id.clone(),
        lsp_types::request::HoverRequest::METHOD,
        serde_json::json!({
            "textDocument": { "uri": uri },
            "position": position,
        }),
    );
    let response = receive_response(client);
    assert_eq!(response.id, id);
    let hover: Option<lsp_types::Hover> =
        serde_json::from_value(response.response_result.expect("hover result"))
            .expect("typed hover");
    hover.map(|h| match h.contents {
        lsp_types::HoverContents::Markup(m) => m.value,
        other => panic!("unexpected hover contents: {other:?}"),
    })
}

#[test]
fn hover_on_generic_enum_case_shows_type_arguments_and_substitutes_payload_types() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///workspace/app/generic_enum_hover.ko"
        .parse()
        .expect("uri");
    let source = concat!(
        "package app\n",
        "public enum class Outcome<T> {\n",
        "    Ok(value: T),\n",
        "    Empty,\n",
        "}\n",
        "fun demo(): Outcome<Int> = Outcome.Ok(42)\n",
        "fun empty(): Outcome<String> = Outcome.Empty\n",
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
    let _ = receive_diagnostics(&client);

    // 1. Hover on `Ok` at call site `Outcome.Ok(42)` should show substituted `value: Int` and `Outcome<Int>`.
    let ok_use_pos = position_of(source, "Ok", 1);
    let ok_use_hover = request_hover_text(&client, RequestId::from(20_i32), &uri, ok_use_pos)
        .expect("hover on Outcome.Ok");
    assert!(
        ok_use_hover.contains("enum case Ok(value: Int): Outcome<Int>"),
        "expected substituted generic enum case hover, got:\n{ok_use_hover}"
    );

    // 2. Hover on `Empty` at use site `Outcome.Empty` should show `Outcome<String>`.
    let empty_use_pos = position_of(source, "Empty", 1);
    let empty_use_hover = request_hover_text(&client, RequestId::from(21_i32), &uri, empty_use_pos)
        .expect("hover on Outcome.Empty");
    assert!(
        empty_use_hover.contains("enum case Empty: Outcome<String>"),
        "expected substituted generic unit enum case hover, got:\n{empty_use_hover}"
    );

    // 3. Hover on `Ok` at declaration site should include declared type parameter `Outcome<T>`.
    let ok_decl_pos = position_of(source, "Ok", 0);
    let ok_decl_hover = request_hover_text(&client, RequestId::from(22_i32), &uri, ok_decl_pos)
        .expect("hover on Ok declaration");
    assert!(
        ok_decl_hover.contains("enum case Ok(value: T): Outcome<T>"),
        "expected generic enum case declaration hover with `<T>`, got:\n{ok_decl_hover}"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

#[test]
fn super_interface_dot_completion_includes_inherited_default_methods_and_excludes_abstract_redecl()
{
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///workspace/app/super_inherited_default.ko"
        .parse()
        .expect("uri");
    let source = concat!(
        "package app\n",
        "public interface Base<T> {\n",
        "    public fun echo(v: T): T = v\n",
        "    public fun ping(): Int = 1\n",
        "}\n",
        "public interface Sub : Base<Int> {\n",
        "    public fun ping(): Int\n",
        "}\n",
        "public class Impl : Sub {\n",
        "    public override fun echo(v: Int): Int {\n",
        "        val x = super<Sub>.\n",
        "        return v\n",
        "    }\n",
        "    public override fun ping(): Int = 2\n",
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
    let _ = receive_diagnostics(&client);

    let dot_pos = position_of(source, "super<Sub>.", 0);
    let pos = Position::new(dot_pos.line, dot_pos.character + "super<Sub>.".len() as u32);
    send_request(
        &client,
        RequestId::from(30_i32),
        lsp_types::request::Completion::METHOD,
        serde_json::to_value(lsp_types::CompletionParams {
            text_document_position: lsp_types::TextDocumentPositionParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                position: pos,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("completion params"),
    );
    let response = receive_response(&client);
    assert_eq!(response.id, RequestId::from(30_i32));
    let list: Option<lsp_types::CompletionResponse> =
        serde_json::from_value(response.response_result.expect("completion result"))
            .expect("typed completion");
    let items = match list.expect("completion response") {
        lsp_types::CompletionResponse::Array(items) => items,
        lsp_types::CompletionResponse::List(list) => list.items,
    };

    let echo_item = items.iter().find(|i| i.label == "echo").unwrap_or_else(|| {
        panic!("expected inherited default method `echo` on `super<Sub>.`, got {items:?}")
    });
    assert_eq!(echo_item.kind, Some(lsp_types::CompletionItemKind::METHOD));
    assert_eq!(echo_item.detail.as_deref(), Some("(v: Int) -> Int"));
    // Frontend `super_call_candidates` filters `has_body()` before deduplicating, so `Base.ping`
    // remains callable through `super<Sub>.ping()` even when `Sub` abstractly redeclares it.
    assert!(
        items.iter().any(|i| i.label == "ping"),
        "ancestor default `Base.ping` remains callable via `super<Sub>.`, got {items:?}"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

fn request_signature_help(
    client: &Connection,
    id: RequestId,
    uri: &lsp_types::Uri,
    position: Position,
) -> Option<lsp_types::SignatureHelp> {
    send_request(
        client,
        id.clone(),
        lsp_types::request::SignatureHelpRequest::METHOD,
        serde_json::to_value(lsp_types::SignatureHelpParams {
            text_document_position_params: lsp_types::TextDocumentPositionParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                position,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("signatureHelp params"),
    );
    let response = receive_response(client);
    assert_eq!(response.id, id);
    serde_json::from_value(response.response_result.expect("signatureHelp result"))
        .expect("typed signatureHelp")
}

#[test]
fn super_interface_signature_help_resolves_inherited_default_and_skips_abstract_redecl() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    initialize(&client);

    // 1. `super<Sub>.echo(` should resolve inherited default `Base.echo` with `T -> Int`.
    let echo_uri: lsp_types::Uri = "file:///workspace/app/super_sig_echo.ko"
        .parse()
        .expect("uri");
    let echo_source = concat!(
        "package app\n",
        "public interface Base<T> {\n",
        "    public fun echo(v: T): T = v\n",
        "    public fun ping(x: Int): Int = x\n",
        "}\n",
        "public interface Sub : Base<Int> {\n",
        "    public fun ping(x: Int): Int\n",
        "    public fun onlyAbstract(x: Int): Int\n",
        "}\n",
        "public class Impl : Sub {\n",
        "    public override fun echo(v: Int): Int = super<Sub>.echo(\n",
        "    public override fun ping(x: Int): Int = x\n",
        "    public override fun onlyAbstract(x: Int): Int = x\n",
        "}\n",
    );
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: echo_uri.clone(),
                language_id: "koven".to_owned(),
                version: 1,
                text: echo_source.to_owned(),
            },
        })
        .expect("didOpen"),
    );
    let _ = receive_diagnostics(&client);

    let echo_call = position_of(echo_source, "super<Sub>.echo(", 0);
    let echo_pos = Position::new(
        echo_call.line,
        echo_call.character + "super<Sub>.echo(".len() as u32,
    );
    let echo_help = request_signature_help(&client, RequestId::from(40_i32), &echo_uri, echo_pos)
        .expect("expected signatureHelp for inherited default `super<Sub>.echo(`");
    assert_eq!(echo_help.signatures.len(), 1);
    assert!(
        echo_help.signatures[0].label.contains("v: Int"),
        "expected substituted `v: Int` in `super<Sub>.echo(`, got {:?}",
        echo_help.signatures[0].label
    );

    // 2. `super<Sub>.onlyAbstract(` has no default implementation anywhere, so it must return None.
    let ping_uri: lsp_types::Uri = "file:///workspace/app/super_sig_ping.ko"
        .parse()
        .expect("uri");
    let ping_source = concat!(
        "package app\n",
        "public interface Base<T> {\n",
        "    public fun echo(v: T): T = v\n",
        "    public fun ping(x: Int): Int = x\n",
        "}\n",
        "public interface Sub : Base<Int> {\n",
        "    public fun ping(x: Int): Int\n",
        "    public fun onlyAbstract(x: Int): Int\n",
        "}\n",
        "public class Impl : Sub {\n",
        "    public override fun echo(v: Int): Int = v\n",
        "    public override fun ping(x: Int): Int = x\n",
        "    public override fun onlyAbstract(x: Int): Int = super<Sub>.onlyAbstract(\n",
        "}\n",
    );
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: ping_uri.clone(),
                language_id: "koven".to_owned(),
                version: 1,
                text: ping_source.to_owned(),
            },
        })
        .expect("didOpen"),
    );
    let _ = receive_diagnostics(&client);

    let ping_call = position_of(ping_source, "super<Sub>.onlyAbstract(", 0);
    let ping_pos = Position::new(
        ping_call.line,
        ping_call.character + "super<Sub>.onlyAbstract(".len() as u32,
    );
    let ping_help = request_signature_help(&client, RequestId::from(41_i32), &ping_uri, ping_pos);
    assert!(
        ping_help.is_none(),
        "abstract-only `Sub.onlyAbstract` has no default implementation, got {ping_help:?}"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

#[test]
fn signature_help_substitutes_generic_type_arguments_for_class_and_enum_case_constructors() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///workspace/app/generic_ctor_sig.ko"
        .parse()
        .expect("uri");
    let source = concat!(
        "package app\n",
        "public class Box<T>(public val value: T)\n",
        "public enum class Outcome<T> {\n",
        "    Ok(item: T),\n",
        "}\n",
        "fun makeBox(): Box<Int> = Box(42)\n",
        "fun makeOk(): Outcome<String> = Outcome.Ok(\"hi\")\n",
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
    let _ = receive_diagnostics(&client);

    // 1. Generic class constructor `Box(42)` should substitute `T -> Int`.
    let box_call = position_of(source, "Box(42)", 0);
    let box_pos = Position::new(box_call.line, box_call.character + "Box(".len() as u32);
    let box_help = request_signature_help(&client, RequestId::from(50_i32), &uri, box_pos)
        .expect("signatureHelp for Box(42)");
    assert_eq!(box_help.signatures.len(), 1);
    assert_eq!(
        box_help.signatures[0].label, "Box(value: Int)",
        "expected substituted generic class constructor signature"
    );

    // 2. Generic enum case constructor `Outcome.Ok("hi")` should substitute `T -> String`.
    let ok_call = position_of(source, "Outcome.Ok(\"hi\")", 0);
    let ok_pos = Position::new(ok_call.line, ok_call.character + "Outcome.Ok(".len() as u32);
    let ok_help = request_signature_help(&client, RequestId::from(51_i32), &uri, ok_pos)
        .expect("signatureHelp for Outcome.Ok(\"hi\")");
    assert_eq!(ok_help.signatures.len(), 1);
    assert_eq!(
        ok_help.signatures[0].label, "Ok(item: String)",
        "expected substituted generic enum case constructor signature"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

#[test]
fn signature_help_resolves_inherited_interface_methods_on_singleton_object() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));

    let lib_uri: lsp_types::Uri = "file:///batch796_obj_iface_sig/lib.ko"
        .parse()
        .expect("uri");
    let app_uri: lsp_types::Uri = "file:///batch796_obj_iface_sig/app.ko"
        .parse()
        .expect("uri");
    let lib_source = concat!(
        "package lib\n",
        "public interface Greeter<T> {\n",
        "    public fun greet(target: T): T = target\n",
        "}\n",
        "public object DefaultGreeter : Greeter<String> {}\n",
    );
    let app_source = concat!(
        "package app\n",
        "fun demo(): Int {\n",
        "    val x = lib.DefaultGreeter.greet(\n",
        "    return 0\n",
        "}\n",
    );
    initialize_with_options(
        &client,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "lib/lib.ko", "uri": lib_uri.as_str(), "text": lib_source},
                {"root": "src", "logicalPath": "app/app.ko", "uri": app_uri.as_str(), "text": app_source}
            ]
        }}})),
    );
    let _ = receive_publications(&client, 2);

    let call = position_of(app_source, "lib.DefaultGreeter.greet(", 0);
    let pos = Position::new(
        call.line,
        call.character + "lib.DefaultGreeter.greet(".len() as u32,
    );
    let help = request_signature_help(&client, RequestId::from(60_i32), &app_uri, pos)
        .expect("expected signatureHelp for inherited interface method on singleton object");
    assert_eq!(help.signatures.len(), 1);
    assert_eq!(
        help.signatures[0].label, "fun greet(target: String): String",
        "expected substituted inherited interface method signature on singleton object"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

#[test]
fn generic_enum_case_document_symbol_and_dot_completion_include_type_parameters() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));

    let uri: lsp_types::Uri = "file:///batch797_generic_enum_detail/main.ko"
        .parse()
        .expect("uri");
    let source = concat!(
        "package app\n",
        "public enum class Outcome<T> {\n",
        "    Ok(value: T),\n",
        "    Empty,\n",
        "}\n",
        "fun demo(): Outcome<Int> = Outcome.\n",
    );
    let caps = lsp_types::ClientCapabilities {
        text_document: Some(lsp_types::TextDocumentClientCapabilities {
            document_symbol: Some(lsp_types::DocumentSymbolClientCapabilities {
                hierarchical_document_symbol_support: Some(true),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    initialize_with_capabilities_and_options(&client, caps, None);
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
    let _ = receive_diagnostics(&client);

    // 1. `Outcome.` dot completion must include `<T>` in enum case details.
    let dot_pos = position_of(source, "Outcome.", 0);
    let comp_pos = Position::new(dot_pos.line, dot_pos.character + "Outcome.".len() as u32);
    send_request(
        &client,
        RequestId::from(70_i32),
        lsp_types::request::Completion::METHOD,
        serde_json::to_value(lsp_types::CompletionParams {
            text_document_position: lsp_types::TextDocumentPositionParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                position: comp_pos,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("completion params"),
    );
    let comp_resp = receive_response(&client);
    let comp_val: Option<lsp_types::CompletionResponse> =
        serde_json::from_value(comp_resp.response_result.expect("completion result"))
            .expect("typed completion");
    let items = match comp_val.expect("completion") {
        lsp_types::CompletionResponse::Array(items) => items,
        lsp_types::CompletionResponse::List(list) => list.items,
    };
    let ok_item = items.iter().find(|i| i.label == "Ok").expect("Ok item");
    assert_eq!(ok_item.detail.as_deref(), Some("(value: T) -> Outcome<T>"));
    let empty_item = items
        .iter()
        .find(|i| i.label == "Empty")
        .expect("Empty item");
    assert_eq!(empty_item.detail.as_deref(), Some("Outcome<T>"));

    // 2. Fix syntax so `documentSymbol` runs on a fully typed snapshot and verify `<T>` in children details.
    let valid_source = concat!(
        "package app\n",
        "public enum class Outcome<T> {\n",
        "    Ok(value: T),\n",
        "    Empty,\n",
        "}\n",
        "fun demo(): Outcome<Int> = Outcome.Ok(1)\n",
    );
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: uri.clone(),
                language_id: "koven".to_owned(),
                version: 2,
                text: valid_source.to_owned(),
            },
        })
        .expect("didOpen valid"),
    );
    let _ = receive_diagnostics(&client);

    send_request(
        &client,
        RequestId::from(71_i32),
        lsp_types::request::DocumentSymbolRequest::METHOD,
        serde_json::to_value(lsp_types::DocumentSymbolParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("docSym params"),
    );
    let sym_resp = receive_response(&client);
    let sym_val: Option<lsp_types::DocumentSymbolResponse> =
        serde_json::from_value(sym_resp.response_result.expect("docSym result"))
            .expect("typed docSym");
    let lsp_types::DocumentSymbolResponse::Nested(syms) = sym_val.expect("nested symbols") else {
        panic!("expected nested DocumentSymbols");
    };
    let outcome = syms.iter().find(|s| s.name == "Outcome").expect("Outcome");
    let children = outcome.children.as_ref().expect("children");
    let ok_sym = children.iter().find(|c| c.name == "Ok").expect("Ok");
    assert_eq!(ok_sym.detail.as_deref(), Some("(value: T) -> Outcome<T>"));
    let empty_sym = children.iter().find(|c| c.name == "Empty").expect("Empty");
    assert_eq!(empty_sym.detail.as_deref(), Some("Outcome<T>"));

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

#[test]
fn package_header_completion_suppresses_auto_import_edits_and_call_snippets() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));

    let lib_uri: lsp_types::Uri = "file:///batch798_pkg_header_comp/lib.ko"
        .parse()
        .expect("uri");
    let app_uri: lsp_types::Uri = "file:///batch798_pkg_header_comp/app.ko"
        .parse()
        .expect("uri");
    let lib_source = concat!("package lib\n", "public fun helper(): Int = 1\n");
    let app_source = concat!("package help\n", "fun localHelp(): Int = 2\n");

    let caps = lsp_types::ClientCapabilities {
        text_document: Some(lsp_types::TextDocumentClientCapabilities {
            completion: Some(lsp_types::CompletionClientCapabilities {
                completion_item: Some(lsp_types::CompletionItemCapability {
                    snippet_support: Some(true),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    initialize_with_capabilities_and_options(
        &client,
        caps,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "lib/lib.ko", "uri": lib_uri.as_str(), "text": lib_source},
                {"root": "src", "logicalPath": "app/app.ko", "uri": app_uri.as_str(), "text": app_source}
            ]
        }}})),
    );
    let _ = receive_publications(&client, 2);

    let pkg_line = position_of(app_source, "package help", 0);
    let comp_pos = Position::new(
        pkg_line.line,
        pkg_line.character + "package help".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(80_i32),
        lsp_types::request::Completion::METHOD,
        serde_json::to_value(lsp_types::CompletionParams {
            text_document_position: lsp_types::TextDocumentPositionParams {
                text_document: TextDocumentIdentifier {
                    uri: app_uri.clone(),
                },
                position: comp_pos,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("completion params"),
    );
    let resp = receive_response(&client);
    let comp: Option<lsp_types::CompletionResponse> =
        serde_json::from_value(resp.response_result.expect("completion result"))
            .expect("typed completion");
    let items = match comp.expect("completion") {
        lsp_types::CompletionResponse::Array(items) => items,
        lsp_types::CompletionResponse::List(list) => list.items,
    };

    assert!(
        !items.iter().any(|i| i
            .additional_text_edits
            .as_ref()
            .is_some_and(|e| !e.is_empty())),
        "package header completion must not propose auto-import additionalTextEdits, got {items:?}"
    );
    assert!(
        !items
            .iter()
            .any(|i| i.insert_text_format == Some(lsp_types::InsertTextFormat::SNIPPET)),
        "package header completion must suppress call snippets, got {items:?}"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

#[test]
fn semantic_tokens_marks_object_methods_as_static() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch799_obj_method_static/main.ko"
        .parse()
        .expect("uri");
    let source = concat!(
        "package app\n",
        "public object Runner {\n",
        "    public fun start(): Int = 1\n",
        "}\n",
        "fun demo(): Int = Runner.start()\n",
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
    let _ = receive_diagnostics(&client);

    send_request(
        &client,
        RequestId::from(90_i32),
        SemanticTokensFullRequest::METHOD,
        serde_json::to_value(SemanticTokensParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("semanticTokens params"),
    );
    let response = receive_response(&client);
    let result: Option<SemanticTokensResult> =
        serde_json::from_value(response.response_result.expect("semanticTokens result"))
            .expect("typed semanticTokens");
    let SemanticTokensResult::Tokens(tokens) = result.expect("tokens") else {
        panic!("expected full tokens");
    };
    let decoded = decode_semantic_tokens(&tokens.data);

    let decl_pos = position_of(source, "start", 0);
    let ref_pos = position_of(source, "start", 1);

    let decl_tok = decoded
        .iter()
        .find(|&&(l, c, _, _, _)| l == decl_pos.line && c == decl_pos.character)
        .copied()
        .expect("start declaration token");
    let ref_tok = decoded
        .iter()
        .find(|&&(l, c, _, _, _)| l == ref_pos.line && c == ref_pos.character)
        .copied()
        .expect("start reference token");

    const TT_METHOD: u32 = 7;
    const MOD_DECLARATION: u32 = 1 << 0;
    const MOD_STATIC: u32 = 1 << 3;

    assert_eq!(decl_tok.3, TT_METHOD);
    assert_ne!(decl_tok.4 & MOD_DECLARATION, 0);
    assert_ne!(
        decl_tok.4 & MOD_STATIC,
        0,
        "singleton object method declaration must carry STATIC modifier"
    );

    assert_eq!(ref_tok.3, TT_METHOD);
    assert_eq!(ref_tok.4 & MOD_DECLARATION, 0);
    assert_ne!(
        ref_tok.4 & MOD_STATIC,
        0,
        "singleton object method reference must carry STATIC modifier"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

#[test]
fn auto_import_skips_companionless_class_on_dot_access_but_allows_callable_ref_and_companion() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));

    let lib_uri: lsp_types::Uri = "file:///batch800_class_dot_import/lib.ko"
        .parse()
        .expect("uri");
    let app_uri: lsp_types::Uri = "file:///batch800_class_dot_import/app.ko"
        .parse()
        .expect("uri");
    let lib_source = concat!(
        "package lib\n",
        "public class PlainBox(public val v: Int) {\n",
        "    public fun read(): Int = v\n",
        "}\n",
        "public class WithComp(public val v: Int) {\n",
        "    companion {\n",
        "        public fun create(): WithComp = WithComp(1)\n",
        "    }\n",
        "}\n",
    );
    let app_source = concat!(
        "package app\n",
        "fun a(): Int = PlainBox.missing\n",
        "fun b(): WithComp = WithComp.create()\n",
        "fun c() { val f = PlainBox::read }\n",
    );

    let caps = lsp_types::ClientCapabilities {
        text_document: Some(lsp_types::TextDocumentClientCapabilities {
            code_action: Some(lsp_types::CodeActionClientCapabilities {
                code_action_literal_support: Some(lsp_types::CodeActionLiteralSupport {
                    code_action_kind: lsp_types::CodeActionKindLiteralSupport {
                        value_set: vec![lsp_types::CodeActionKind::QUICKFIX.as_str().to_owned()],
                    },
                }),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    initialize_with_capabilities_and_options(
        &client,
        caps,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "lib/lib.ko", "uri": lib_uri.as_str(), "text": lib_source},
                {"root": "src", "logicalPath": "app/app.ko", "uri": app_uri.as_str(), "text": app_source}
            ]
        }}})),
    );
    let _ = receive_publications(&client, 2);

    let fetch_titles = |id: i32, pos: Position| -> Vec<String> {
        send_request(
            &client,
            RequestId::from(id),
            lsp_types::request::CodeActionRequest::METHOD,
            serde_json::to_value(lsp_types::CodeActionParams {
                text_document: TextDocumentIdentifier {
                    uri: app_uri.clone(),
                },
                range: lsp_types::Range::new(pos, pos),
                context: lsp_types::CodeActionContext::default(),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .expect("codeAction params"),
        );
        let resp = receive_response(&client);
        let actions: Option<lsp_types::CodeActionResponse> =
            serde_json::from_value(resp.response_result.expect("codeAction result"))
                .expect("typed codeAction");
        actions
            .unwrap_or_default()
            .into_iter()
            .filter_map(|a| match a {
                lsp_types::CodeActionOrCommand::CodeAction(ca) => Some(ca.title),
                lsp_types::CodeActionOrCommand::Command(_) => None,
            })
            .collect()
    };

    // 1. `PlainBox.missing`: companionless class on `.` must NOT suggest `Import lib.PlainBox`.
    let dot_titles = fetch_titles(100, position_of(app_source, "PlainBox.missing", 0));
    assert!(
        !dot_titles.iter().any(|t| t == "Import lib.PlainBox"),
        "companionless class on `.` must not suggest auto-import, got {dot_titles:?}"
    );

    // 2. `WithComp.create()`: class with companion on `.` MUST suggest `Import lib.WithComp`.
    let comp_titles = fetch_titles(101, position_of(app_source, "WithComp.create()", 0));
    assert!(
        comp_titles.iter().any(|t| t == "Import lib.WithComp"),
        "class with companion on `.` must suggest auto-import, got {comp_titles:?}"
    );

    // 3. `PlainBox::read`: companionless class on `::` MUST still suggest `Import lib.PlainBox`.
    let ref_titles = fetch_titles(102, position_of(app_source, "PlainBox::read", 0));
    assert!(
        ref_titles.iter().any(|t| t == "Import lib.PlainBox"),
        "class on `::` callable reference must suggest auto-import, got {ref_titles:?}"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}
