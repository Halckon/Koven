//! SPEC-0392 §833–§835 端到端 LSP 回归测试（Organize Imports、具名实参补全、语法 QuickFix）。

use super::*;
use lsp_types::{
    ClientCapabilities, CodeActionClientCapabilities, CodeActionContext, CodeActionKind,
    CodeActionLiteralSupport, CodeActionOrCommand, CodeActionParams, CodeActionProviderCapability,
    CompletionClientCapabilities, CompletionItem, CompletionItemCapability, CompletionItemKind,
    CompletionParams, CompletionResponse, Range, TextDocumentClientCapabilities,
    TextDocumentIdentifier, TextDocumentPositionParams, TextEdit, WorkspaceEdit,
    request::{CodeActionRequest, Completion},
};

fn initialize_with_full_ide_caps(
    client: &Connection,
    options: Option<serde_json::Value>,
) -> InitializeResult {
    let capabilities = ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
            code_action: Some(CodeActionClientCapabilities {
                code_action_literal_support: Some(CodeActionLiteralSupport {
                    code_action_kind: Default::default(),
                }),
                ..Default::default()
            }),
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
    let mut params = serde_json::to_value(InitializeParams {
        capabilities,
        ..InitializeParams::default()
    })
    .expect("params");
    if let Some(options) = options {
        params["initializationOptions"] = options;
    }
    client
        .sender
        .send(Message::Request(Request {
            id: RequestId::from(1_i32),
            method: Initialize::METHOD.to_owned(),
            params,
        }))
        .expect("initialize request");
    let Message::Response(response) = client.receiver.recv_timeout(TIMEOUT).expect("response")
    else {
        panic!("expected initialize response");
    };
    let result: InitializeResult =
        serde_json::from_value(response.response_result.expect("initialize result"))
            .expect("typed initialize result");
    send_notification(
        client,
        Initialized::METHOD,
        serde_json::to_value(InitializedParams {}).expect("initialized params"),
    );
    result
}

fn open_doc(client: &Connection, uri: &lsp_types::Uri, text: &str) -> PublishDiagnosticsParams {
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
    receive_diagnostics(client)
}

fn change_doc(
    client: &Connection,
    uri: &lsp_types::Uri,
    version: i32,
    text: &str,
) -> PublishDiagnosticsParams {
    send_notification(
        client,
        DidChangeTextDocument::METHOD,
        serde_json::to_value(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier {
                uri: uri.clone(),
                version,
            },
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: text.to_owned(),
            }],
        })
        .expect("didChange"),
    );
    receive_diagnostics(client)
}

fn request_code_actions(
    client: &Connection,
    id: i32,
    uri: &lsp_types::Uri,
    range: Range,
    only: Option<Vec<CodeActionKind>>,
) -> Vec<CodeActionOrCommand> {
    send_request(
        client,
        RequestId::from(id),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            range,
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only,
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("codeAction params"),
    );
    let resp = receive_response(client);
    let actions: Option<Vec<CodeActionOrCommand>> =
        serde_json::from_value(resp.response_result.expect("codeAction result"))
            .expect("typed codeAction");
    actions.unwrap_or_default()
}

fn apply_workspace_edit(source: &str, uri: &lsp_types::Uri, edit: &WorkspaceEdit) -> String {
    let mut edits: Vec<TextEdit> = Vec::new();
    if let Some(changes) = &edit.changes
        && let Some(list) = changes.get(uri)
    {
        edits.extend(list.iter().cloned());
    }
    let pos_to_offset = |text: &str, pos: Position| -> usize {
        let mut line = 0u32;
        let mut line_start = 0usize;
        if pos.line > 0 {
            for (i, b) in text.bytes().enumerate() {
                if b == b'\n' {
                    line += 1;
                    line_start = i + 1;
                    if line == pos.line {
                        break;
                    }
                }
            }
        }
        let mut utf16 = 0u32;
        let mut byte_idx = line_start;
        for ch in text[line_start..].chars() {
            if utf16 >= pos.character {
                break;
            }
            utf16 += ch.len_utf16() as u32;
            byte_idx += ch.len_utf8();
        }
        byte_idx
    };
    let mut byte_edits: Vec<(usize, usize, String)> = edits
        .into_iter()
        .map(|e| {
            (
                pos_to_offset(source, e.range.start),
                pos_to_offset(source, e.range.end),
                e.new_text,
            )
        })
        .collect();
    byte_edits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let mut out = source.to_owned();
    for (s, e, replacement) in byte_edits {
        out.replace_range(s..e, &replacement);
    }
    out
}

