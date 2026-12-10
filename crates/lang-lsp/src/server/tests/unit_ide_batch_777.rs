use super::*;

#[test]
fn auto_import_quickfix_offers_interface_with_companion_in_value_position() {
    use lsp_types::{
        ClientCapabilities, CodeActionClientCapabilities, CodeActionContext, CodeActionKind,
        CodeActionKindLiteralSupport, CodeActionLiteralSupport, CodeActionOrCommand,
        CodeActionParams, Range, TextDocumentClientCapabilities, request::CodeActionRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let lib_uri: lsp_types::Uri = "file:///batch777_iface_companion/lib/service.ko"
        .parse()
        .expect("lib uri");
    let app_uri: lsp_types::Uri = "file:///batch777_iface_companion/app/main.ko"
        .parse()
        .expect("app uri");

    let lib_src = "\
package lib

public interface Service {
    companion {
        public fun create(): Int = 42
    }
}

public interface Plain {
    fun run(): Int
}
";
    let app_src = "\
package app

fun main(): Int {
    val a = Service.create()
    val b = Plain
    return a
}
";

    let caps = ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
            code_action: Some(CodeActionClientCapabilities {
                code_action_literal_support: Some(CodeActionLiteralSupport {
                    code_action_kind: CodeActionKindLiteralSupport {
                        value_set: vec![CodeActionKind::QUICKFIX.as_str().to_owned()],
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
                {"root": "src", "logicalPath": "lib/service.ko", "uri": lib_uri.as_str(), "text": lib_src},
                {"root": "src", "logicalPath": "app/main.ko", "uri": app_uri.as_str(), "text": app_src}
            ]
        }}})),
    );
    let _ = receive_publications(&client, 2);

    // 1. `Service.create()` must offer `Import lib.Service` because `Service` has a `companion`.
    let service_pos = position_of(app_src, "Service", 0);
    send_request(
        &client,
        RequestId::from(1340_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(app_uri.clone()),
            range: Range::new(service_pos, service_pos),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::QUICKFIX]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("codeAction Service"),
    );
    let resp1 = receive_response(&client);
    let actions1: Vec<CodeActionOrCommand> =
        serde_json::from_value(resp1.response_result.expect("ok")).expect("actions1");
    assert!(
        actions1.iter().any(|a| matches!(
            a,
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Import lib.Service"
        )),
        "expected `Import lib.Service` QuickFix for interface with companion, got: {actions1:?}"
    );

    // 2. `val b = Plain` must NOT offer `Import lib.Plain` because `Plain` has no companion.
    let plain_pos = position_of(app_src, "Plain", 0);
    send_request(
        &client,
        RequestId::from(1341_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(app_uri),
            range: Range::new(plain_pos, plain_pos),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::QUICKFIX]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("codeAction Plain"),
    );
    let resp2 = receive_response(&client);
    let actions2: Vec<CodeActionOrCommand> =
        serde_json::from_value(resp2.response_result.expect("ok")).expect("actions2");
    assert!(
        !actions2.iter().any(|a| matches!(
            a,
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Import lib.Plain"
        )),
        "must not offer `Import lib.Plain` for companionless interface in value position, got: {actions2:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn semantic_tokens_highlights_package_qualifiers_in_qualified_paths() {
    use lsp_types::{
        SemanticTokensParams, SemanticTokensResult, request::SemanticTokensFullRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let lib_uri: lsp_types::Uri = "file:///batch778_pkg_tokens/a/b/model.ko"
        .parse()
        .expect("lib uri");
    let app_uri: lsp_types::Uri = "file:///batch778_pkg_tokens/app/main.ko"
        .parse()
        .expect("app uri");

    let lib_src = "\
package a.b

public class Point(public val x: Int)
public fun helper(): Int = 1
";
    let app_src = "\
package app

fun main(): Int {
    val p: a.b.Point = a.b.Point(a.b.helper())
    return p.x
}
";

    initialize_with_options(
        &client,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "a/b/model.ko", "uri": lib_uri.as_str(), "text": lib_src},
                {"root": "src", "logicalPath": "app/main.ko", "uri": app_uri.as_str(), "text": app_src}
            ]
        }}})),
    );
    let pubs = receive_publications(&client, 2);
    for p in &pubs {
        assert!(
            p.diagnostics.is_empty(),
            "unexpected diagnostics: {:?}",
            p.diagnostics
        );
    }

    send_request(
        &client,
        RequestId::from(1350_i32),
        SemanticTokensFullRequest::METHOD,
        serde_json::to_value(SemanticTokensParams {
            text_document: TextDocumentIdentifier::new(app_uri),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("semanticTokens"),
    );
    let resp = receive_response(&client);
    let result: SemanticTokensResult =
        serde_json::from_value(resp.response_result.expect("ok")).expect("tokens");
    let SemanticTokensResult::Tokens(tokens) = result else {
        panic!("expected full tokens");
    };

    // Decode absolute `(line, col, length, token_type)` tuples; TT_NAMESPACE == 0.
    let mut decoded = Vec::new();
    let mut line = 0u32;
    let mut col = 0u32;
    for tok in &tokens.data {
        if tok.delta_line > 0 {
            line += tok.delta_line;
            col = tok.delta_start;
        } else {
            col += tok.delta_start;
        }
        decoded.push((line, col, tok.length, tok.token_type));
    }

    // All three `a.b.` occurrences on `val p: a.b.Point = a.b.Point(a.b.helper())` must emit TT_NAMESPACE (0).
    for occ in 0..3 {
        let ab_pos = position_of(app_src, "a.b.", occ);
        assert!(
            decoded.iter().any(|&(l, c, len, tt)| l == ab_pos.line
                && c == ab_pos.character
                && len == 1
                && tt == 0),
            "expected TT_NAMESPACE for `a` in occurrence #{occ} of `a.b.`, decoded: {decoded:?}"
        );
        assert!(
            decoded.iter().any(|&(l, c, len, tt)| {
                l == ab_pos.line && c == ab_pos.character + 2 && len == 1 && tt == 0
            }),
            "expected TT_NAMESPACE for `b` in occurrence #{occ} of `a.b.`, decoded: {decoded:?}"
        );
    }

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn signature_help_prefers_non_zero_arity_overload_when_first_argument_present() {
    use lsp_types::{
        SignatureHelp, SignatureHelpParams, TextDocumentPositionParams,
        request::SignatureHelpRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch779_sig_arity/main.ko".parse().expect("uri");
    let src = "\
fun greet(): Int = 0
fun greet(name: String): Int = 1

fun main(): Int {
    val a = greet()
    val b = greet(\"hi\")
    return a + b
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

    // 1. Empty call `greet(|)` should select the 0-arity overload `fun greet(): Int`.
    let empty_anchor = position_of(src, "greet()", 0);
    let empty_pos = Position::new(empty_anchor.line, empty_anchor.character + 6);
    send_request(
        &client,
        RequestId::from(1360_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: empty_pos,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sigHelp empty"),
    );
    let resp1 = receive_response(&client);
    let sig1: SignatureHelp =
        serde_json::from_value(resp1.response_result.expect("ok")).expect("sig1");
    assert_eq!(sig1.signatures.len(), 2, "expected 2 overloads: {sig1:?}");
    let active1 = sig1.active_signature.expect("active1") as usize;
    assert_eq!(
        sig1.signatures[active1].label, "fun greet(): Int",
        "empty `greet()` should select 0-arity overload, got: {sig1:?}"
    );

    // 2. While typing an incomplete call `greet("hi"|` (no closing `)` yet),
    //    `active_signature` must select `fun greet(name: String): Int`, NOT `fun greet(): Int`.
    let typing_src = "\
fun greet(): Int = 0
fun greet(name: String): Int = 1

fun main(): Int {
    val b = greet(\"hi\"
    return b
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
                text: typing_src.to_owned(),
            }],
        })
        .expect("didChange"),
    );
    let _ = receive_diagnostics(&client);

    let arg_anchor = position_of(typing_src, "greet(\"hi\"", 0);
    let arg_pos = Position::new(arg_anchor.line, arg_anchor.character + 10);
    send_request(
        &client,
        RequestId::from(1361_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri),
                position: arg_pos,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sigHelp arg"),
    );
    let resp2 = receive_response(&client);
    let sig2: SignatureHelp =
        serde_json::from_value(resp2.response_result.expect("ok")).expect("sig2");
    assert_eq!(sig2.signatures.len(), 2, "expected 2 overloads: {sig2:?}");
    let active2 = sig2.active_signature.expect("active2") as usize;
    assert_eq!(
        sig2.signatures[active2].label, "fun greet(name: String): Int",
        "live typing `greet(\"hi\"` should select 1-arity overload, got: {sig2:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn completion_suppresses_call_snippet_before_explicit_type_arguments() {
    use lsp_types::{
        ClientCapabilities, CompletionClientCapabilities, CompletionItemCapability,
        CompletionParams, CompletionResponse, InsertTextFormat, TextDocumentClientCapabilities,
        TextDocumentPositionParams, request::Completion,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let caps = ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
            completion: Some(CompletionClientCapabilities {
                completion_item: Some(CompletionItemCapability {
                    snippet_support: Some(true),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    initialize_with_capabilities_and_options(&client, caps, None);

    let uri: lsp_types::Uri = "file:///batch780_generic_snippet/main.ko"
        .parse()
        .expect("uri");
    let src = "\
class Box<T>(val value: T)
fun <T> identity(own x: T): T = x

fun main(): Int {
    val a = identity<Int>(1)
    val b = identity<Box<Int>>(Box(2))
    return a + b.value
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

    // 1. Cursor inside `ident|ity<Int>(1)` must suppress `identity($1)` snippet.
    let call1 = position_of(src, "identity<Int>(1)", 0);
    let pos1 = Position::new(call1.line, call1.character + 5);
    send_request(
        &client,
        RequestId::from(1370_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: pos1,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("completion 1"),
    );
    let resp1 = receive_response(&client);
    let CompletionResponse::Array(items1) =
        serde_json::from_value(resp1.response_result.expect("ok")).expect("items1")
    else {
        panic!("expected array");
    };
    let item1 = items1
        .iter()
        .find(|i| i.label == "identity")
        .expect("identity item 1");
    assert_eq!(
        item1.insert_text, None,
        "must suppress call snippet before `<Int>(1)`, got: {item1:?}"
    );
    assert_ne!(item1.insert_text_format, Some(InsertTextFormat::SNIPPET));

    // 2. Nested generic arguments `ident|ity<Box<Int>>(Box(2))` must also suppress snippet.
    let call2 = position_of(src, "identity<Box<Int>>(Box(2))", 0);
    let pos2 = Position::new(call2.line, call2.character + 5);
    send_request(
        &client,
        RequestId::from(1371_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: pos2,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("completion 2"),
    );
    let resp2 = receive_response(&client);
    let CompletionResponse::Array(items2) =
        serde_json::from_value(resp2.response_result.expect("ok")).expect("items2")
    else {
        panic!("expected array");
    };
    let item2 = items2
        .iter()
        .find(|i| i.label == "identity")
        .expect("identity item 2");
    assert_eq!(
        item2.insert_text, None,
        "must suppress call snippet before `<Box<Int>>(...)`, got: {item2:?}"
    );

    // 3. Plain call position without `<...>(...)` still emits `identity($1)` snippet.
    let typing_src = "\
class Box<T>(val value: T)
fun <T> identity(own x: T): T = x

fun main(): Int {
    val a = ident
    return 0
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
                text: typing_src.to_owned(),
            }],
        })
        .expect("didChange"),
    );
    let _ = receive_diagnostics(&client);

    let call3 = position_of(typing_src, "ident", 1);
    let pos3 = Position::new(call3.line, call3.character + 5);
    send_request(
        &client,
        RequestId::from(1372_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri),
                position: pos3,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("completion 3"),
    );
    let resp3 = receive_response(&client);
    let CompletionResponse::Array(items3) =
        serde_json::from_value(resp3.response_result.expect("ok")).expect("items3")
    else {
        panic!("expected array");
    };
    let item3 = items3
        .iter()
        .find(|i| i.label == "identity")
        .expect("identity item 3");
    assert_eq!(
        item3.insert_text.as_deref(),
        Some("identity($1)"),
        "plain call position must still emit snippet, got: {item3:?}"
    );
    assert_eq!(item3.insert_text_format, Some(InsertTextFormat::SNIPPET));

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn completion_skips_auto_import_edits_inside_import_statement() {
    use lsp_types::{
        CompletionParams, CompletionResponse, TextDocumentPositionParams, request::Completion,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let lib_uri: lsp_types::Uri = "file:///batch781_import_auto/lib/util.ko"
        .parse()
        .expect("lib uri");
    let app_uri: lsp_types::Uri = "file:///batch781_import_auto/app/main.ko"
        .parse()
        .expect("app uri");

    let lib_src = "\
package lib

public fun helper(): Int = 1
";
    let app_src_import = "\
package app

import hel

fun main(): Int = 0
";
    initialize_with_options(
        &client,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "lib/util.ko", "uri": lib_uri.as_str(), "text": lib_src},
                {"root": "src", "logicalPath": "app/main.ko", "uri": app_uri.as_str(), "text": app_src_import}
            ]
        }}})),
    );
    let _ = receive_publications(&client, 2);

    // 1. Inside `import hel|`, completion must NOT emit auto-import `additionalTextEdits`.
    let imp_anchor = position_of(app_src_import, "import hel", 0);
    let imp_pos = Position::new(
        imp_anchor.line,
        imp_anchor.character + "import hel".len() as u32,
    );
    send_request(
        &client,
        RequestId::from(1380_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(app_uri.clone()),
                position: imp_pos,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("completion in import"),
    );
    let resp1 = receive_response(&client);
    let CompletionResponse::Array(items1) =
        serde_json::from_value(resp1.response_result.expect("ok")).expect("items1")
    else {
        panic!("expected array");
    };
    assert!(
        items1
            .iter()
            .all(|i| i.additional_text_edits.as_ref().is_none_or(Vec::is_empty)),
        "must not offer auto-import additionalTextEdits inside an `import` line, got: {items1:?}"
    );

    // 2. Outside `import` (in function body `val x = hel|`), auto-import completion still works.
    let app_src_body = "\
package app

fun main(): Int {
    val x = hel
    return 0
}
";
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(
                app_uri.clone(),
                "koven".to_owned(),
                1,
                app_src_body.to_owned(),
            ),
        })
        .expect("didOpen"),
    );
    let _ = receive_publications(&client, 2);

    let body_anchor = position_of(app_src_body, "hel", 0);
    let body_pos = Position::new(body_anchor.line, body_anchor.character + 3);
    send_request(
        &client,
        RequestId::from(1381_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(app_uri),
                position: body_pos,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("completion in body"),
    );
    let resp2 = receive_response(&client);
    let CompletionResponse::Array(items2) =
        serde_json::from_value(resp2.response_result.expect("ok")).expect("items2")
    else {
        panic!("expected array");
    };
    let helper = items2
        .iter()
        .find(|i| i.label == "helper")
        .expect("auto-import helper in body");
    assert!(
        helper
            .additional_text_edits
            .as_ref()
            .is_some_and(|edits| edits
                .iter()
                .any(|e| e.new_text.contains("import lib.helper"))),
        "expected auto-import edit for `helper` in body, got: {helper:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn hover_on_overload_set_import_displays_all_overload_signatures() {
    use lsp_types::{
        Hover, HoverContents, HoverParams, TextDocumentPositionParams, request::HoverRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let lib_uri: lsp_types::Uri = "file:///batch782_hover_overload/lib/ops.ko"
        .parse()
        .expect("lib uri");
    let app_uri: lsp_types::Uri = "file:///batch782_hover_overload/app/main.ko"
        .parse()
        .expect("app uri");

    let lib_src = "\
package lib

public fun pick(x: Int): Int = x
public fun pick(x: String): Int = 1
";
    let app_src = "\
package app

import lib.pick

fun main(): Int = pick(1)
";
    initialize_with_options(
        &client,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "lib/ops.ko", "uri": lib_uri.as_str(), "text": lib_src},
                {"root": "src", "logicalPath": "app/main.ko", "uri": app_uri.as_str(), "text": app_src}
            ]
        }}})),
    );
    let pubs = receive_publications(&client, 2);
    for p in &pubs {
        assert!(
            p.diagnostics.is_empty(),
            "unexpected diagnostics: {:?}",
            p.diagnostics
        );
    }

    // 1. Hover on `pick` in `import lib.pick` must display both overloaded signatures.
    let imp_pos = position_of(app_src, "pick", 0);
    send_request(
        &client,
        RequestId::from(1390_i32),
        HoverRequest::METHOD,
        serde_json::to_value(HoverParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(app_uri.clone()),
                position: imp_pos,
            },
            work_done_progress_params: Default::default(),
        })
        .expect("hover import"),
    );
    let resp1 = receive_response(&client);
    let hover1: Hover = serde_json::from_value(resp1.response_result.expect("ok")).expect("hover1");
    let HoverContents::Markup(markup1) = hover1.contents else {
        panic!("expected markup hover");
    };
    assert!(
        markup1.value.contains("public fun pick(x: Int): Int")
            && markup1.value.contains("public fun pick(x: String): Int"),
        "expected both overloads in import hover, got:\n{}",
        markup1.value
    );

    // 2. Hover on resolved call `pick(1)` still shows only the matched Int overload.
    let call_pos = position_of(app_src, "pick", 1);
    send_request(
        &client,
        RequestId::from(1391_i32),
        HoverRequest::METHOD,
        serde_json::to_value(HoverParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(app_uri),
                position: call_pos,
            },
            work_done_progress_params: Default::default(),
        })
        .expect("hover call"),
    );
    let resp2 = receive_response(&client);
    let hover2: Hover = serde_json::from_value(resp2.response_result.expect("ok")).expect("hover2");
    let HoverContents::Markup(markup2) = hover2.contents else {
        panic!("expected markup hover");
    };
    assert!(
        markup2.value.contains("public fun pick(x: Int): Int")
            && !markup2.value.contains("public fun pick(x: String): Int"),
        "resolved call hover should show only matched Int overload, got:\n{}",
        markup2.value
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
