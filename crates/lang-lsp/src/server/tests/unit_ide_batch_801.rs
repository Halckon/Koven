//! SPEC-0392 §801+ 端到端 LSP 回归测试。

use super::*;
use lsp_types::{
    CodeActionClientCapabilities, CodeActionContext, CodeActionKind, CodeActionKindLiteralSupport,
    CodeActionLiteralSupport, CodeActionOrCommand, CodeActionParams, CodeActionResponse,
    TextDocumentClientCapabilities, TextDocumentIdentifier, request::CodeActionRequest,
};

fn code_action_client_caps() -> lsp_types::ClientCapabilities {
    lsp_types::ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
            code_action: Some(CodeActionClientCapabilities {
                code_action_literal_support: Some(CodeActionLiteralSupport {
                    code_action_kind: CodeActionKindLiteralSupport {
                        value_set: vec![
                            CodeActionKind::QUICKFIX.as_str().to_owned(),
                            CodeActionKind::REFACTOR_REWRITE.as_str().to_owned(),
                        ],
                    },
                }),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn apply_single_file_edit(source: &str, edit: &lsp_types::WorkspaceEdit) -> String {
    #[allow(clippy::mutable_key_type)]
    let changes = edit.changes.as_ref().expect("changes map");
    let edits = changes.values().next().expect("file edits");
    assert_eq!(edits.len(), 1, "expected single text edit, got {edits:?}");
    let te = &edits[0];
    let to_byte = |pos: Position| -> usize {
        let mut idx = 0usize;
        for (line, segment) in source.split_inclusive('\n').enumerate() {
            if line as u32 == pos.line {
                let mut utf16 = 0u32;
                for (b, ch) in segment.char_indices() {
                    if utf16 == pos.character {
                        return idx + b;
                    }
                    utf16 += ch.len_utf16() as u32;
                }
                return idx + segment.len();
            }
            idx += segment.len();
        }
        source.len()
    };
    let start = to_byte(te.range.start);
    let end = to_byte(te.range.end);
    format!("{}{}{}", &source[..start], te.new_text, &source[end..])
}

#[test]
fn remove_unused_import_consumes_trailing_semicolon_on_standalone_and_shared_lines() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));

    let lib_uri: lsp_types::Uri = "file:///batch801_semi_unused_import/lib.ko"
        .parse()
        .expect("uri");
    let app_uri: lsp_types::Uri = "file:///batch801_semi_unused_import/app.ko"
        .parse()
        .expect("uri");
    let lib_source = concat!(
        "package lib\n",
        "public fun unused(): Int = 1\n",
        "public fun used(): Int = 2\n",
    );
    let app_source = concat!(
        "package app\n",
        "    import lib.unused;\n",
        "import lib.used;\n",
        "fun demo(): Int = used()\n",
    );

    initialize_with_capabilities_and_options(
        &client,
        code_action_client_caps(),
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

    // 1. Standalone indented `import lib.unused;\n` must delete the entire line including `;` and `\n`.
    let pos = position_of(app_source, "import lib.unused", 0);
    send_request(
        &client,
        RequestId::from(10_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier {
                uri: app_uri.clone(),
            },
            range: lsp_types::Range::new(pos, pos),
            context: CodeActionContext::default(),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("codeAction params"),
    );
    let resp = receive_response(&client);
    let actions: Option<CodeActionResponse> =
        serde_json::from_value(resp.response_result.expect("codeAction result"))
            .expect("typed codeAction");
    let remove_action = actions
        .unwrap_or_default()
        .into_iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Remove unused import" => Some(ca),
            _ => None,
        })
        .expect("Remove unused import action");
    let after_standalone =
        apply_single_file_edit(app_source, remove_action.edit.as_ref().expect("edit"));
    assert_eq!(
        after_standalone,
        concat!(
            "package app\n",
            "import lib.used;\n",
            "fun demo(): Int = used()\n",
        ),
        "standalone semicolon-terminated unused import must not leave a stray `;`"
    );

    // 2. Shared line `import lib.unused; import lib.used\n` must delete `import lib.unused; ` cleanly.
    let shared_source = concat!(
        "package app\n",
        "import lib.unused; import lib.used\n",
        "fun demo(): Int = used()\n",
    );
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: app_uri.clone(),
                language_id: "koven".to_owned(),
                version: 2,
                text: shared_source.to_owned(),
            },
        })
        .expect("didOpen"),
    );
    let _ = receive_publications(&client, 2);

    let shared_pos = position_of(shared_source, "import lib.unused", 0);
    send_request(
        &client,
        RequestId::from(11_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier {
                uri: app_uri.clone(),
            },
            range: lsp_types::Range::new(shared_pos, shared_pos),
            context: CodeActionContext::default(),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("codeAction params"),
    );
    let resp2 = receive_response(&client);
    let actions2: Option<CodeActionResponse> =
        serde_json::from_value(resp2.response_result.expect("codeAction result"))
            .expect("typed codeAction");
    let remove_action2 = actions2
        .unwrap_or_default()
        .into_iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Remove unused import" => Some(ca),
            _ => None,
        })
        .expect("Remove unused import action on shared line");
    let after_shared =
        apply_single_file_edit(shared_source, remove_action2.edit.as_ref().expect("edit"));
    assert_eq!(
        after_shared,
        concat!(
            "package app\n",
            "import lib.used\n",
            "fun demo(): Int = used()\n",
        ),
        "shared-line semicolon-terminated unused import must not leave a stray `; `"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

#[test]
fn declaration_name_completion_suppresses_auto_import_edits_and_call_snippets() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));

    let lib_uri: lsp_types::Uri = "file:///batch802_decl_name_comp/lib.ko"
        .parse()
        .expect("uri");
    let app_uri: lsp_types::Uri = "file:///batch802_decl_name_comp/app.ko"
        .parse()
        .expect("uri");
    let lib_source = concat!("package lib\n", "public fun helper(): Int = 1\n");
    let app_source = concat!(
        "package app\n",
        "fun localHelp(): Int = 2\n",
        "fun help\n",
        "val loc\n",
    );

    let caps = lsp_types::ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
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

    let request_items = |id: i32, needle: &str| -> Vec<lsp_types::CompletionItem> {
        let start = position_of(app_source, needle, 0);
        let pos = Position::new(start.line, start.character + needle.len() as u32);
        send_request(
            &client,
            RequestId::from(id),
            lsp_types::request::Completion::METHOD,
            serde_json::to_value(lsp_types::CompletionParams {
                text_document_position: lsp_types::TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier {
                        uri: app_uri.clone(),
                    },
                    position: pos,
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
        match comp.expect("completion") {
            lsp_types::CompletionResponse::Array(items) => items,
            lsp_types::CompletionResponse::List(list) => list.items,
        }
    };

    // 1. At `fun help|`: must NOT propose auto-import `additionalTextEdits` or call snippets.
    let fun_items = request_items(20, "fun help");
    assert!(
        !fun_items.iter().any(|i| i
            .additional_text_edits
            .as_ref()
            .is_some_and(|e| !e.is_empty())),
        "`fun help|` declaration name must not propose auto-import additionalTextEdits, got {fun_items:?}"
    );
    assert!(
        !fun_items
            .iter()
            .any(|i| i.insert_text_format == Some(lsp_types::InsertTextFormat::SNIPPET)),
        "`fun help|` declaration name must suppress call snippets, got {fun_items:?}"
    );

    // 2. At `val loc|`: must NOT emit call snippets like `localHelp()`.
    let val_items = request_items(21, "val loc");
    assert!(
        !val_items
            .iter()
            .any(|i| i.insert_text_format == Some(lsp_types::InsertTextFormat::SNIPPET)),
        "`val loc|` declaration name must suppress call snippets, got {val_items:?}"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

#[test]
fn inlay_hints_skips_synthetic_implicit_lambda_parameter() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch803_implicit_it_inlay/main.ko"
        .parse()
        .expect("uri");
    let source = concat!(
        "package app\n",
        "fun apply(f: (Int) -> Int): Int = f(1)\n",
        "fun demo(): Int {\n",
        "    val explicit = apply({ x -> x + 1 })\n",
        "    return apply({ it + 1 })\n",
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

    send_request(
        &client,
        RequestId::from(30_i32),
        lsp_types::request::InlayHintRequest::METHOD,
        serde_json::to_value(lsp_types::InlayHintParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            range: lsp_types::Range::new(Position::new(0, 0), Position::new(10, 0)),
            work_done_progress_params: Default::default(),
        })
        .expect("inlayHint params"),
    );
    let resp = receive_response(&client);
    let hints: Option<Vec<lsp_types::InlayHint>> =
        serde_json::from_value(resp.response_result.expect("inlayHint result"))
            .expect("typed inlayHint");
    let hints = hints.unwrap_or_default();

    // Explicit lambda param `x` on line 3 MUST still receive `: Int`.
    let x_pos = position_of(source, "{ x ->", 0);
    assert!(
        hints
            .iter()
            .any(|h| h.position.line == x_pos.line && h.position.character == x_pos.character + 3),
        "explicit lambda parameter `x` must still receive an inlay hint, got {hints:?}"
    );

    // Implicit `it` lambda on line 4 MUST NOT receive any synthetic inlay hint on `{`.
    let it_line = position_of(source, "{ it + 1 }", 0).line;
    assert!(
        !hints.iter().any(|h| h.position.line == it_line),
        "implicit lambda parameter `it` must not emit a bogus inlay hint on `{{`, got {hints:?}"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

#[test]
fn completion_exposes_implicit_lambda_parameter_it_in_scope_and_dot_access() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    initialize(&client);

    let request_items = |id: i32,
                         uri: &lsp_types::Uri,
                         source: &str,
                         needle: &str|
     -> Vec<lsp_types::CompletionItem> {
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

        let start = position_of(source, needle, 0);
        let pos = Position::new(start.line, start.character + needle.len() as u32);
        send_request(
            &client,
            RequestId::from(id),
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
        let resp = receive_response(&client);
        let comp: Option<lsp_types::CompletionResponse> =
            serde_json::from_value(resp.response_result.expect("completion result"))
                .expect("typed completion");
        match comp.expect("completion") {
            lsp_types::CompletionResponse::Array(items) => items,
            lsp_types::CompletionResponse::List(list) => list.items,
        }
    };

    // 1. Scope completion inside `{ i| }` must propose `it` with type `Point`.
    let scope_uri: lsp_types::Uri = "file:///batch804_implicit_it_scope/main.ko"
        .parse()
        .expect("uri");
    let scope_source = concat!(
        "package app\n",
        "public class Point(public val x: Int) {\n",
        "    public fun norm(): Int = x\n",
        "}\n",
        "fun withPoint(f: (Point) -> Int): Int = f(Point(1))\n",
        "fun demoScope(): Int = withPoint({ i })\n",
    );
    let scope_items = request_items(40, &scope_uri, scope_source, "{ i");
    let it_item = scope_items
        .iter()
        .find(|i| i.label == "it")
        .unwrap_or_else(|| {
            panic!("expected implicit lambda param `it` in scope completion, got {scope_items:?}")
        });
    assert_eq!(it_item.detail.as_deref(), Some("Point"));

    // 2. Dot completion on `{ it.| }` must expose `Point` members (`x`, `norm`).
    let dot_uri: lsp_types::Uri = "file:///batch804_implicit_it_dot/main.ko"
        .parse()
        .expect("uri");
    let dot_source = concat!(
        "package app\n",
        "public class Point(public val x: Int) {\n",
        "    public fun norm(): Int = x\n",
        "}\n",
        "fun withPoint(f: (Point) -> Int): Int = f(Point(1))\n",
        "fun demoDot(): Int = withPoint({ it. })\n",
    );
    let dot_items = request_items(41, &dot_uri, dot_source, "{ it.");
    assert!(
        dot_items.iter().any(|i| i.label == "x"),
        "expected `Point.x` on `it.` dot completion, got {dot_items:?}"
    );
    assert!(
        dot_items.iter().any(|i| i.label == "norm"),
        "expected `Point.norm` on `it.` dot completion, got {dot_items:?}"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

#[test]
fn semantic_tokens_highlights_implicit_lambda_parameter_it_as_parameter() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch805_implicit_it_tokens/main.ko"
        .parse()
        .expect("uri");
    let source = concat!(
        "package app\n",
        "fun apply(f: (Int) -> Int): Int = f(1)\n",
        "fun demo(): Int = apply({ it + 1 })\n",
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
        RequestId::from(50_i32),
        lsp_types::request::SemanticTokensFullRequest::METHOD,
        serde_json::to_value(lsp_types::SemanticTokensParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("semanticTokens params"),
    );
    let resp = receive_response(&client);
    let result: Option<lsp_types::SemanticTokensResult> =
        serde_json::from_value(resp.response_result.expect("semanticTokens result"))
            .expect("typed semanticTokens");
    let lsp_types::SemanticTokensResult::Tokens(tokens) = result.expect("tokens") else {
        panic!("expected full tokens");
    };

    let mut line = 0u32;
    let mut col = 0u32;
    let mut decoded = Vec::with_capacity(tokens.data.len());
    for tok in &tokens.data {
        if tok.delta_line > 0 {
            line += tok.delta_line;
            col = tok.delta_start;
        } else {
            col += tok.delta_start;
        }
        decoded.push((
            line,
            col,
            tok.length,
            tok.token_type,
            tok.token_modifiers_bitset,
        ));
    }

    const TT_PARAMETER: u32 = 9;
    const MOD_DECLARATION: u32 = 1 << 0;

    let it_pos = position_of(source, "it", 0);
    let it_tok = decoded
        .iter()
        .find(|&&(l, c, _, _, _)| l == it_pos.line && c == it_pos.character)
        .copied()
        .unwrap_or_else(|| {
            panic!("implicit lambda parameter `it` must receive a semantic token, got {decoded:?}")
        });
    assert_eq!(it_tok.2, 2);
    assert_eq!(it_tok.3, TT_PARAMETER);
    assert_eq!(it_tok.4 & MOD_DECLARATION, 0);

    // Ensure no bogus declaration token is emitted on `{`.
    let brace_pos = position_of(source, "{ it", 0);
    assert!(
        !decoded
            .iter()
            .any(|&(l, c, _, _, _)| l == brace_pos.line && c == brace_pos.character),
        "synthetic `it` must not emit a declaration token on `{{`, got {decoded:?}"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}
