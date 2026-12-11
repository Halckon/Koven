//! PR #778 独立静态审阅 7 项 P2 发现的端到端 LSP 回归测试。

use super::*;
use lsp_types::{
    CodeActionContext, CodeActionOrCommand, CodeActionParams, CodeActionResponse,
    CompletionClientCapabilities, CompletionItemCapability, CompletionParams, CompletionResponse,
    InsertTextFormat, Range, SignatureHelp, SignatureHelpParams, TextDocumentClientCapabilities,
    TextDocumentIdentifier, TextDocumentPositionParams, TextEdit, WorkspaceEdit,
    request::{CodeActionRequest, Completion, SignatureHelpRequest},
};

fn completion_items(
    client: &Connection,
    id: i32,
    uri: &lsp_types::Uri,
    position: Position,
) -> Vec<lsp_types::CompletionItem> {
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
    let response = receive_response(client);
    assert_eq!(response.id, RequestId::from(id));
    let parsed: Option<CompletionResponse> =
        serde_json::from_value(response.response_result.expect("completion result"))
            .expect("typed completion");
    match parsed.expect("completion response") {
        CompletionResponse::Array(items) => items,
        CompletionResponse::List(list) => list.items,
    }
}

fn fetch_signature_help(
    client: &Connection,
    id: i32,
    uri: &lsp_types::Uri,
    position: Position,
) -> Option<SignatureHelp> {
    send_request(
        client,
        RequestId::from(id),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                position,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("signatureHelp params"),
    );
    let response = receive_response(client);
    assert_eq!(response.id, RequestId::from(id));
    serde_json::from_value(response.response_result.expect("signatureHelp result"))
        .expect("typed signatureHelp")
}

fn fetch_code_actions(
    client: &Connection,
    id: i32,
    uri: &lsp_types::Uri,
    range: Range,
) -> Vec<lsp_types::CodeAction> {
    send_request(
        client,
        RequestId::from(id),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            range,
            context: CodeActionContext::default(),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("codeAction params"),
    );
    let response = receive_response(client);
    assert_eq!(response.id, RequestId::from(id));
    let parsed: Option<CodeActionResponse> =
        serde_json::from_value(response.response_result.expect("codeAction result"))
            .expect("typed codeAction");
    parsed
        .unwrap_or_default()
        .into_iter()
        .filter_map(|item| match item {
            CodeActionOrCommand::CodeAction(ca) => Some(ca),
            CodeActionOrCommand::Command(_) => None,
        })
        .collect()
}

fn apply_workspace_edits_for_uri(text: &str, uri: &lsp_types::Uri, edit: &WorkspaceEdit) -> String {
    let mut edits: Vec<TextEdit> = if let Some(changes) = &edit.changes {
        changes.get(uri).cloned().unwrap_or_default()
    } else if let Some(lsp_types::DocumentChanges::Operations(ops)) = &edit.document_changes {
        ops.iter()
            .filter_map(|op| match op {
                lsp_types::DocumentChangeOperation::Edit(tde) if &tde.text_document.uri == uri => {
                    Some(tde.edits.iter().filter_map(|e| match e {
                        lsp_types::OneOf::Left(te) => Some(te.clone()),
                        lsp_types::OneOf::Right(_) => None,
                    }))
                }
                _ => None,
            })
            .flatten()
            .collect()
    } else {
        Vec::new()
    };
    let pos_to_byte = |pos: Position| -> usize {
        let mut line = 0u32;
        let mut line_start = 0usize;
        for (idx, ch) in text.char_indices() {
            if line == pos.line {
                break;
            }
            if ch == '\n' {
                line += 1;
                line_start = idx + 1;
            }
        }
        let mut utf16 = 0u32;
        for (rel, ch) in text[line_start..].char_indices() {
            if utf16 >= pos.character {
                return line_start + rel;
            }
            utf16 += ch.len_utf16() as u32;
        }
        text.len()
    };
    edits.sort_by_key(|e| {
        (
            std::cmp::Reverse(pos_to_byte(e.range.start)),
            std::cmp::Reverse(pos_to_byte(e.range.end)),
        )
    });
    let mut out = text.to_owned();
    for te in edits {
        let start = pos_to_byte(te.range.start);
        let end = pos_to_byte(te.range.end);
        out.replace_range(start..end, &te.new_text);
    }
    out
}

