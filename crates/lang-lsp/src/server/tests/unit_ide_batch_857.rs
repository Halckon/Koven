//! SPEC-0392 §857–§859 端到端 LSP 集成测试：
//! - §857 `Convert string concatenation to interpolation` 重构（合并最大 `String` `+` 链并排除数值 `+` 与纯字面量）
//! - §858 `L0167`（顶层常量转 `const val`）与 `L0146`（修正/补充/移除与逻辑路径不匹配的 `package` 声明）QuickFix
//! - §859 `L0110`（`DUPLICATE_WHEN_COVERAGE` 删去重复条件或冗余分支）与 `L0149`（移除不可见导入，排除限定路径）QuickFix

use super::*;
use lsp_types::{
    ClientCapabilities, CodeActionClientCapabilities, CodeActionContext, CodeActionKind,
    CodeActionLiteralSupport, CodeActionOrCommand, CodeActionParams, CodeActionResponse,
    CodeActionTriggerKind, DidChangeTextDocumentParams, NumberOrString, Range,
    TextDocumentClientCapabilities, TextDocumentContentChangeEvent, TextDocumentIdentifier,
    TextEdit, Uri, VersionedTextDocumentIdentifier, WorkspaceEdit,
    notification::DidChangeTextDocument, request::CodeActionRequest,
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
    format!("file:///batch857/{name}").parse().expect("uri")
}