fn request_completions(
    client: &Connection,
    id: i32,
    uri: &lsp_types::Uri,
    position: Position,
) -> Vec<CompletionItem> {
    send_request(
        client,
        RequestId::from(id),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                position,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("completion params"),
    );
    let resp = receive_response(client);
    let res: Option<CompletionResponse> =
        serde_json::from_value(resp.response_result.expect("completion result"))
            .expect("typed completion");
    match res {
        Some(CompletionResponse::Array(items)) => items,
        Some(CompletionResponse::List(list)) => list.items,
        None => Vec::new(),
    }
}

#[test]
fn organize_imports_removes_unused_deduplicates_and_sorts_alphabetically() {
    let alpha_uri: lsp_types::Uri = "file:///batch833_organize/model/alpha.ko"
        .parse()
        .expect("alpha uri");
    let beta_uri: lsp_types::Uri = "file:///batch833_organize/model/beta.ko"
        .parse()
        .expect("beta uri");
    let gamma_uri: lsp_types::Uri = "file:///batch833_organize/model/gamma.ko"
        .parse()
        .expect("gamma uri");
    let main_uri: lsp_types::Uri = "file:///batch833_organize/app/main.ko"
        .parse()
        .expect("main uri");

    let alpha_src = "package model\npublic class Alpha(public val a: Int)\n";
    let beta_src = "package model\npublic class Beta(public val b: Int)\n";
    let gamma_src = "package model\npublic class Gamma(public val g: Int)\n";
    let main_src = concat!(
        "package app\n",
        "import model.Gamma\n",
        "import model.Beta\n",
        "import model.Alpha\n",
        "import model.Beta\n",
        "\n",
        "fun make(): Int {\n",
        "    val a = Alpha(1)\n",
        "    val b = Beta(2)\n",
        "    return a.a + b.b\n",
        "}\n",
    );

    let options = serde_json::json!({"koven": {"sourceSet": {
        "schema": "koven.lsp.source-set",
        "version": 1,
        "roots": ["src"],
        "sources": [
            {"root": "src", "logicalPath": "model/alpha.ko", "uri": alpha_uri.as_str(), "text": alpha_src},
            {"root": "src", "logicalPath": "model/beta.ko", "uri": beta_uri.as_str(), "text": beta_src},
            {"root": "src", "logicalPath": "model/gamma.ko", "uri": gamma_uri.as_str(), "text": gamma_src},
            {"root": "src", "logicalPath": "app/main.ko", "uri": main_uri.as_str(), "text": main_src}
        ]
    }}});

    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    let init = initialize_with_full_ide_caps(&client, Some(options));
    let _ = receive_publications(&client, 4);

    // 1. Server capabilities must advertise `source.organizeImports`.
    let advertised = match init.capabilities.code_action_provider {
        Some(CodeActionProviderCapability::Options(opts)) => opts
            .code_action_kinds
            .unwrap_or_default()
            .contains(&CodeActionKind::SOURCE_ORGANIZE_IMPORTS),
        _ => false,
    };
    assert!(
        advertised,
        "server must advertise CodeActionKind::SOURCE_ORGANIZE_IMPORTS"
    );

    // Open main.ko so we can edit and re-check it.
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: main_uri.clone(),
                language_id: "koven".to_owned(),
                version: 1,
                text: main_src.to_owned(),
            },
        })
        .expect("didOpen"),
    );
    let _ = receive_publications(&client, 4);

    // 2. Request `source.organizeImports` -> removes unused Gamma, deduplicates Beta, sorts Alpha before Beta.
    let actions = request_code_actions(
        &client,
        10,
        &main_uri,
        Range::new(Position::new(0, 0), Position::new(0, 0)),
        Some(vec![CodeActionKind::SOURCE_ORGANIZE_IMPORTS]),
    );
    let organize = actions
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca)
                if ca.kind == Some(CodeActionKind::SOURCE_ORGANIZE_IMPORTS) =>
            {
                Some(ca)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected Organize imports action, got {actions:?}"));

    let updated = apply_workspace_edit(
        main_src,
        &main_uri,
        organize.edit.as_ref().expect("organize edit"),
    );
    let expected = concat!(
        "package app\n",
        "import model.Alpha\n",
        "import model.Beta\n",
        "\n",
        "fun make(): Int {\n",
        "    val a = Alpha(1)\n",
        "    val b = Beta(2)\n",
        "    return a.a + b.b\n",
        "}\n",
    );
    assert_eq!(updated, expected);

    // 3. Re-send organized text: zero diagnostics and no-op Organize imports (empty actions).
    let pubs = {
        send_notification(
            &client,
            DidChangeTextDocument::METHOD,
            serde_json::to_value(DidChangeTextDocumentParams {
                text_document: VersionedTextDocumentIdentifier {
                    uri: main_uri.clone(),
                    version: 2,
                },
                content_changes: vec![TextDocumentContentChangeEvent {
                    range: None,
                    range_length: None,
                    text: updated,
                }],
            })
            .expect("didChange"),
        );
        receive_publications(&client, 4)
    };
    let main_diags = pubs
        .into_iter()
        .find(|p| p.uri == main_uri)
        .expect("main diagnostics");
    assert!(
        main_diags.diagnostics.is_empty(),
        "organized file must have zero diagnostics, got {:?}",
        main_diags.diagnostics
    );

    let after_actions = request_code_actions(
        &client,
        11,
        &main_uri,
        Range::new(Position::new(0, 0), Position::new(0, 0)),
        Some(vec![CodeActionKind::SOURCE_ORGANIZE_IMPORTS]),
    );
    assert!(
        after_actions.is_empty(),
        "already-organized imports must not offer a redundant action, got {after_actions:?}"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

#[test]
fn named_argument_completion_at_call_and_constructor_sites() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    let _ = initialize_with_full_ide_caps(&client, None);

    let uri: lsp_types::Uri = "file:///batch834_named_args/main.ko".parse().expect("uri");
    let source = concat!(
        "package app\n",
        "class Config(val host: String, val port: Int, val tls: Boolean)\n",
        "fun connect(host: String, port: Int, inout retries: Int): Int = port + retries\n",
        "fun demo() {\n",
        "    val c1 = Config()\n",
        "    val c2 = Config(\"localhost\", )\n",
        "    val c3 = Config(tls = true, )\n",
        "    val c4 = Config(host = )\n",
        "    val r = connect(po\n",
        "}\n",
    );
    let _ = open_doc(&client, &uri, source);

    let named_labels = |items: &[CompletionItem]| -> Vec<String> {
        items
            .iter()
            .filter(|i| i.kind == Some(CompletionItemKind::PROPERTY) && i.label.ends_with(" ="))
            .map(|i| i.label.clone())
            .collect()
    };

    // 1. Empty constructor call `Config(|)` -> proposes host =, port =, tls = with `insert_text = "<name> = "` (no snippet parens).
    let pos1 = {
        let b = position_of(source, "Config()", 0);
        Position::new(b.line, b.character + "Config(".len() as u32)
    };
    let items1 = request_completions(&client, 20, &uri, pos1);
    assert_eq!(
        named_labels(&items1),
        vec!["host =", "port =", "tls ="],
        "expected all constructor named args, got {items1:?}"
    );
    let host_item = items1.iter().find(|i| i.label == "host =").expect("host =");
    assert_eq!(host_item.insert_text.as_deref(), Some("host = "));
    assert_eq!(host_item.filter_text.as_deref(), Some("host"));

    // 2. Positional first arg already provided `Config("localhost", |)` -> excludes `host =`, proposes `port =`, `tls =`.
    let pos2 = {
        let b = position_of(source, "Config(\"localhost\", )", 0);
        Position::new(b.line, b.character + "Config(\"localhost\", ".len() as u32)
    };
    let items2 = request_completions(&client, 21, &uri, pos2);
    assert_eq!(
        named_labels(&items2),
        vec!["port =", "tls ="],
        "positional arg 0 must exclude `host =`, got {items2:?}"
    );

    // 3. Named arg already provided `Config(tls = true, |)` -> excludes `tls =`, proposes `host =`, `port =`.
    let pos3 = {
        let b = position_of(source, "Config(tls = true, )", 0);
        Position::new(b.line, b.character + "Config(tls = true, ".len() as u32)
    };
    let items3 = request_completions(&client, 22, &uri, pos3);
    assert_eq!(
        named_labels(&items3),
        vec!["host =", "port ="],
        "already-used named arg must exclude `tls =`, got {items3:?}"
    );

    // 4. Value position after `=` (`Config(host = |)`) -> must NOT propose named arguments.
    let pos4 = {
        let b = position_of(source, "Config(host = )", 0);
        Position::new(b.line, b.character + "Config(host = ".len() as u32)
    };
    let items4 = request_completions(&client, 23, &uri, pos4);
    assert!(
        named_labels(&items4).is_empty(),
        "RHS of named argument must not propose named args, got {items4:?}"
    );

    // 5. Unclosed live call with prefix `connect(po|` -> proposes `port =`.
    let pos5 = {
        let b = position_of(source, "connect(po", 0);
        Position::new(b.line, b.character + "connect(po".len() as u32)
    };
    let items5 = request_completions(&client, 24, &uri, pos5);
    assert_eq!(
        named_labels(&items5),
        vec!["port ="],
        "prefix-filtered unclosed call must propose `port =`, got {items5:?}"
    );

    // 6. Declaration parameter list `fun connect(|` -> must NOT propose named arguments.
    let pos6 = {
        let b = position_of(source, "fun connect(", 0);
        Position::new(b.line, b.character + "fun connect(".len() as u32)
    };
    let items6 = request_completions(&client, 25, &uri, pos6);
    assert!(
        named_labels(&items6).is_empty(),
        "function declaration parameter list must not propose named args, got {items6:?}"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

#[test]
fn syntax_quickfixes_remove_trailing_commas_and_legacy_companion_object() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    let _ = initialize_with_full_ide_caps(&client, None);

    // Case 1: Trailing comma in call arguments (L0036).
    let uri1: lsp_types::Uri = "file:///batch835_trailing_call/main.ko"
        .parse()
        .expect("uri1");
    let src1 = "package app\nfun add(a: Int, b: Int): Int = a + b\nfun demo(): Int = add(1, 2,)\n";
    let d1 = open_doc(&client, &uri1, src1);
    assert!(
        d1.diagnostics.iter().any(|d| matches!(
            &d.code,
            Some(lsp_types::NumberOrString::String(s)) if s == "L0036"
        )),
        "expected L0036 on trailing call comma, got {:?}",
        d1.diagnostics
    );
    let comma1 = position_of(src1, "2,)", 0);
    let actions1 = request_code_actions(
        &client,
        30,
        &uri1,
        Range::new(
            Position::new(comma1.line, comma1.character + 1),
            Position::new(comma1.line, comma1.character + 2),
        ),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix1 = actions1
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Remove trailing comma" => Some(ca),
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected Remove trailing comma for L0036, got {actions1:?}"));
    let fixed1 = apply_workspace_edit(src1, &uri1, fix1.edit.as_ref().expect("edit1"));
    let d1_after = change_doc(&client, &uri1, 2, &fixed1);
    assert!(
        d1_after.diagnostics.is_empty(),
        "expected 0 diagnostics after L0036 fix, got {:?}\nsource:\n{fixed1}",
        d1_after.diagnostics
    );

    // Case 2: Trailing comma in function parameters (L0026).
    let uri2: lsp_types::Uri = "file:///batch835_trailing_param/main.ko"
        .parse()
        .expect("uri2");
    let src2 = "package app\nfun add(a: Int, b: Int,): Int = a + b\n";
    let d2 = open_doc(&client, &uri2, src2);
    assert!(
        d2.diagnostics.iter().any(|d| matches!(
            &d.code,
            Some(lsp_types::NumberOrString::String(s)) if s == "L0026"
        )),
        "expected L0026 on trailing param comma, got {:?}",
        d2.diagnostics
    );
    let comma2 = position_of(src2, "Int,)", 0);
    let actions2 = request_code_actions(
        &client,
        31,
        &uri2,
        Range::new(
            Position::new(comma2.line, comma2.character + 3),
            Position::new(comma2.line, comma2.character + 4),
        ),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix2 = actions2
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Remove trailing comma" => Some(ca),
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected Remove trailing comma for L0026, got {actions2:?}"));
    let fixed2 = apply_workspace_edit(src2, &uri2, fix2.edit.as_ref().expect("edit2"));
    let d2_after = change_doc(&client, &uri2, 2, &fixed2);
    assert!(
        d2_after.diagnostics.is_empty(),
        "expected 0 diagnostics after L0026 fix, got {:?}\nsource:\n{fixed2}",
        d2_after.diagnostics
    );

    // Case 3: Legacy `companion object { ... }` (L0077).
    let uri3: lsp_types::Uri = "file:///batch835_companion_object/main.ko"
        .parse()
        .expect("uri3");
    let src3 = concat!(
        "package app\n",
        "class Counter {\n",
        "    companion object {\n",
        "        public fun zero(): Int = 0\n",
        "    }\n",
        "}\n",
    );
    let d3 = open_doc(&client, &uri3, src3);
    assert!(
        d3.diagnostics.iter().any(|d| matches!(
            &d.code,
            Some(lsp_types::NumberOrString::String(s)) if s == "L0077"
        )),
        "expected L0077 on companion object, got {:?}",
        d3.diagnostics
    );
    let obj_pos = position_of(src3, "object", 0);
    let actions3 = request_code_actions(
        &client,
        32,
        &uri3,
        Range::new(
            obj_pos,
            Position::new(obj_pos.line, obj_pos.character + "object".len() as u32),
        ),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix3 = actions3
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Remove legacy 'object' keyword" => {
                Some(ca)
            }
            _ => None,
        })
        .unwrap_or_else(|| {
            panic!("expected Remove legacy 'object' keyword for L0077, got {actions3:?}")
        });
    let fixed3 = apply_workspace_edit(src3, &uri3, fix3.edit.as_ref().expect("edit3"));
    let d3_after = change_doc(&client, &uri3, 2, &fixed3);
    assert!(
        d3_after.diagnostics.is_empty(),
        "expected 0 diagnostics after L0077 fix, got {:?}\nsource:\n{fixed3}",
        d3_after.diagnostics
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}