fn snippet_capabilities() -> lsp_types::ClientCapabilities {
    lsp_types::ClientCapabilities {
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
    }
}

fn code_action_capabilities() -> lsp_types::ClientCapabilities {
    lsp_types::ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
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
    }
}

/// PR #778 P2 #1: 当子接口抽象重声明祖先已有默认实现的 `ping` 时，前端允许调用 `super<Sub>.ping(x)`，
/// LSP 的 `super<Sub>.pi|` 补全与 `super<Sub>.ping(|` 签名帮助也必须暴露祖先默认方法。
#[test]
fn pr778_p2_1_super_completion_and_signature_help_expose_ancestor_default_past_abstract_redecl() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    initialize(&client);

    // 1. Verify frontend accepts `super<Sub>.ping(x)` with zero diagnostics.
    let valid_uri: lsp_types::Uri = "file:///pr778/p2_1_valid.ko".parse().expect("uri");
    let valid_source = concat!(
        "package app\n",
        "public interface Base {\n",
        "    public fun ping(x: Int): Int = x\n",
        "}\n",
        "public interface Sub : Base {\n",
        "    public fun ping(x: Int): Int\n",
        "}\n",
        "public class Impl : Sub {\n",
        "    public override fun ping(x: Int): Int = super<Sub>.ping(x)\n",
        "}\n",
    );
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: valid_uri.clone(),
                language_id: "koven".to_owned(),
                version: 1,
                text: valid_source.to_owned(),
            },
        })
        .expect("didOpen"),
    );
    let diags = receive_diagnostics(&client);
    assert!(
        diags.diagnostics.is_empty(),
        "frontend must accept `super<Sub>.ping(x)`, got diagnostics: {:?}",
        diags.diagnostics
    );

    // 2. Completion at `super<Sub>.pi|` must include `ping`.
    let comp_uri: lsp_types::Uri = "file:///pr778/p2_1_comp.ko".parse().expect("uri");
    let comp_source = concat!(
        "package app\n",
        "public interface Base {\n",
        "    public fun ping(x: Int): Int = x\n",
        "}\n",
        "public interface Sub : Base {\n",
        "    public fun ping(x: Int): Int\n",
        "}\n",
        "public class Impl : Sub {\n",
        "    public override fun ping(x: Int): Int {\n",
        "        val y = super<Sub>.pi\n",
        "        return x\n",
        "    }\n",
        "}\n",
    );
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: comp_uri.clone(),
                language_id: "koven".to_owned(),
                version: 1,
                text: comp_source.to_owned(),
            },
        })
        .expect("didOpen comp"),
    );
    let _ = receive_diagnostics(&client);
    let pi_pos = position_of(comp_source, "super<Sub>.pi", 0);
    let items = completion_items(
        &client,
        10,
        &comp_uri,
        Position::new(pi_pos.line, pi_pos.character + "super<Sub>.pi".len() as u32),
    );
    assert!(
        items.iter().any(|i| i.label == "ping"),
        "expected ancestor default `ping` in `super<Sub>.pi|` completion, got {items:?}"
    );

    // 3. Signature help at `super<Sub>.ping(|` must return `Base.ping`.
    let sig_uri: lsp_types::Uri = "file:///pr778/p2_1_sig.ko".parse().expect("uri");
    let sig_source = concat!(
        "package app\n",
        "public interface Base {\n",
        "    public fun ping(x: Int): Int = x\n",
        "}\n",
        "public interface Sub : Base {\n",
        "    public fun ping(x: Int): Int\n",
        "}\n",
        "public class Impl : Sub {\n",
        "    public override fun ping(x: Int): Int = super<Sub>.ping(\n",
        "}\n",
    );
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: sig_uri.clone(),
                language_id: "koven".to_owned(),
                version: 1,
                text: sig_source.to_owned(),
            },
        })
        .expect("didOpen sig"),
    );
    let _ = receive_diagnostics(&client);
    let call_pos = position_of(sig_source, "super<Sub>.ping(", 0);
    let help = fetch_signature_help(
        &client,
        11,
        &sig_uri,
        Position::new(
            call_pos.line,
            call_pos.character + "super<Sub>.ping(".len() as u32,
        ),
    )
    .expect("expected signatureHelp for `super<Sub>.ping(`");
    assert_eq!(help.signatures.len(), 1);
    assert_eq!(help.signatures[0].label, "fun ping(x: Int): Int");

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

