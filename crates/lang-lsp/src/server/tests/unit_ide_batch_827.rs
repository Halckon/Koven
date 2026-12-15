//! SPEC-0392 §827–§829 端到端 LSP 回归测试（L0111 / L0100 / L0122 QuickFix）。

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
    let mut byte_edits: Vec<(usize, usize, &str)> = edits
        .iter()
        .map(|te| {
            (
                to_byte(te.range.start),
                to_byte(te.range.end),
                te.new_text.as_str(),
            )
        })
        .collect();
    byte_edits.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    let mut out = source.to_owned();
    for (start, end, replacement) in byte_edits {
        out.replace_range(start..end, replacement);
    }
    out
}

fn request_code_actions(
    client: &Connection,
    id: i32,
    uri: &lsp_types::Uri,
    pos: Position,
) -> Vec<lsp_types::CodeAction> {
    send_request(
        client,
        RequestId::from(id),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            range: lsp_types::Range::new(pos, pos),
            context: CodeActionContext::default(),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("codeAction params"),
    );
    let resp = receive_response(client);
    let actions: Option<CodeActionResponse> =
        serde_json::from_value(resp.response_result.expect("codeAction result"))
            .expect("typed codeAction");
    actions
        .unwrap_or_default()
        .into_iter()
        .filter_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca) => Some(ca),
            CodeActionOrCommand::Command(_) => None,
        })
        .collect()
}

fn open_and_check(
    client: &Connection,
    uri: &lsp_types::Uri,
    version: i32,
    text: &str,
) -> PublishDiagnosticsParams {
    send_notification(
        client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: uri.clone(),
                language_id: "koven".to_owned(),
                version,
                text: text.to_owned(),
            },
        })
        .expect("didOpen"),
    );
    receive_diagnostics(client)
}

