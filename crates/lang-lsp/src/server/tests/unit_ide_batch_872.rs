//! SPEC-0392 §872–§874 端到端 LSP 集成测试（适配最新 main `SPEC-0931` 安全调用 `?.`）：
//! - §872 `r?.field` 定义跳转、引用查找、文档高亮、语义 Token、悬停与跨点重命名（含链式 `a?.b?.c` 与泛型 `Box<Int>?`）
//! - §873 安全调用 `?.` 补全过滤（仅返回 Copyable 字段并标注可空结果类型，排除 MoveOnly 字段与方法，支持链式 `user?.pos?.`）
//! - §874 `L0175`（非空接收者 MoveOnly 字段安全访问）QuickFix 与非空接收者多余 `?.` 改写重构

use super::*;
use lsp_types::{
    ClientCapabilities, CodeActionClientCapabilities, CodeActionContext, CodeActionKind,
    CodeActionLiteralSupport, CodeActionOrCommand, CodeActionParams, CodeActionResponse,
    CodeActionTriggerKind, CompletionItem, CompletionItemKind, CompletionParams,
    CompletionResponse, DidChangeTextDocumentParams, DocumentHighlight, DocumentHighlightKind,
    DocumentHighlightParams, Hover, HoverContents, HoverParams, Location, NumberOrString, Range,
    ReferenceContext, ReferenceParams, RenameParams, SemanticTokens, SemanticTokensParams,
    SemanticTokensResult, TextDocumentClientCapabilities, TextDocumentContentChangeEvent,
    TextDocumentIdentifier, TextDocumentPositionParams, TextEdit, Uri,
    VersionedTextDocumentIdentifier, WorkspaceEdit,
    notification::DidChangeTextDocument,
    request::{
        CodeActionRequest, Completion, DocumentHighlightRequest, HoverRequest, References, Rename,
        SemanticTokensFullRequest,
    },
};

fn spawn_server() -> (Connection, thread::JoinHandle<()>) {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || {
        run(server).expect("server exit");
    });
    (client, handle)
}

fn shutdown_server(client: &Connection, handle: thread::JoinHandle<()>) {
    client
        .sender
        .send(Message::Request(Request {
            id: RequestId::from(999_i32),
            method: Shutdown::METHOD.to_owned(),
            params: serde_json::Value::Null,
        }))
        .expect("shutdown");
    let _ = client
        .receiver
        .recv_timeout(TIMEOUT)
        .expect("shutdown resp");
    send_notification(client, Exit::METHOD, serde_json::Value::Null);
    handle.join().expect("join");
}

fn test_uri(name: &str) -> Uri {
    format!("file:///batch872/{name}").parse().expect("uri")
}

fn initialize_server(client: &Connection) -> InitializeResult {
    let capabilities = ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
            code_action: Some(CodeActionClientCapabilities {
                code_action_literal_support: Some(CodeActionLiteralSupport::default()),
                ..CodeActionClientCapabilities::default()
            }),
            ..TextDocumentClientCapabilities::default()
        }),
        ..ClientCapabilities::default()
    };
    let params = serde_json::to_value(InitializeParams {
        capabilities,
        ..InitializeParams::default()
    })
    .expect("params");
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

