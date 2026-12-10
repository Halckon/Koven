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