/// PR #778 P2 #2: 删除 `import lib.unused /* keep */ ;` 时必须保留块注释并一并删除分号，避免留下孤立 `;` 触发 L0017。
#[test]
fn pr778_p2_2_remove_unused_import_preserves_block_comment_and_removes_semicolon() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));

    let lib_uri: lsp_types::Uri = "file:///pr778/p2_2/lib.ko".parse().expect("uri");
    let app_uri: lsp_types::Uri = "file:///pr778/p2_2/app.ko".parse().expect("uri");
    let lib_source = "package lib\npublic fun unused(): Int = 1\n";
    let app_source = "import lib.unused /* keep */ ;\nfun main(): Int = 42\n";

    initialize_with_capabilities_and_options(
        &client,
        code_action_capabilities(),
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "lib/lib.ko", "uri": lib_uri.as_str(), "text": lib_source},
                {"root": "src", "logicalPath": "app.ko", "uri": app_uri.as_str(), "text": app_source}
            ]
        }}})),
    );
    let _ = receive_publications(&client, 2);

    let pos = position_of(app_source, "import lib.unused", 0);
    let actions = fetch_code_actions(&client, 20, &app_uri, Range::new(pos, pos));
    let remove_action = actions
        .iter()
        .find(|a| a.title == "Remove unused import")
        .unwrap_or_else(|| panic!("expected Remove unused import action, got {actions:?}"));
    let updated = apply_workspace_edits_for_uri(
        app_source,
        &app_uri,
        remove_action.edit.as_ref().expect("edit"),
    );
    assert!(
        updated.contains("/* keep */"),
        "expected block comment to be preserved, got:\n{updated}"
    );
    assert!(
        !updated.contains(';'),
        "expected trailing semicolon to be removed, got:\n{updated}"
    );

    // Re-open updated file and confirm zero diagnostics (no L0017).
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: app_uri.clone(),
                language_id: "koven".to_owned(),
                version: 2,
                text: updated.clone(),
            },
        })
        .expect("didOpen updated"),
    );
    let pubs = receive_publications(&client, 2);
    let app_pub = pubs
        .iter()
        .find(|p| p.uri == app_uri)
        .expect("app diagnostics");
    assert!(
        app_pub.diagnostics.is_empty(),
        "updated source must have zero diagnostics, got {:?}\nsource:\n{updated}",
        app_pub.diagnostics
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

/// PR #778 P2 #3: 零参数 lambda `val f: () -> Int = { |1 }` 不应补全未激活的隐式 `it`，
/// 而单参数 lambda `val g: (Int) -> Int = { |1 }` 仍应正常补全 `it`。
#[test]
fn pr778_p2_3_zero_arg_lambda_omits_inactive_implicit_it_completion() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///pr778/p2_3/lambda_it.ko".parse().expect("uri");
    let source = concat!(
        "package app\n",
        "fun demo() {\n",
        "    val zero: () -> Int = { 1 }\n",
        "    val unary: (Int) -> Int = { 1 }\n",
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

    let zero_pos = position_of(source, "{ 1 }", 0);
    let zero_items = completion_items(
        &client,
        30,
        &uri,
        Position::new(zero_pos.line, zero_pos.character + 2),
    );
    assert!(
        !zero_items.iter().any(|i| i.label == "it"),
        "0-arg lambda must not complete inactive implicit `it`, got {zero_items:?}"
    );

    let unary_pos = position_of(source, "{ 1 }", 1);
    let unary_items = completion_items(
        &client,
        31,
        &uri,
        Position::new(unary_pos.line, unary_pos.character + 2),
    );
    let it_item = unary_items
        .iter()
        .find(|i| i.label == "it")
        .unwrap_or_else(|| {
            panic!("1-arg lambda must still complete implicit `it`, got {unary_items:?}")
        });
    assert_eq!(it_item.detail.as_deref(), Some("Int"));

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

/// PR #778 P2 #4: 泛型函数声明名 `fun <T> hel|` 不应触发跨包自动导入或调用括号片段。
#[test]
fn pr778_p2_4_generic_function_declaration_name_suppresses_auto_import_and_snippets() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));

    let lib_uri: lsp_types::Uri = "file:///pr778/p2_4/lib.ko".parse().expect("uri");
    let app_uri: lsp_types::Uri = "file:///pr778/p2_4/app.ko".parse().expect("uri");
    let lib_source = "package lib\npublic fun helper(): Int = 1\n";
    let app_source = "package app\nfun localHelper(): Int = 2\nfun <T> hel\n";

    initialize_with_capabilities_and_options(
        &client,
        snippet_capabilities(),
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

    let pos = position_of(app_source, "fun <T> hel", 0);
    let items = completion_items(
        &client,
        40,
        &app_uri,
        Position::new(pos.line, pos.character + "fun <T> hel".len() as u32),
    );
    assert!(
        !items.iter().any(|i| i
            .additional_text_edits
            .as_ref()
            .is_some_and(|e| !e.is_empty())),
        "generic function decl name must not propose auto-import edits, got {items:?}"
    );
    assert!(
        !items
            .iter()
            .any(|i| i.insert_text_format == Some(InsertTextFormat::SNIPPET)),
        "generic function decl name must suppress call snippets, got {items:?}"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

/// PR #778 P2 #5: `package app; fun demo(): Int = hel|` 越过包声明后，函数体补全应正常提供自动导入和调用片段。
#[test]
fn pr778_p2_5_same_line_package_body_completion_allows_auto_import_and_snippets() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));

    let lib_uri: lsp_types::Uri = "file:///pr778/p2_5/lib.ko".parse().expect("uri");
    let app_uri: lsp_types::Uri = "file:///pr778/p2_5/app.ko".parse().expect("uri");
    let lib_source = "package lib\npublic fun helper(): Int = 1\n";
    let app_source = "package app; fun demo(): Int = hel\n";

    initialize_with_capabilities_and_options(
        &client,
        snippet_capabilities(),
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

    let pos = position_of(app_source, "hel", 0);
    let items = completion_items(
        &client,
        50,
        &app_uri,
        Position::new(pos.line, pos.character + "hel".len() as u32),
    );
    let helper = items
        .iter()
        .find(|i| i.label == "helper")
        .unwrap_or_else(|| {
            panic!("expected cross-package `helper` after `package app;`, got {items:?}")
        });
    assert!(
        helper
            .additional_text_edits
            .as_ref()
            .is_some_and(|e| !e.is_empty()),
        "expected auto-import edit for `helper` after `package app;`, got {helper:?}"
    );
    assert_eq!(
        helper.insert_text_format,
        Some(InsertTextFormat::SNIPPET),
        "expected call snippet for `helper` after `package app;`, got {helper:?}"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

/// PR #778 P2 #6: 自动导入不应把 `Point < 10` 误判为构造调用，且应为尾随 lambda 构造调用 `Holder { 1 }` 推荐导入。
#[test]
fn pr778_p2_6_auto_import_distinguishes_comparison_from_trailing_lambda_constructor_call() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));

    let lib_uri: lsp_types::Uri = "file:///pr778/p2_6/lib.ko".parse().expect("uri");
    let app_uri: lsp_types::Uri = "file:///pr778/p2_6/app.ko".parse().expect("uri");
    let lib_source = concat!(
        "package lib\n",
        "public class Point(public val x: Int)\n",
        "public class Holder(public val f: () -> Int)\n",
    );
    let app_source = concat!(
        "package app\n",
        "fun a(): Boolean = Point < 10\n",
        "fun b() { val h = Holder { 1 } }\n",
    );

    initialize_with_capabilities_and_options(
        &client,
        code_action_capabilities(),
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

    let cmp_pos = position_of(app_source, "Point < 10", 0);
    let cmp_actions = fetch_code_actions(&client, 60, &app_uri, Range::new(cmp_pos, cmp_pos));
    assert!(
        !cmp_actions.iter().any(|a| a.title == "Import lib.Point"),
        "`Point < 10` is a comparison, not a constructor call; got {cmp_actions:?}"
    );

    let lambda_pos = position_of(app_source, "Holder { 1 }", 0);
    let lambda_actions =
        fetch_code_actions(&client, 61, &app_uri, Range::new(lambda_pos, lambda_pos));
    assert!(
        lambda_actions
            .iter()
            .any(|a| a.title == "Import lib.Holder"),
        "trailing-lambda constructor `Holder {{ 1 }}` must offer `Import lib.Holder`, got {lambda_actions:?}"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

/// PR #778 P2 #7: 未闭合的泛型构造调用 `Wrap<Int>(|` 在恢复路径中必须保留显式类型实参并显示 `Wrap(value: Int)`。
#[test]
fn pr778_p2_7_unclosed_generic_constructor_signature_help_preserves_explicit_type_args() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///pr778/p2_7/unclosed_generic_ctor.ko"
        .parse()
        .expect("uri");
    let source = concat!(
        "package app\n",
        "public class Wrap<T>(public val value: T)\n",
        "fun demo() {\n",
        "    Wrap<Int>(\n",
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

    let call_pos = position_of(source, "Wrap<Int>(", 0);
    let help = fetch_signature_help(
        &client,
        70,
        &uri,
        Position::new(
            call_pos.line,
            call_pos.character + "Wrap<Int>(".len() as u32,
        ),
    )
    .expect("expected signatureHelp for `Wrap<Int>(`");
    assert_eq!(help.signatures.len(), 1);
    assert_eq!(
        help.signatures[0].label, "Wrap(value: Int)",
        "expected substituted explicit type arg `Int` in unclosed `Wrap<Int>(`"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

/// PR #778 复审 P2: 跨行且尚未写完的泛型函数声明名（如 `fun <T>\n hel|`、`fun <T : Comparable>\n    hel|`、
/// `fun <T>\n    |`）同样不应触发自动导入或调用括号片段；对照跨行表达式体 `fun demo(): Int =\n    hel|`
/// 仍须正常提供自动导入与调用片段。
#[test]
fn pr778_p2_multiline_generic_function_declaration_name_suppresses_auto_import_and_snippets() {
    let lib_source = "package lib\npublic fun helper(): Int = 1\n";

    for (case_idx, (app_source, needle, expect_suppressed)) in [
        (
            "package app\nfun localHelper(): Int = 2\nfun <T>\n hel\n",
            " hel",
            true,
        ),
        (
            "package app\nfun localHelper(): Int = 2\nfun <T : Comparable>\n    hel\n",
            "    hel",
            true,
        ),
        (
            "package app\nfun localHelper(): Int = 2\nfun <T>\n    \n",
            "    ",
            true,
        ),
        (
            "package app\nfun localHelper(): Int = 2\nfun\n    hel\n",
            "    hel",
            true,
        ),
        (
            "package app\nfun localHelper(): Int = 2\nfun demo(): Int =\n    hel\n",
            "    hel",
            false,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let (client, server) = Connection::memory();
        let handle = thread::spawn(move || run(server));

        let lib_uri: lsp_types::Uri = format!("file:///pr778/p2_ml_{case_idx}/lib.ko")
            .parse()
            .expect("uri");
        let app_uri: lsp_types::Uri = format!("file:///pr778/p2_ml_{case_idx}/app.ko")
            .parse()
            .expect("uri");

        initialize_with_capabilities_and_options(
            &client,
            snippet_capabilities(),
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

        let pos = position_of(app_source, needle, 0);
        let items = completion_items(
            &client,
            80 + case_idx as i32,
            &app_uri,
            Position::new(pos.line, pos.character + needle.len() as u32),
        );
        let has_auto_import = items.iter().any(|i| {
            i.additional_text_edits
                .as_ref()
                .is_some_and(|e| !e.is_empty())
        });
        let has_snippet = items
            .iter()
            .any(|i| i.insert_text_format == Some(InsertTextFormat::SNIPPET));

        if expect_suppressed {
            assert!(
                !has_auto_import,
                "case {case_idx}: multiline decl name must not propose auto-import edits, got {items:?}"
            );
            assert!(
                !has_snippet,
                "case {case_idx}: multiline decl name must suppress call snippets, got {items:?}"
            );
        } else {
            assert!(
                has_auto_import,
                "case {case_idx}: multiline expression body should still propose auto-import, got {items:?}"
            );
            assert!(
                has_snippet,
                "case {case_idx}: multiline expression body should still propose call snippets, got {items:?}"
            );
        }

        shutdown(&client);
        handle.join().expect("server thread").expect("server exit");
    }
}
