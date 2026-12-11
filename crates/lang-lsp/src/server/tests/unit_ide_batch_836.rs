//! SPEC-0392 §836–§838 端到端 LSP 回归测试（`when else`、`const`/`import * as` 语法、未解析导入 QuickFix）。

use super::*;
use lsp_types::{
    ClientCapabilities, CodeActionClientCapabilities, CodeActionContext, CodeActionKind,
    CodeActionLiteralSupport, CodeActionOrCommand, CodeActionParams, NumberOrString, Range,
    TextDocumentClientCapabilities, TextDocumentIdentifier, TextEdit, WorkspaceEdit,
    request::CodeActionRequest,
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

fn test_uri(name: &str) -> lsp_types::Uri {
    format!("file:///batch836/{name}").parse().expect("uri")
}

fn initialize_with_code_action_caps(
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

fn open_doc_n(
    client: &Connection,
    uri: &lsp_types::Uri,
    text: &str,
    expected_files: usize,
) -> PublishDiagnosticsParams {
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
    receive_publications(client, expected_files)
        .into_iter()
        .find(|p| &p.uri == uri)
        .expect("diagnostics for opened uri")
}

fn change_doc(
    client: &Connection,
    uri: &lsp_types::Uri,
    version: i32,
    text: &str,
) -> PublishDiagnosticsParams {
    change_doc_n(client, uri, version, text, 1)
}

fn change_doc_n(
    client: &Connection,
    uri: &lsp_types::Uri,
    version: i32,
    text: &str,
    expected_files: usize,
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
    receive_publications(client, expected_files)
        .into_iter()
        .find(|p| &p.uri == uri)
        .expect("diagnostics for changed uri")
}

fn request_code_actions(
    client: &Connection,
    id: i32,
    uri: &lsp_types::Uri,
    range: Range,
    only: Option<Vec<CodeActionKind>>,
) -> Vec<CodeActionOrCommand> {
    let params = CodeActionParams {
        text_document: TextDocumentIdentifier { uri: uri.clone() },
        range,
        context: CodeActionContext {
            diagnostics: vec![],
            only,
            trigger_kind: None,
        },
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
    };
    client
        .sender
        .send(Message::Request(Request {
            id: RequestId::from(id),
            method: CodeActionRequest::METHOD.to_owned(),
            params: serde_json::to_value(params).expect("codeAction params"),
        }))
        .expect("codeAction request");
    let Message::Response(resp) = client.receiver.recv_timeout(TIMEOUT).expect("response") else {
        panic!("expected codeAction response");
    };
    assert_eq!(resp.id, RequestId::from(id));
    serde_json::from_value(resp.response_result.expect("result")).expect("actions")
}

fn apply_workspace_edit(text: &str, uri: &lsp_types::Uri, edit: &WorkspaceEdit) -> String {
    let edits: Vec<TextEdit> = if let Some(changes) = &edit.changes {
        changes.get(uri).cloned().unwrap_or_default()
    } else if let Some(lsp_types::DocumentChanges::Edits(doc_edits)) = &edit.document_changes {
        doc_edits
            .iter()
            .filter(|de| &de.text_document.uri == uri)
            .flat_map(|de| {
                de.edits.iter().map(|e| match e {
                    lsp_types::OneOf::Left(te) => te.clone(),
                    lsp_types::OneOf::Right(ae) => ae.text_edit.clone(),
                })
            })
            .collect()
    } else {
        vec![]
    };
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
    let mut byte_edits: Vec<(usize, usize, &str)> = edits
        .iter()
        .map(|e| {
            (
                offset_of(e.range.start),
                offset_of(e.range.end),
                e.new_text.as_str(),
            )
        })
        .collect();
    byte_edits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let mut out = text.to_owned();
    for (start, end, new_text) in byte_edits {
        out.replace_range(start..end, new_text);
    }
    out
}

fn position_of(text: &str, needle: &str) -> Position {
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

fn nth_position_of(text: &str, needle: &str, n: usize) -> Position {
    let (idx, _) = text
        .match_indices(needle)
        .nth(n)
        .unwrap_or_else(|| panic!("missing occurrence #{n} of `{needle}` in:\n{text}"));
    let prefix = &text[..idx];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() as u32;
    let line_start = prefix.rfind('\n').map_or(0, |i| i + 1);
    let character = text[line_start..idx]
        .chars()
        .map(|c| c.len_utf16() as u32)
        .sum();
    Position::new(line, character)
}

/// SPEC-0392 §836: `L0108` (`DUPLICATE_WHEN_ELSE`) 与 `L0109` (`NON_FINAL_WHEN_ELSE`) QuickFix。
#[test]
fn when_else_duplicate_and_non_final_quickfixes() {
    let (client, handle) = spawn_server();
    initialize_with_code_action_caps(&client, None);

    // 1. Multi-line duplicate `else` -> remove duplicate `else` branch.
    let uri = test_uri("when_dup_else.ko");
    let src_dup = "\
package demo

fun pick(x: Int): Int {
    return when (x) {
        1 -> 10
        else -> 20
        else -> 30
    }
}
";
    let diag_dup = open_doc(&client, &uri, src_dup);
    assert!(
        diag_dup
            .diagnostics
            .iter()
            .any(|d| matches!(&d.code, Some(NumberOrString::String(c)) if c == "L0108")),
        "expected L0108 on duplicate else, got {:?}",
        diag_dup.diagnostics
    );

    // First `else` also has L0109, but because there are 2 `else` branches, do NOT offer "Move 'else' branch to end of 'when'".
    let first_else = nth_position_of(src_dup, "else", 0);
    let actions_first = request_code_actions(
        &client,
        2,
        &uri,
        Range::new(first_else, first_else),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    assert!(
        !actions_first.iter().any(|a| matches!(
            a,
            CodeActionOrCommand::CodeAction(ca) if ca.title.contains("Move 'else'")
        )),
        "should not offer Move 'else' when duplicate else exists: {:?}",
        actions_first
    );

    // Second `else` offers preferred "Remove duplicate 'else' branch".
    let second_else = nth_position_of(src_dup, "else", 1);
    let actions_dup = request_code_actions(
        &client,
        3,
        &uri,
        Range::new(second_else, second_else),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let remove_dup = actions_dup
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Remove duplicate 'else' branch" => {
                Some(ca)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected Remove duplicate 'else' branch, got {actions_dup:?}"));
    assert_eq!(remove_dup.is_preferred, Some(true));
    let fixed_dup = apply_workspace_edit(src_dup, &uri, remove_dup.edit.as_ref().expect("edit"));
    assert_eq!(
        fixed_dup,
        "\
package demo

fun pick(x: Int): Int {
    return when (x) {
        1 -> 10
        else -> 20
    }
}
"
    );
    let after_dup = change_doc(&client, &uri, 2, &fixed_dup);
    assert!(
        after_dup.diagnostics.is_empty(),
        "expected 0 diagnostics after removing duplicate else, got {:?}",
        after_dup.diagnostics
    );

    // 2. Multi-line single non-final `else` -> move `else` branch to end of `when`.
    let src_move = "\
package demo

fun pick(x: Int): Int {
    return when (x) {
        else -> 0
        1 -> 10
        2 -> 20
    }
}
";
    let diag_move = change_doc(&client, &uri, 3, src_move);
    assert!(
        diag_move
            .diagnostics
            .iter()
            .any(|d| matches!(&d.code, Some(NumberOrString::String(c)) if c == "L0109")),
        "expected L0109 on non-final else, got {:?}",
        diag_move.diagnostics
    );
    let non_final_pos = position_of(src_move, "else -> 0");
    let actions_move = request_code_actions(
        &client,
        4,
        &uri,
        Range::new(non_final_pos, non_final_pos),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let move_else = actions_move
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca)
                if ca.title == "Move 'else' branch to end of 'when'" =>
            {
                Some(ca)
            }
            _ => None,
        })
        .unwrap_or_else(|| {
            panic!("expected Move 'else' branch to end of 'when', got {actions_move:?}")
        });
    assert_eq!(move_else.is_preferred, Some(true));
    let fixed_move = apply_workspace_edit(src_move, &uri, move_else.edit.as_ref().expect("edit"));
    assert_eq!(
        fixed_move,
        "\
package demo

fun pick(x: Int): Int {
    return when (x) {
        1 -> 10
        2 -> 20
        else -> 0
    }
}
"
    );
    let after_move = change_doc(&client, &uri, 4, &fixed_move);
    assert!(
        after_move.diagnostics.is_empty(),
        "expected 0 diagnostics after moving else to end, got {:?}",
        after_move.diagnostics
    );

    // 3. Inline semicolon-separated `when` works cleanly for both L0108 and L0109.
    let src_inline_move = "package demo\nfun f(x: Int): Int = when (x) { else -> 0; 1 -> 10 }\n";
    let _ = change_doc(&client, &uri, 5, src_inline_move);
    let inline_pos = position_of(src_inline_move, "else");
    let actions_inline = request_code_actions(
        &client,
        5,
        &uri,
        Range::new(inline_pos, inline_pos),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let move_inline = actions_inline
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca)
                if ca.title == "Move 'else' branch to end of 'when'" =>
            {
                Some(ca)
            }
            _ => None,
        })
        .expect("inline move else");
    let fixed_inline = apply_workspace_edit(
        src_inline_move,
        &uri,
        move_inline.edit.as_ref().expect("edit"),
    );
    let after_inline = change_doc(&client, &uri, 6, &fixed_inline);
    assert!(
        after_inline.diagnostics.is_empty(),
        "expected 0 diagnostics for fixed inline when `{fixed_inline}`, got {:?}",
        after_inline.diagnostics
    );

    shutdown_server(&client, handle);
}

/// SPEC-0392 §837: `L0022` (`const` 缺少/误写 `val`) 与 `L0054` (`import pkg.* as Alias`) 语法 QuickFix。
#[test]
fn const_val_and_wildcard_import_alias_quickfixes() {
    let helper_uri = test_uri("helper.ko");
    let main_uri = test_uri("main.ko");
    let helper_src = "package helper\npublic fun value(): Int = 7\n";
    let main_src = "package demo\nimport helper.* as H\nconst ANSWER: Int = 42\nconst var OTHER: Int = 1\nfun run(): Int = value() + ANSWER + OTHER\n";

    let source_set = serde_json::json!({
        "koven": {
            "sourceSet": {
                "schema": "koven.lsp.source-set",
                "version": 1,
                "roots": ["src"],
                "sources": [
                    {"root": "src", "logicalPath": "helper/helper.ko", "uri": helper_uri.as_str(), "text": helper_src},
                    {"root": "src", "logicalPath": "demo/main.ko", "uri": main_uri.as_str(), "text": main_src}
                ]
            }
        }
    });

    let (client, handle) = spawn_server();
    initialize_with_code_action_caps(&client, Some(source_set));
    let _ = receive_publications(&client, 2);
    let diag = open_doc_n(&client, &main_uri, main_src, 2);
    let codes: Vec<String> = diag
        .diagnostics
        .iter()
        .filter_map(|d| match &d.code {
            Some(NumberOrString::String(s)) => Some(s.clone()),
            _ => None,
        })
        .collect();
    assert!(
        codes.contains(&"L0054".to_owned()),
        "expected L0054 in {codes:?}"
    );
    assert!(
        codes.contains(&"L0022".to_owned()),
        "expected L0022 in {codes:?}"
    );

    // 1. Fix L0054: remove ` as H` from wildcard import.
    let as_pos = position_of(main_src, "as H");
    let actions_l0054 = request_code_actions(
        &client,
        2,
        &main_uri,
        Range::new(as_pos, as_pos),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix_l0054 = actions_l0054
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca)
                if ca.title == "Remove alias from wildcard import" =>
            {
                Some(ca)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected L0054 fix, got {actions_l0054:?}"));
    assert_eq!(fix_l0054.is_preferred, Some(true));
    let after_1 = apply_workspace_edit(main_src, &main_uri, fix_l0054.edit.as_ref().expect("edit"));
    assert!(
        after_1.contains("import helper.*\n"),
        "expected alias removed cleanly, got:\n{after_1}"
    );
    let _ = change_doc_n(&client, &main_uri, 2, &after_1, 2);

    // 2. Fix L0022 (missing `val`): `const ANSWER: Int = 42` -> `const val ANSWER: Int = 42`.
    let missing_pos = position_of(&after_1, "ANSWER");
    let actions_missing = request_code_actions(
        &client,
        3,
        &main_uri,
        Range::new(missing_pos, missing_pos),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix_missing = actions_missing
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Insert 'val' after 'const'" => {
                Some(ca)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected Insert 'val' after 'const', got {actions_missing:?}"));
    assert_eq!(fix_missing.is_preferred, Some(true));
    let after_2 = apply_workspace_edit(
        &after_1,
        &main_uri,
        fix_missing.edit.as_ref().expect("edit"),
    );
    assert!(
        after_2.contains("const val ANSWER: Int = 42\n"),
        "expected `const val ANSWER`, got:\n{after_2}"
    );
    let _ = change_doc_n(&client, &main_uri, 3, &after_2, 2);

    // 3. Fix L0022 (wrong keyword `var`): `const var OTHER: Int = 1` -> `const val OTHER: Int = 1`.
    let var_pos = position_of(&after_2, "var OTHER");
    let actions_var = request_code_actions(
        &client,
        4,
        &main_uri,
        Range::new(var_pos, var_pos),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix_var = actions_var
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Replace with 'val'" => Some(ca),
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected Replace with 'val', got {actions_var:?}"));
    assert_eq!(fix_var.is_preferred, Some(true));
    let after_3 = apply_workspace_edit(&after_2, &main_uri, fix_var.edit.as_ref().expect("edit"));
    assert!(
        after_3.contains("const val OTHER: Int = 1\n"),
        "expected `const val OTHER`, got:\n{after_3}"
    );
    let final_diag = change_doc_n(&client, &main_uri, 4, &after_3, 2);
    assert!(
        final_diag.diagnostics.is_empty(),
        "expected 0 diagnostics after fixing all 3 syntax errors, got {:?}",
        final_diag.diagnostics
    );

    shutdown_server(&client, handle);
}

/// SPEC-0392 §838: `L0148` (`UNRESOLVED_IMPORT_TARGET`) QuickFix 删除未解析导入。
#[test]
fn unresolved_import_target_quickfix_removes_broken_import() {
    let helper_uri = test_uri("helper.ko");
    let main_uri = test_uri("main.ko");
    let helper_src = "package helper\npublic fun ok(): Int = 1\n";
    let main_src = "\
package demo

import helper.ok
import helper.Ghost
import missing.pkg.*

fun run(): Int = ok()
";
    let source_set = serde_json::json!({
        "koven": {
            "sourceSet": {
                "schema": "koven.lsp.source-set",
                "version": 1,
                "roots": ["src"],
                "sources": [
                    {"root": "src", "logicalPath": "helper/helper.ko", "uri": helper_uri.as_str(), "text": helper_src},
                    {"root": "src", "logicalPath": "demo/main.ko", "uri": main_uri.as_str(), "text": main_src}
                ]
            }
        }
    });

    let (client, handle) = spawn_server();
    initialize_with_code_action_caps(&client, Some(source_set));
    let _ = receive_publications(&client, 2);
    let diag = open_doc_n(&client, &main_uri, main_src, 2);
    let l0148_count = diag
        .diagnostics
        .iter()
        .filter(|d| matches!(&d.code, Some(NumberOrString::String(c)) if c == "L0148"))
        .count();
    assert_eq!(
        l0148_count, 2,
        "expected 2 L0148 diagnostics, got {:?}",
        diag.diagnostics
    );

    // Valid used import must NOT get "Remove unresolved import".
    let valid_pos = position_of(main_src, "helper.ok");
    let valid_actions = request_code_actions(
        &client,
        2,
        &main_uri,
        Range::new(valid_pos, valid_pos),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    assert!(
        !valid_actions.iter().any(|a| matches!(
            a,
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Remove unresolved import"
        )),
        "valid import should not get Remove unresolved import: {valid_actions:?}"
    );

    // Exact unresolved import `import helper.Ghost` -> remove cleanly.
    let ghost_pos = position_of(main_src, "Ghost");
    let ghost_actions = request_code_actions(
        &client,
        3,
        &main_uri,
        Range::new(ghost_pos, ghost_pos),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix_ghost = ghost_actions
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Remove unresolved import" => {
                Some(ca)
            }
            _ => None,
        })
        .unwrap_or_else(|| {
            panic!("expected Remove unresolved import on Ghost, got {ghost_actions:?}")
        });
    assert_eq!(fix_ghost.is_preferred, Some(true));
    let after_ghost =
        apply_workspace_edit(main_src, &main_uri, fix_ghost.edit.as_ref().expect("edit"));
    assert!(
        !after_ghost.contains("Ghost"),
        "expected Ghost import removed, got:\n{after_ghost}"
    );
    let _ = change_doc_n(&client, &main_uri, 2, &after_ghost, 2);

    // Unresolved wildcard import `import missing.pkg.*` -> remove cleanly.
    let missing_pos = position_of(&after_ghost, "missing.pkg");
    let missing_actions = request_code_actions(
        &client,
        4,
        &main_uri,
        Range::new(missing_pos, missing_pos),
        Some(vec![CodeActionKind::QUICKFIX]),
    );
    let fix_missing = missing_actions
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Remove unresolved import" => {
                Some(ca)
            }
            _ => None,
        })
        .unwrap_or_else(|| {
            panic!("expected Remove unresolved import on missing.pkg, got {missing_actions:?}")
        });
    let after_both = apply_workspace_edit(
        &after_ghost,
        &main_uri,
        fix_missing.edit.as_ref().expect("edit"),
    );
    assert_eq!(
        after_both,
        "\
package demo

import helper.ok

fun run(): Int = ok()
"
    );
    let final_diag = change_doc_n(&client, &main_uri, 3, &after_both, 2);
    assert!(
        final_diag.diagnostics.is_empty(),
        "expected 0 diagnostics after removing both unresolved imports, got {:?}",
        final_diag.diagnostics
    );

    shutdown_server(&client, handle);
}