fn open_doc(client: &Connection, uri: &Uri, text: &str) -> PublishDiagnosticsParams {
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
    uri: &Uri,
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

fn pos_of(text: &str, needle: &str) -> Position {
    let idx = text
        .find(needle)
        .unwrap_or_else(|| panic!("missing needle `{needle}` in:\n{text}"));
    offset_to_pos(text, idx)
}

fn pos_after(text: &str, needle: &str) -> Position {
    let idx = text
        .find(needle)
        .unwrap_or_else(|| panic!("missing needle `{needle}` in:\n{text}"))
        + needle.len();
    offset_to_pos(text, idx)
}

fn offset_to_pos(text: &str, idx: usize) -> Position {
    let prefix = &text[..idx];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() as u32;
    let line_start = prefix.rfind('\n').map_or(0, |i| i + 1);
    let character = text[line_start..idx]
        .chars()
        .map(|c| c.len_utf16() as u32)
        .sum();
    Position::new(line, character)
}

fn send_request_value(
    client: &Connection,
    id: i32,
    method: &str,
    params: serde_json::Value,
) -> serde_json::Value {
    client
        .sender
        .send(Message::Request(Request {
            id: RequestId::from(id),
            method: method.to_owned(),
            params,
        }))
        .expect("send request");
    let Message::Response(resp) = client.receiver.recv_timeout(TIMEOUT).expect("response") else {
        panic!("expected response for {method}");
    };
    assert_eq!(resp.id, RequestId::from(id));
    resp.response_result
        .unwrap_or_else(|e| panic!("request {method} failed with error: {e:?}"))
}

fn apply_edits(text: &str, edits: &[TextEdit]) -> String {
    let line_starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(idx, _)| idx + 1))
        .collect();
    let offset_of = |pos: Position| -> usize {
        let line_start = line_starts[pos.line as usize];
        let mut utf16 = 0u32;
        for (rel, ch) in text[line_start..].char_indices() {
            if utf16 == pos.character {
                return line_start + rel;
            }
            utf16 += ch.len_utf16() as u32;
        }
        line_start + text[line_start..].len()
    };
    let mut spans: Vec<(usize, usize, &str)> = edits
        .iter()
        .map(|e| {
            (
                offset_of(e.range.start),
                offset_of(e.range.end),
                e.new_text.as_str(),
            )
        })
        .collect();
    spans.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let mut out = text.to_owned();
    for (s, e, replacement) in spans {
        out.replace_range(s..e, replacement);
    }
    out
}

fn extract_edits_for(edit: &WorkspaceEdit, uri: &Uri) -> Vec<TextEdit> {
    if let Some(lsp_types::DocumentChanges::Edits(doc_edits)) = &edit.document_changes {
        return doc_edits
            .iter()
            .filter(|de| &de.text_document.uri == uri)
            .flat_map(|de| de.edits.iter())
            .map(|e| match e {
                lsp_types::OneOf::Left(te) => te.clone(),
                lsp_types::OneOf::Right(annotated) => annotated.text_edit.clone(),
            })
            .collect();
    }
    if let Some(lsp_types::DocumentChanges::Operations(ops)) = &edit.document_changes {
        return ops
            .iter()
            .filter_map(|op| match op {
                lsp_types::DocumentChangeOperation::Edit(de) if &de.text_document.uri == uri => {
                    Some(de.edits.iter().map(|e| match e {
                        lsp_types::OneOf::Left(te) => te.clone(),
                        lsp_types::OneOf::Right(annotated) => annotated.text_edit.clone(),
                    }))
                }
                _ => None,
            })
            .flatten()
            .collect();
    }
    if let Some(changes) = &edit.changes {
        return changes.get(uri).cloned().unwrap_or_default();
    }
    Vec::new()
}

fn request_completions(
    client: &Connection,
    id: i32,
    uri: &Uri,
    position: Position,
) -> Vec<CompletionItem> {
    let params = CompletionParams {
        text_document_position: TextDocumentPositionParams::new(
            TextDocumentIdentifier::new(uri.clone()),
            position,
        ),
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
        context: None,
    };
    let val = send_request_value(
        client,
        id,
        Completion::METHOD,
        serde_json::to_value(params).expect("completion params"),
    );
    let resp: Option<CompletionResponse> = serde_json::from_value(val).expect("completion resp");
    match resp {
        Some(CompletionResponse::Array(items)) => items,
        Some(CompletionResponse::List(list)) => list.items,
        None => Vec::new(),
    }
}

fn request_code_actions(
    client: &Connection,
    id: i32,
    uri: &Uri,
    pos: Position,
    only: Option<Vec<CodeActionKind>>,
) -> Vec<lsp_types::CodeAction> {
    let params = CodeActionParams {
        text_document: TextDocumentIdentifier::new(uri.clone()),
        range: Range::new(pos, pos),
        context: CodeActionContext {
            diagnostics: Vec::new(),
            only,
            trigger_kind: Some(CodeActionTriggerKind::INVOKED),
        },
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
    };
    let val = send_request_value(
        client,
        id,
        CodeActionRequest::METHOD,
        serde_json::to_value(params).expect("codeAction params"),
    );
    let result: Option<CodeActionResponse> = serde_json::from_value(val).expect("codeAction resp");
    result
        .unwrap_or_default()
        .into_iter()
        .filter_map(|item| match item {
            CodeActionOrCommand::CodeAction(ca) => Some(ca),
            CodeActionOrCommand::Command(_) => None,
        })
        .collect()
}