fn initialize_server(client: &Connection, options: Option<serde_json::Value>) -> InitializeResult {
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
    if let Some(changes) = &edit.changes {
        return changes.get(uri).cloned().unwrap_or_default();
    }
    Vec::new()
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

/// SPEC-0392 §857: `Convert string concatenation to interpolation` converts maximal
/// `String` `+` chains (including grouped subexpressions) into `"text ${expr}"`,
/// skips non-string `+` and literal-only concatenation, and type-checks cleanly.
#[test]
fn string_concatenation_to_interpolation_refactor_rewrites_chain_and_skips_numeric_add() {
    let src = concat!(
        "fun greet(name: String, tag: String): String {\n",
        "    val msg = \"Hello, \" + name + \" [\" + (tag) + \"]!\"\n",
        "    val sum = 1 + 2\n",
        "    val plain = \"a\" + \"b\"\n",
        "    val _sum = sum\n",
        "    val _plain = plain\n",
        "    return msg\n",
        "}\n",
    );
    let uri = test_uri("interp.ko");
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client, None);
    let diag = open_doc(&client, &uri, src);
    assert!(
        diag.diagnostics.is_empty(),
        "seed must be clean: {:?}",
        diag.diagnostics
    );

    // 1. Cursor on the first `+` inside the string concatenation chain.
    let concat_pos = pos_of(src, "+ name");
    let actions = request_code_actions(
        &client,
        2,
        &uri,
        concat_pos,
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    let action = actions
        .iter()
        .find(|a| a.title == "Convert string concatenation to interpolation")
        .unwrap_or_else(|| panic!("expected string interpolation action, got: {actions:?}"));
    assert_eq!(action.kind, Some(CodeActionKind::REFACTOR_REWRITE));
    let updated = apply_edits(src, &extract_edits_for(action.edit.as_ref().unwrap(), &uri));
    assert!(
        updated.contains("val msg = \"Hello, ${name} [${tag}]!\""),
        "expected full string interpolation rewrite, got:\n{updated}"
    );
    let after = change_doc(&client, &uri, 2, &updated);
    assert!(
        after.diagnostics.is_empty(),
        "rewritten string interpolation must compile cleanly: {:?}",
        after.diagnostics
    );

    // 2. Numeric `+` must NOT offer string interpolation refactor.
    let num_pos = pos_of(&updated, "+ 2");
    let num_actions = request_code_actions(
        &client,
        3,
        &uri,
        num_pos,
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    assert!(
        num_actions
            .iter()
            .all(|a| !a.title.contains("interpolation")),
        "numeric addition must not offer string interpolation: {num_actions:?}"
    );

    // 3. Literal-only `"a" + "b"` must NOT offer string interpolation refactor.
    let plain_pos = pos_of(&updated, "+ \"b\"");
    let plain_actions = request_code_actions(
        &client,
        4,
        &uri,
        plain_pos,
        Some(vec![CodeActionKind::REFACTOR_REWRITE]),
    );
    assert!(
        plain_actions
            .iter()
            .all(|a| !a.title.contains("interpolation")),
        "literal-only concatenation must not offer interpolation: {plain_actions:?}"
    );

    shutdown_server(&client, handle);
}

/// SPEC-0392 §858: `L0167` (`UNSUPPORTED_TOP_LEVEL_RUNTIME_VALUE`) converts constant-eligible
/// top-level `val`/`var` to `const val` (skipping runtime call initializers); `L0146`
/// (`PACKAGE_PATH_MISMATCH`) updates mismatched package declarations, adds missing ones, or
/// removes extraneous package declarations on root-level files.
#[test]
fn top_level_const_val_and_package_path_mismatch_quickfixes_resolve_l0167_and_l0146() {
    // Part A: L0167 on constant-eligible vs runtime-call top-level variables.
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client, None);

    let const_src = concat!(
        "fun runtime(): Int = 1\n",
        "val LIMIT = 42\n",
        "val DYNAMIC = runtime()\n",
    );
    let const_uri = test_uri("top_const.ko");
    let const_diags = open_doc(&client, &const_uri, const_src);
    assert!(
        const_diags
            .diagnostics
            .iter()
            .any(|d| d.code == Some(NumberOrString::String("L0167".to_owned()))),
        "expected L0167 diagnostics, got: {:?}",
        const_diags.diagnostics
    );

    let limit_pos = pos_of(const_src, "val LIMIT");
    let limit_actions = request_code_actions(
        &client,
        2,
        &const_uri,
        limit_pos,
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let const_action = limit_actions
        .iter()
        .find(|a| a.title == "Change to 'const val'")
        .unwrap_or_else(|| panic!("expected const val quickfix, got: {limit_actions:?}"));
    let updated_const = apply_edits(
        const_src,
        &extract_edits_for(const_action.edit.as_ref().unwrap(), &const_uri),
    );
    assert!(
        updated_const.contains("const val LIMIT = 42"),
        "expected const val rewrite, got:\n{updated_const}"
    );

    let dyn_pos = pos_of(const_src, "val DYNAMIC");
    let dyn_actions = request_code_actions(
        &client,
        3,
        &const_uri,
        dyn_pos,
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    assert!(
        dyn_actions
            .iter()
            .all(|a| a.title != "Change to 'const val'"),
        "runtime call initializer must not offer const val quickfix: {dyn_actions:?}"
    );

    let clean_const_diags = change_doc(&client, &const_uri, 2, "const val LIMIT = 42\n");
    assert!(
        clean_const_diags.diagnostics.is_empty(),
        "const val LIMIT = 42 must compile cleanly: {:?}",
        clean_const_diags.diagnostics
    );
    shutdown_server(&client, handle);

    // Part B: L0146 across wrong package, missing package, and extraneous root package.
    let wrong_uri = test_uri("wrong_pkg.ko");
    let missing_uri = test_uri("missing_pkg.ko");
    let root_uri = test_uri("root_pkg.ko");
    let wrong_src = "package old.name\nfun one(): Int = 1\n";
    let missing_src = "fun two(): Int = 2\n";
    let root_src = "package stray\nfun three(): Int = 3\n";
    let source_set = serde_json::json!({
        "koven": {
            "sourceSet": {
                "schema": "koven.lsp.source-set",
                "version": 1,
                "roots": ["src"],
                "sources": [
                    {"root": "src", "logicalPath": "app/core/Wrong.ko", "uri": wrong_uri.as_str(), "text": wrong_src},
                    {"root": "src", "logicalPath": "app/util/Missing.ko", "uri": missing_uri.as_str(), "text": missing_src},
                    {"root": "src", "logicalPath": "Root.ko", "uri": root_uri.as_str(), "text": root_src}
                ]
            }
        }
    });

    let (client2, handle2) = spawn_server();
    let _ = initialize_server(&client2, Some(source_set));
    let pubs = receive_publications(&client2, 3);
    for (label, target_uri) in [
        ("wrong", &wrong_uri),
        ("missing", &missing_uri),
        ("root", &root_uri),
    ] {
        let p = pubs
            .iter()
            .find(|p| &p.uri == target_uri)
            .expect("publication");
        assert!(
            p.diagnostics
                .iter()
                .any(|d| d.code == Some(NumberOrString::String("L0146".to_owned()))),
            "expected L0146 for {label}, got: {:?}",
            p.diagnostics
        );
    }

    // 1. Wrong package -> update to `package app.core`.
    let wrong_actions = request_code_actions(
        &client2,
        2,
        &wrong_uri,
        pos_of(wrong_src, "package"),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let update_pkg = wrong_actions
        .iter()
        .find(|a| a.title == "Update package declaration to 'app.core'")
        .unwrap_or_else(|| panic!("expected update package quickfix, got: {wrong_actions:?}"));
    let fixed_wrong = apply_edits(
        wrong_src,
        &extract_edits_for(update_pkg.edit.as_ref().unwrap(), &wrong_uri),
    );
    assert_eq!(fixed_wrong, "package app.core\nfun one(): Int = 1\n");

    // 2. Missing package -> add `package app.util`.
    let missing_actions = request_code_actions(
        &client2,
        3,
        &missing_uri,
        Position::new(0, 0),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let add_pkg = missing_actions
        .iter()
        .find(|a| a.title == "Add package declaration 'package app.util'")
        .unwrap_or_else(|| panic!("expected add package quickfix, got: {missing_actions:?}"));
    let fixed_missing = apply_edits(
        missing_src,
        &extract_edits_for(add_pkg.edit.as_ref().unwrap(), &missing_uri),
    );
    assert!(
        fixed_missing.starts_with("package app.util\n"),
        "expected added package declaration, got:\n{fixed_missing}"
    );

    // 3. Extraneous package at root -> remove `package stray`.
    let root_actions = request_code_actions(
        &client2,
        4,
        &root_uri,
        pos_of(root_src, "package"),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let rm_pkg = root_actions
        .iter()
        .find(|a| a.title == "Remove 'package' declaration")
        .unwrap_or_else(|| panic!("expected remove package quickfix, got: {root_actions:?}"));
    let fixed_root = apply_edits(
        root_src,
        &extract_edits_for(rm_pkg.edit.as_ref().unwrap(), &root_uri),
    );
    assert_eq!(fixed_root, "fun three(): Int = 3\n");

    // Apply all three fixes via didOpen and drain all 3 unit publications each time.
    for (u, t) in [
        (&wrong_uri, fixed_wrong.as_str()),
        (&missing_uri, fixed_missing.as_str()),
        (&root_uri, fixed_root.as_str()),
    ] {
        send_notification(
            &client2,
            DidOpenTextDocument::METHOD,
            serde_json::to_value(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: u.clone(),
                    language_id: "koven".to_owned(),
                    version: 1,
                    text: t.to_owned(),
                },
            })
            .expect("didOpen"),
        );
        let after_pubs = receive_publications(&client2, 3);
        if u == &root_uri {
            for p in &after_pubs {
                assert!(
                    p.diagnostics.is_empty(),
                    "expected zero diagnostics after all L0146 fixes for {}: {:?}",
                    p.uri.as_str(),
                    p.diagnostics
                );
            }
        }
    }

    shutdown_server(&client2, handle2);
}

/// SPEC-0392 §859: `L0110` (`DUPLICATE_WHEN_COVERAGE`) removes either a duplicate condition inside
/// a multi-condition `when` entry or a redundant single-condition `when` branch; `L0149`
/// (`INVISIBLE_IMPORT_TARGET`) removes inaccessible import directives without firing on qualified
/// expressions.
#[test]
fn duplicate_when_coverage_and_inaccessible_import_quickfixes_resolve_l0110_and_l0149() {
    // Part A: L0110 on both multi-condition entry and standalone redundant branch.
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client, None);

    let when_src = concat!(
        "enum class Color { Red, Green, Blue }\n",
        "fun pick(c: Color): Int = when (c) {\n",
        "    Color.Red, Color.Red -> 1\n",
        "    Color.Green -> 2\n",
        "    Color.Green -> 3\n",
        "    Color.Blue -> 4\n",
        "}\n",
    );
    let when_uri = test_uri("when_dup.ko");
    let when_diags = open_doc(&client, &when_uri, when_src);
    assert_eq!(
        when_diags
            .diagnostics
            .iter()
            .filter(|d| d.code == Some(NumberOrString::String("L0110".to_owned())))
            .count(),
        2,
        "expected two L0110 diagnostics, got: {:?}",
        when_diags.diagnostics
    );

    let dup_cond_pos = pos_of(when_src, ", Color.Red");
    let dup_cond_actions = request_code_actions(
        &client,
        2,
        &when_uri,
        Position::new(dup_cond_pos.line, dup_cond_pos.character + 3),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let rm_cond = dup_cond_actions
        .iter()
        .find(|a| a.title == "Remove duplicate 'when' condition")
        .unwrap_or_else(|| {
            panic!("expected duplicate condition quickfix, got: {dup_cond_actions:?}")
        });
    let after_cond = apply_edits(
        when_src,
        &extract_edits_for(rm_cond.edit.as_ref().unwrap(), &when_uri),
    );
    assert!(
        after_cond.contains("    Color.Red -> 1\n"),
        "expected duplicate condition removed cleanly, got:\n{after_cond}"
    );
    let after_cond_diags = change_doc(&client, &when_uri, 2, &after_cond);
    assert_eq!(
        after_cond_diags.diagnostics.len(),
        1,
        "only standalone duplicate branch L0110 should remain: {:?}",
        after_cond_diags.diagnostics
    );

    let dup_branch_pos = pos_of(&after_cond, "Color.Green -> 3");
    let dup_branch_actions = request_code_actions(
        &client,
        3,
        &when_uri,
        dup_branch_pos,
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let rm_branch = dup_branch_actions
        .iter()
        .find(|a| a.title == "Remove redundant 'when' branch")
        .unwrap_or_else(|| {
            panic!("expected redundant branch quickfix, got: {dup_branch_actions:?}")
        });
    let after_branch = apply_edits(
        &after_cond,
        &extract_edits_for(rm_branch.edit.as_ref().unwrap(), &when_uri),
    );
    assert!(
        !after_branch.contains("Color.Green -> 3"),
        "expected redundant branch deleted, got:\n{after_branch}"
    );
    let final_when_diags = change_doc(&client, &when_uri, 3, &after_branch);
    assert!(
        final_when_diags.diagnostics.is_empty(),
        "removing both L0110 duplicates must leave zero diagnostics: {:?}",
        final_when_diags.diagnostics
    );
    shutdown_server(&client, handle);

    // Part B: L0149 removes inaccessible import directive, but NOT qualified reference.
    let lib_uri = test_uri("lib_secret.ko");
    let app_uri = test_uri("use_secret.ko");
    let qual_uri = test_uri("use_qualified.ko");
    let lib_src = "package lib\nprivate fun secret(): Int = 7\npublic fun publicFn(): Int = 1\n";
    let app_src = concat!(
        "package app\n",
        "import lib.secret\n",
        "import lib.publicFn\n",
        "fun main(): Int = publicFn()\n",
    );
    let qual_src = "package app\nfun main(): Int = lib.secret()\n";
    let source_set = serde_json::json!({
        "koven": {
            "sourceSet": {
                "schema": "koven.lsp.source-set",
                "version": 1,
                "roots": ["src"],
                "sources": [
                    {"root": "src", "logicalPath": "lib/Secret.ko", "uri": lib_uri.as_str(), "text": lib_src},
                    {"root": "src", "logicalPath": "app/UseSecret.ko", "uri": app_uri.as_str(), "text": app_src},
                    {"root": "src", "logicalPath": "app/UseQualified.ko", "uri": qual_uri.as_str(), "text": qual_src}
                ]
            }
        }
    });

    let (client2, handle2) = spawn_server();
    let _ = initialize_server(&client2, Some(source_set));
    let pubs = receive_publications(&client2, 3);
    let app_pub = pubs
        .iter()
        .find(|p| p.uri == app_uri)
        .expect("app publication");
    assert!(
        app_pub
            .diagnostics
            .iter()
            .any(|d| d.code == Some(NumberOrString::String("L0149".to_owned()))),
        "expected L0149 on private import, got: {:?}",
        app_pub.diagnostics
    );
    let qual_pub = pubs
        .iter()
        .find(|p| p.uri == qual_uri)
        .expect("qual publication");
    assert!(
        qual_pub
            .diagnostics
            .iter()
            .any(|d| d.code == Some(NumberOrString::String("L0149".to_owned()))),
        "expected L0149 on qualified private call, got: {:?}",
        qual_pub.diagnostics
    );

    let imp_pos = pos_of(app_src, "secret");
    let imp_actions = request_code_actions(
        &client2,
        2,
        &app_uri,
        imp_pos,
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let rm_imp = imp_actions
        .iter()
        .find(|a| a.title == "Remove inaccessible import")
        .unwrap_or_else(|| panic!("expected inaccessible import quickfix, got: {imp_actions:?}"));
    let after_imp = apply_edits(
        app_src,
        &extract_edits_for(rm_imp.edit.as_ref().unwrap(), &app_uri),
    );
    assert!(
        !after_imp.contains("import lib.secret") && after_imp.contains("import lib.publicFn"),
        "expected only inaccessible import removed, got:\n{after_imp}"
    );
    send_notification(
        &client2,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: app_uri.clone(),
                language_id: "koven".to_owned(),
                version: 1,
                text: after_imp.clone(),
            },
        })
        .expect("didOpen"),
    );
    let after_pubs = receive_publications(&client2, 3);
    let clean_check = after_pubs
        .iter()
        .find(|p| p.uri == app_uri)
        .expect("app publication after fix");
    assert!(
        clean_check.diagnostics.is_empty(),
        "removing inaccessible import must leave zero diagnostics: {:?}",
        clean_check.diagnostics
    );

    let qual_pos = pos_of(qual_src, "secret");
    let qual_actions = request_code_actions(
        &client2,
        3,
        &qual_uri,
        qual_pos,
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    assert!(
        qual_actions
            .iter()
            .all(|a| a.title != "Remove inaccessible import"),
        "qualified expression L0149 must not offer import removal: {qual_actions:?}"
    );

    shutdown_server(&client2, handle2);
}