fn change_and_check(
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

#[test]
fn non_exhaustive_when_quickfix_adds_missing_enum_null_alias_and_else_branches() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));

    let model_uri: lsp_types::Uri = "file:///batch827_when_qf/model.ko".parse().expect("uri");
    let app_uri: lsp_types::Uri = "file:///batch827_when_qf/app.ko".parse().expect("uri");
    let model_source = concat!(
        "package model\n",
        "public enum class Shape {\n",
        "    Circle(radius: Int),\n",
        "    Rect(w: Int, h: Int),\n",
        "    Point\n",
        "}\n",
    );
    let app_source = concat!(
        "package app\n",
        "import model.Shape as S\n",
        "fun area(shape: S?): Int = when (shape) {\n",
        "    is S.Circle -> shape.radius\n",
        "}\n",
        "fun classify(n: Int): Int = when (n) {\n",
        "    0 -> 1\n",
        "}\n",
    );

    initialize_with_capabilities_and_options(
        &client,
        code_action_client_caps(),
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "model/model.ko", "uri": model_uri.as_str(), "text": model_source},
                {"root": "src", "logicalPath": "app/app.ko", "uri": app_uri.as_str(), "text": app_source}
            ]
        }}})),
    );
    let _ = receive_publications(&client, 2);

    // Open app.ko so we can re-verify edits via didChange.
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: app_uri.clone(),
                language_id: "koven".to_owned(),
                version: 1,
                text: app_source.to_owned(),
            },
        })
        .expect("didOpen"),
    );
    let _ = receive_publications(&client, 2);

    // 1. Nullable aliased enum `S?` missing payloaded `is S.Rect`, unit `S.Point`, and `null`.
    let when_enum_pos = position_of(app_source, "when (shape)", 0);
    let actions = request_code_actions(&client, 10, &app_uri, when_enum_pos);
    let add_branches = actions
        .iter()
        .find(|a| a.title == "Add missing 'when' branches")
        .unwrap_or_else(|| {
            panic!("expected 'Add missing when branches' quickfix, got {actions:?}")
        });
    assert_eq!(add_branches.kind, Some(CodeActionKind::QUICKFIX));
    assert_eq!(add_branches.is_preferred, Some(true));
    let after_enum = apply_single_file_edit(app_source, add_branches.edit.as_ref().expect("edit"));
    assert!(
        after_enum.contains("is S.Rect -> error(\"TODO\")"),
        "payloaded enum case must use `is Alias.Case`, got:\n{after_enum}"
    );
    assert!(
        after_enum.contains("S.Point -> error(\"TODO\")"),
        "unit enum case must use `Alias.Case`, got:\n{after_enum}"
    );
    assert!(
        after_enum.contains("null -> error(\"TODO\")"),
        "nullable enum subject must include `null`, got:\n{after_enum}"
    );

    // 2. Open domain `when (n)` must offer "Add 'else' branch".
    let when_int_pos = position_of(&after_enum, "when (n)", 0);
    send_notification(
        &client,
        DidChangeTextDocument::METHOD,
        serde_json::to_value(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier {
                uri: app_uri.clone(),
                version: 2,
            },
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: after_enum.clone(),
            }],
        })
        .expect("didChange"),
    );
    let _ = receive_publications(&client, 2);

    let int_actions = request_code_actions(&client, 11, &app_uri, when_int_pos);
    let add_else = int_actions
        .iter()
        .find(|a| a.title == "Add 'else' branch")
        .unwrap_or_else(|| panic!("expected Add 'else' branch quickfix, got {int_actions:?}"));
    let after_both = apply_single_file_edit(&after_enum, add_else.edit.as_ref().expect("edit"));
    assert!(
        after_both.contains("else -> error(\"TODO\")"),
        "expected else branch, got:\n{after_both}"
    );

    // Re-checking after both quickfixes must clear all diagnostics cleanly.
    send_notification(
        &client,
        DidChangeTextDocument::METHOD,
        serde_json::to_value(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier {
                uri: app_uri.clone(),
                version: 3,
            },
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: after_both,
            }],
        })
        .expect("didChange"),
    );
    let pubs = receive_publications(&client, 2);
    let app_pub = pubs
        .iter()
        .find(|p| p.uri == app_uri)
        .expect("app diagnostics");
    assert!(
        app_pub.diagnostics.is_empty(),
        "expected zero diagnostics after applying when quickfixes, got {:?}",
        app_pub.diagnostics
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

#[test]
fn invalid_override_quickfix_adds_missing_or_removes_redundant_override_modifier() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    initialize_with_capabilities_and_options(&client, code_action_client_caps(), None);

    let uri: lsp_types::Uri = "file:///batch828_override_qf/main.ko".parse().expect("uri");
    let source = concat!(
        "package app\n",
        "interface Greeter {\n",
        "    fun greet(): Int\n",
        "    inout fun bump(): Unit\n",
        "}\n",
        "class Impl : Greeter {\n",
        "    public fun greet(): Int = 1\n",
        "    inout fun bump(): Unit {}\n",
        "    public override fun unrelated(): Int = 2\n",
        "}\n",
    );
    let initial = open_and_check(&client, &uri, 1, source);
    assert_eq!(initial.diagnostics.len(), 3, "expected 3 L0100 diagnostics");

    // 1. Add missing `override` after `public` on `greet`.
    let greet_pos = position_of(source, "fun greet(): Int = 1", 0);
    let greet_name_pos = Position::new(greet_pos.line, greet_pos.character + 4);
    let actions1 = request_code_actions(&client, 20, &uri, greet_name_pos);
    let add_ov1 = actions1
        .iter()
        .find(|a| a.title == "Add 'override' modifier")
        .unwrap_or_else(|| panic!("expected Add 'override' modifier on greet, got {actions1:?}"));
    let step1 = apply_single_file_edit(source, add_ov1.edit.as_ref().expect("edit"));
    assert!(
        step1.contains("public override fun greet(): Int = 1"),
        "expected `public override fun greet`, got:\n{step1}"
    );
    let _ = change_and_check(&client, &uri, 2, &step1);

    // 2. Add missing `override` before receiver mode `inout` on `bump`.
    let bump_pos = position_of(&step1, "inout fun bump(): Unit {}", 0);
    let bump_name_pos = Position::new(bump_pos.line, bump_pos.character + 10);
    let actions2 = request_code_actions(&client, 21, &uri, bump_name_pos);
    let add_ov2 = actions2
        .iter()
        .find(|a| a.title == "Add 'override' modifier")
        .unwrap_or_else(|| panic!("expected Add 'override' modifier on bump, got {actions2:?}"));
    let step2 = apply_single_file_edit(&step1, add_ov2.edit.as_ref().expect("edit"));
    assert!(
        step2.contains("override inout fun bump(): Unit {}"),
        "expected `override inout fun bump`, got:\n{step2}"
    );
    let _ = change_and_check(&client, &uri, 3, &step2);

    // 3. Remove redundant `override` on `unrelated`.
    let ov_pos = position_of(&step2, "override fun unrelated", 0);
    let actions3 = request_code_actions(&client, 22, &uri, ov_pos);
    let rem_ov = actions3
        .iter()
        .find(|a| a.title == "Remove 'override' modifier")
        .unwrap_or_else(|| {
            panic!("expected Remove 'override' modifier on unrelated, got {actions3:?}")
        });
    let step3 = apply_single_file_edit(&step2, rem_ov.edit.as_ref().expect("edit"));
    assert!(
        step3.contains("public fun unrelated(): Int = 2"),
        "expected `public fun unrelated`, got:\n{step3}"
    );
    let final_diag = change_and_check(&client, &uri, 4, &step3);
    assert!(
        final_diag.diagnostics.is_empty(),
        "expected zero diagnostics after override quickfixes, got {:?}",
        final_diag.diagnostics
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

#[test]
fn call_argument_mode_quickfix_handles_missing_amp_extra_amp_and_immutable_val() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    initialize_with_capabilities_and_options(&client, code_action_client_caps(), None);

    let uri: lsp_types::Uri = "file:///batch829_arg_mode_qf/main.ko".parse().expect("uri");
    let source = concat!(
        "package app\n",
        "fun bump(inout target: Int): Unit { target += 1 }\n",
        "fun read(value: Int): Int = value\n",
        "fun demo(): Int {\n",
        "    var a = 1\n",
        "    bump(a)\n",
        "    bump(target = a)\n",
        "    val b = 2\n",
        "    bump(&b)\n",
        "    return read(&a)\n",
        "}\n",
    );
    let initial = open_and_check(&client, &uri, 1, source);
    assert_eq!(initial.diagnostics.len(), 4, "expected 4 L0122 diagnostics");

    // 1. Positional missing `&`: `bump(a)` -> `bump(&a)`.
    let pos1 = position_of(source, "bump(a)", 0);
    let actions1 = request_code_actions(
        &client,
        30,
        &uri,
        Position::new(pos1.line, pos1.character + 5),
    );
    let add_amp1 = actions1
        .iter()
        .find(|a| a.title == "Add '&' for 'inout' argument")
        .unwrap_or_else(|| panic!("expected Add '&' quickfix on positional arg, got {actions1:?}"));
    let step1 = apply_single_file_edit(source, add_amp1.edit.as_ref().expect("edit"));
    assert!(
        step1.contains("bump(&a)"),
        "expected `bump(&a)`, got:\n{step1}"
    );
    let _ = change_and_check(&client, &uri, 2, &step1);

    // 2. Named missing `&`: `bump(target = a)` -> `bump(target = &a)`.
    let pos2 = position_of(&step1, "target = a", 0);
    let actions2 = request_code_actions(&client, 31, &uri, pos2);
    let add_amp2 = actions2
        .iter()
        .find(|a| a.title == "Add '&' for 'inout' argument")
        .unwrap_or_else(|| panic!("expected Add '&' quickfix on named arg, got {actions2:?}"));
    let step2 = apply_single_file_edit(&step1, add_amp2.edit.as_ref().expect("edit"));
    assert!(
        step2.contains("bump(target = &a)"),
        "expected `bump(target = &a)`, got:\n{step2}"
    );
    let _ = change_and_check(&client, &uri, 3, &step2);

    // 3. Immutable `val b = 2` passed as `&b`: must offer "Change 'val' to 'var'" (NOT "Remove unexpected '&'").
    let pos3 = position_of(&step2, "&b", 0);
    let actions3 = request_code_actions(&client, 32, &uri, pos3);
    assert!(
        !actions3.iter().any(|a| a.title == "Remove unexpected '&'"),
        "immutable inout argument must not suggest removing '&', got {actions3:?}"
    );
    let to_var = actions3
        .iter()
        .find(|a| a.title == "Change 'val' to 'var'")
        .unwrap_or_else(|| panic!("expected Change 'val' to 'var' quickfix, got {actions3:?}"));
    let step3 = apply_single_file_edit(&step2, to_var.edit.as_ref().expect("edit"));
    assert!(
        step3.contains("var b = 2"),
        "expected `var b = 2`, got:\n{step3}"
    );
    let _ = change_and_check(&client, &uri, 4, &step3);

    // 4. Unexpected `&` on borrow param `read(&a)` -> `read(a)`.
    let pos4 = position_of(&step3, "read(&a)", 0);
    let actions4 = request_code_actions(
        &client,
        33,
        &uri,
        Position::new(pos4.line, pos4.character + 5),
    );
    let rem_amp = actions4
        .iter()
        .find(|a| a.title == "Remove unexpected '&'")
        .unwrap_or_else(|| panic!("expected Remove unexpected '&' quickfix, got {actions4:?}"));
    let step4 = apply_single_file_edit(&step3, rem_amp.edit.as_ref().expect("edit"));
    assert!(
        step4.contains("return read(a)"),
        "expected `return read(a)`, got:\n{step4}"
    );
    let final_diag = change_and_check(&client, &uri, 5, &step4);
    assert!(
        final_diag.diagnostics.is_empty(),
        "expected zero diagnostics after call argument mode quickfixes, got {:?}",
        final_diag.diagnostics
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}