fn decode_semantic_tokens(tokens: &SemanticTokens) -> Vec<(u32, u32, u32, u32, u32)> {
    let mut out = Vec::new();
    let mut line = 0u32;
    let mut col = 0u32;
    for tok in &tokens.data {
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

/// SPEC-0392 §872: Safe member access `r?.field` (including chained `a?.b?.c` and generic
/// `Box<Int>?`) participates in definition, references, documentHighlight, hover, semanticTokens,
/// and rename.
#[test]
fn safe_member_supports_definition_references_rename_hover_and_semantic_tokens() {
    let (client, handle) = spawn_server();
    let init = initialize_server(&client);
    let legend = match init.capabilities.semantic_tokens_provider {
        Some(lsp_types::SemanticTokensServerCapabilities::SemanticTokensOptions(opts)) => {
            opts.legend
        }
        Some(lsp_types::SemanticTokensServerCapabilities::SemanticTokensRegistrationOptions(
            opts,
        )) => opts.semantic_tokens_options.legend,
        None => panic!("expected semanticTokens capability"),
    };
    let property_type_idx = legend
        .token_types
        .iter()
        .position(|t| t.as_str() == "property")
        .expect("property semantic token type") as u32;

    let src = concat!(
        "value class Point(val x: Int, val y: Int)\n",
        "class User(val name: String, var age: Int, val origin: Point)\n",
        "class Box<T: Copyable>(val item: T)\n",
        "fun inspect(user: User?, box: Box<Int>?): Int? {\n",
        "    val a = user?.age\n",
        "    val b = user?.origin?.x\n",
        "    val c = box?.item\n",
        "    return a\n",
        "}\n",
    );
    let uri = test_uri("safe_member_nav.ko");
    let diag = open_doc(&client, &uri, src);
    assert!(
        diag.diagnostics.is_empty(),
        "seed must be clean: {:?}",
        diag.diagnostics
    );

    let age_use = pos_after(src, "user?.");
    let x_use = pos_after(src, "user?.origin?.");
    let item_use = pos_after(src, "box?.");

    // 1. Go to Definition on `user?.age`, `user?.origin?.x`, `box?.item`.
    assert_scalar_definition(
        &client,
        RequestId::from(2_i32),
        &uri,
        age_use,
        &uri,
        src,
        "age",
        0,
    );
    assert_scalar_definition(
        &client,
        RequestId::from(3_i32),
        &uri,
        x_use,
        &uri,
        src,
        "x",
        0,
    );
    assert_scalar_definition(
        &client,
        RequestId::from(4_i32),
        &uri,
        item_use,
        &uri,
        src,
        "item",
        0,
    );

    // 2. Find All References on `age` declaration includes `user?.age`.
    let refs_val = send_request_value(
        &client,
        5,
        References::METHOD,
        serde_json::to_value(ReferenceParams {
            text_document_position: TextDocumentPositionParams::new(
                TextDocumentIdentifier::new(uri.clone()),
                pos_of(src, "age: Int"),
            ),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: ReferenceContext {
                include_declaration: true,
            },
        })
        .expect("ref params"),
    );
    let refs: Option<Vec<Location>> = serde_json::from_value(refs_val).expect("refs");
    let refs = refs.unwrap_or_default();
    assert_eq!(
        refs.len(),
        2,
        "expected decl + safe-call ref, got: {refs:?}"
    );
    assert!(
        refs.iter().any(|l| l.range.start == age_use),
        "references must include user?.age: {refs:?}"
    );

    // 3. Document Highlight on `user?.age` highlights both declaration (WRITE) and read (READ).
    let hl_val = send_request_value(
        &client,
        6,
        DocumentHighlightRequest::METHOD,
        serde_json::to_value(DocumentHighlightParams {
            text_document_position_params: TextDocumentPositionParams::new(
                TextDocumentIdentifier::new(uri.clone()),
                age_use,
            ),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("hl params"),
    );
    let highlights: Option<Vec<DocumentHighlight>> = serde_json::from_value(hl_val).expect("hl");
    let highlights = highlights.unwrap_or_default();
    assert_eq!(highlights.len(), 2, "expected 2 highlights: {highlights:?}");
    assert!(
        highlights
            .iter()
            .any(|h| h.range.start == age_use && h.kind == Some(DocumentHighlightKind::READ)),
        "user?.age must be READ highlight: {highlights:?}"
    );

    // 4. Hover on `user?.age` and generic `box?.item` shows substituted nullable result types.
    for (req_id, pos, expected_name, expected_ty) in
        [(7, age_use, "age", "Int?"), (8, item_use, "item", "Int?")]
    {
        let hv = send_request_value(
            &client,
            req_id,
            HoverRequest::METHOD,
            serde_json::to_value(HoverParams {
                text_document_position_params: TextDocumentPositionParams::new(
                    TextDocumentIdentifier::new(uri.clone()),
                    pos,
                ),
                work_done_progress_params: Default::default(),
            })
            .expect("hover params"),
        );
        let hover: Option<Hover> = serde_json::from_value(hv).expect("hover");
        let HoverContents::Markup(markup) = hover.expect("expected hover").contents else {
            panic!("expected markdown hover");
        };
        assert!(
            markup.value.contains(expected_name) && markup.value.contains(expected_ty),
            "expected `{expected_name}` and `{expected_ty}` in hover:\n{}",
            markup.value
        );
    }

    // 5. Semantic tokens emit PROPERTY token for `age` in `user?.age`.
    let sem_val = send_request_value(
        &client,
        9,
        SemanticTokensFullRequest::METHOD,
        serde_json::to_value(SemanticTokensParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("sem params"),
    );
    let sem: Option<SemanticTokensResult> = serde_json::from_value(sem_val).expect("sem");
    let Some(SemanticTokensResult::Tokens(tokens)) = sem else {
        panic!("expected full semantic tokens");
    };
    let decoded = decode_semantic_tokens(&tokens);
    assert!(
        decoded.iter().any(|&(line, col, len, tt, _)| {
            line == age_use.line && col == age_use.character && len == 3 && tt == property_type_idx
        }),
        "expected PROPERTY semantic token at user?.age ({age_use:?}), got: {decoded:?}"
    );

    // 6. Rename `age` from `user?.age` -> `years` updates both declaration and safe-call site cleanly.
    let ren_val = send_request_value(
        &client,
        10,
        Rename::METHOD,
        serde_json::to_value(RenameParams {
            text_document_position: TextDocumentPositionParams::new(
                TextDocumentIdentifier::new(uri.clone()),
                age_use,
            ),
            new_name: "years".to_owned(),
            work_done_progress_params: Default::default(),
        })
        .expect("rename params"),
    );
    let edit: Option<WorkspaceEdit> = serde_json::from_value(ren_val).expect("rename edit");
    let renamed = apply_edits(src, &extract_edits_for(&edit.expect("edit"), &uri));
    assert!(
        renamed.contains("var years: Int") && renamed.contains("val a = user?.years"),
        "unexpected rename result:\n{renamed}"
    );
    let check = change_doc(&client, &uri, 2, &renamed);
    assert!(
        check.diagnostics.is_empty(),
        "renamed file must compile cleanly: {:?}",
        check.diagnostics
    );

    shutdown_server(&client, handle);
}

/// SPEC-0392 §873: Safe-call `?.` completion offers only Copyable nominal fields (formatting
/// nullable details without double `??`), excludes MoveOnly fields and methods, supports chained
/// `user?.pos?.`, and leaves regular `.` completion intact.
#[test]
fn safe_call_completion_filters_to_copyable_fields_only_and_formats_nullable_detail() {
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client);

    // 1. Direct safe-call completion `user?.` on nullable `User?`.
    let src1 = concat!(
        "value class Point(val x: Int, val y: Int)\n",
        "class User(val name: String, val age: Int, val nick: Int?, val pos: Point) {\n",
        "    fun greet(): Int = age\n",
        "}\n",
        "fun f(user: User?): Int {\n",
        "    val v = user?.\n",
        "    return 0\n",
        "}\n",
    );
    let uri1 = test_uri("safe_comp_user.ko");
    let _ = open_doc(&client, &uri1, src1);
    let items1 = request_completions(&client, 2, &uri1, pos_after(src1, "user?."));
    let find1 = |label: &str| items1.iter().find(|i| i.label == label);
    assert_eq!(
        find1("age").and_then(|i| i.detail.as_deref()),
        Some("Int?"),
        "expected Copyable `age` with nullable detail `Int?`, got: {items1:?}"
    );
    assert_eq!(
        find1("age").and_then(|i| i.kind),
        Some(CompletionItemKind::FIELD)
    );
    assert_eq!(
        find1("nick").and_then(|i| i.detail.as_deref()),
        Some("Int?"),
        "already-nullable field must stay `Int?` (no double `??`), got: {items1:?}"
    );
    assert_eq!(
        find1("pos").and_then(|i| i.detail.as_deref()),
        Some("Point?"),
        "expected Copyable value class `pos` with `Point?`, got: {items1:?}"
    );
    assert!(
        find1("name").is_none(),
        "MoveOnly `String` field `name` must NOT be suggested after `?.`, got: {items1:?}"
    );
    assert!(
        find1("greet").is_none(),
        "method `greet` must NOT be suggested after `?.`, got: {items1:?}"
    );

    // 2. Chained safe-call completion `user?.pos?.` recovers `Point?` -> offers `x`, `y`.
    let src2 = concat!(
        "value class Point(val x: Int, val y: Int)\n",
        "class User(val pos: Point)\n",
        "fun f(user: User?): Int {\n",
        "    val v = user?.pos?.\n",
        "    return 0\n",
        "}\n",
    );
    let uri2 = test_uri("safe_comp_chain.ko");
    let _ = open_doc(&client, &uri2, src2);
    let items2 = request_completions(&client, 3, &uri2, pos_after(src2, "user?.pos?."));
    assert!(
        items2
            .iter()
            .any(|i| i.label == "x" && i.detail.as_deref() == Some("Int?")),
        "expected `x: Int?` in chained `user?.pos?.` completion, got: {items2:?}"
    );
    assert!(
        items2
            .iter()
            .any(|i| i.label == "y" && i.detail.as_deref() == Some("Int?")),
        "expected `y: Int?` in chained `user?.pos?.` completion, got: {items2:?}"
    );

    // 3. Generic safe-call completion `box?.` on `Box<Int>?` offers substituted Copyable `value: Int?`
    //    and skips MoveOnly `label: String`.
    let src3 = concat!(
        "class Box<T: Copyable>(val value: T, val label: String)\n",
        "fun f(box: Box<Int>?): Int {\n",
        "    val v = box?.\n",
        "    return 0\n",
        "}\n",
    );
    let uri3 = test_uri("safe_comp_generic.ko");
    let _ = open_doc(&client, &uri3, src3);
    let items3 = request_completions(&client, 4, &uri3, pos_after(src3, "box?."));
    assert!(
        items3
            .iter()
            .any(|i| i.label == "value" && i.detail.as_deref() == Some("Int?")),
        "expected generic `value: Int?`, got: {items3:?}"
    );
    assert!(
        !items3.iter().any(|i| i.label == "label"),
        "MoveOnly `label` must be excluded after `?.`, got: {items3:?}"
    );

    // 4. Regular dot `.` on non-null `User` still offers MoveOnly fields and methods with plain types.
    let src4 = concat!(
        "class User(val name: String, val age: Int) {\n",
        "    fun greet(): Int = age\n",
        "}\n",
        "fun f(user: User): Int {\n",
        "    val v = user.\n",
        "    return 0\n",
        "}\n",
    );
    let uri4 = test_uri("regular_dot_user.ko");
    let _ = open_doc(&client, &uri4, src4);
    let items4 = request_completions(&client, 5, &uri4, pos_after(src4, "user."));
    assert!(
        items4
            .iter()
            .any(|i| i.label == "name" && i.detail.as_deref() == Some("String")),
        "regular `.` must still offer MoveOnly `name: String`, got: {items4:?}"
    );
    assert!(
        items4.iter().any(|i| i.label == "greet"),
        "regular `.` must still offer method `greet`, got: {items4:?}"
    );

    shutdown_server(&client, handle);
}

/// SPEC-0392 §874: `L0175` QuickFix offers `Replace '?.' with '.'` only when receiver is
/// non-nullable, and `refactor.rewrite` offers `Replace unnecessary '?.' with '.'` for valid
/// safe-member accesses on non-nullable receivers (skipping genuinely nullable receivers).
#[test]
fn safe_member_quickfix_and_refactor_handle_l0175_and_unnecessary_safe_call() {
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client);

    // 1. L0175 on non-nullable receiver `user?.name` -> QuickFix `Replace '?.' with '.'`.
    let src1 = concat!(
        "class User(val name: String, val age: Int)\n",
        "fun inspectName(s: String): Int = 0\n",
        "fun readName(user: User): Int = inspectName(user?.name)\n",
    );
    let uri1 = test_uri("l0175_non_null.ko");
    let d1 = open_doc(&client, &uri1, src1);
    assert!(
        d1.diagnostics
            .iter()
            .any(|d| d.code == Some(NumberOrString::String("L0175".to_owned()))),
        "expected L0175, got: {:?}",
        d1.diagnostics
    );
    let a1 = request_code_actions(
        &client,
        2,
        &uri1,
        pos_of(src1, "user?.name"),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix1 = a1
        .iter()
        .find(|a| a.title == "Replace '?.' with '.'")
        .unwrap_or_else(|| panic!("expected L0175 quickfix, got: {a1:?}"));
    assert_eq!(fix1.is_preferred, Some(true));
    let fixed1 = apply_edits(src1, &extract_edits_for(fix1.edit.as_ref().unwrap(), &uri1));
    assert!(
        fixed1.contains("fun readName(user: User): Int = inspectName(user.name)\n"),
        "unexpected L0175 fix result:\n{fixed1}"
    );
    let check1 = change_doc(&client, &uri1, 2, &fixed1);
    assert!(
        check1.diagnostics.is_empty(),
        "L0175 fix on non-null receiver must compile cleanly: {:?}",
        check1.diagnostics
    );

    // 2. Negative check: L0175 on genuinely nullable `user: User?` must NOT suggest `user.name`.
    let src2 = concat!(
        "class User(val name: String, val age: Int)\n",
        "fun readNullable(user: User?): Int {\n",
        "    val n = user?.name\n",
        "    return 0\n",
        "}\n",
    );
    let uri2 = test_uri("l0175_nullable.ko");
    let d2 = open_doc(&client, &uri2, src2);
    assert!(
        d2.diagnostics
            .iter()
            .any(|d| d.code == Some(NumberOrString::String("L0175".to_owned()))),
        "expected L0175 on nullable receiver, got: {:?}",
        d2.diagnostics
    );
    let a2 = request_code_actions(
        &client,
        3,
        &uri2,
        pos_of(src2, "user?.name"),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    assert!(
        !a2.iter().any(|a| a.title == "Replace '?.' with '.'"),
        "must not suggest Replace '?.' with '.' on nullable receiver, got: {a2:?}"
    );

    // 3. Refactor `Replace unnecessary '?.' with '.'` on valid `user: User` -> `user?.age`.
    let src3 = concat!(
        "class User(val name: String, val age: Int)\n",
        "fun nonNullAge(user: User): Int? = user?.age\n",
        "fun nullableAge(user: User?): Int? = user?.age\n",
    );
    let uri3 = test_uri("unnecessary_safe_call.ko");
    let d3 = open_doc(&client, &uri3, src3);
    assert!(
        d3.diagnostics.is_empty(),
        "seed must be clean: {:?}",
        d3.diagnostics
    );
    let non_null_pos = pos_after(src3, "nonNullAge(user: User): Int? = ");
    let a3 = request_code_actions(
        &client,
        4,
        &uri3,
        non_null_pos,
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let refact = a3
        .iter()
        .find(|a| a.title == "Replace unnecessary '?.' with '.'")
        .unwrap_or_else(|| panic!("expected unnecessary safe-call refactor, got: {a3:?}"));
    let fixed3 = apply_edits(
        src3,
        &extract_edits_for(refact.edit.as_ref().unwrap(), &uri3),
    );
    assert!(
        fixed3.contains("fun nonNullAge(user: User): Int? = user.age\n"),
        "unexpected refactor result:\n{fixed3}"
    );
    let check3 = change_doc(&client, &uri3, 2, &fixed3);
    assert!(
        check3.diagnostics.is_empty(),
        "refactored non-null safe-call must compile cleanly: {:?}",
        check3.diagnostics
    );

    // 4. Negative check: genuinely nullable `user: User?` must NOT offer unnecessary `?.` refactor.
    let nullable_pos = pos_after(&fixed3, "nullableAge(user: User?): Int? = ");
    let a4 = request_code_actions(
        &client,
        5,
        &uri3,
        nullable_pos,
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    assert!(
        !a4.iter()
            .any(|a| a.title == "Replace unnecessary '?.' with '.'"),
        "must not offer unnecessary '?.' refactor on nullable receiver, got: {a4:?}"
    );

    shutdown_server(&client, handle);
}
