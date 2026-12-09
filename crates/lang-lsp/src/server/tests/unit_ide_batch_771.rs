use super::*;

#[test]
fn l0101_quickfix_generates_disambiguating_override_for_conflicting_default_methods() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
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
    initialize_with_capabilities_and_options(&client, caps, None);

    let uri: lsp_types::Uri = "file:///workspace/diamond_default.ko".parse().expect("uri");
    let src = "interface Left {\n    fun ping(): Int = 1\n}\n\
               interface Right {\n    fun ping(): Int = 2\n}\n\
               class Both : Left, Right {}\n";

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
    assert!(
        diag.diagnostics
            .iter()
            .any(|d| d.code == Some(lsp_types::NumberOrString::String("L0102".to_owned()))),
        "expected L0102 on Both, got: {:?}",
        diag.diagnostics
    );

    let both_pos = position_of(src, "Both", 0);
    send_request(
        &client,
        RequestId::from(1290_i32),
        lsp_types::request::CodeActionRequest::METHOD,
        serde_json::to_value(lsp_types::CodeActionParams {
            text_document: TextDocumentIdentifier::new(uri),
            range: lsp_types::Range::new(both_pos, both_pos),
            context: lsp_types::CodeActionContext {
                diagnostics: diag.diagnostics,
                only: Some(vec![lsp_types::CodeActionKind::QUICKFIX]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("codeAction"),
    );
    let resp = receive_response(&client);
    let actions: Vec<lsp_types::CodeActionOrCommand> =
        serde_json::from_value(resp.response_result.expect("ok")).expect("actions");
    let fix = actions
        .iter()
        .find_map(|a| match a {
            lsp_types::CodeActionOrCommand::CodeAction(ca)
                if ca.title == "Implement missing interface members" =>
            {
                Some(ca)
            }
            _ => None,
        })
        .unwrap_or_else(|| {
            panic!("expected L0101 quickfix for diamond conflict, got: {actions:?}")
        });
    let edit_json = serde_json::to_string(&fix.edit).expect("json");
    assert!(
        edit_json.contains("override fun ping(): Int"),
        "expected disambiguating override stub for conflicting default ping(): {edit_json}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn watched_files_logs_error_when_project_toml_becomes_invalid() {
    use crate::server::{ServerOptions, run_with_options};
    use lsp_types::{
        DidChangeWatchedFilesParams, FileChangeType, FileEvent, LogMessageParams, MessageType,
        WorkspaceFolder,
        notification::{DidChangeWatchedFiles, LogMessage},
    };

    let tmp_dir = std::env::temp_dir().join(format!(
        "koven_lsp_batch772_invalid_manifest_reload_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(tmp_dir.join("src")).expect("mkdir");
    let tmp_dir = std::fs::canonicalize(&tmp_dir).expect("canonical tmp");
    let manifest_path = tmp_dir.join("project.toml");
    std::fs::write(
        &manifest_path,
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nname = \"demo\"\nsource-roots = [\"src\"]\n",
    )
    .expect("manifest");
    std::fs::write(tmp_dir.join("src/main.ko"), "fun ok(): Int = 1\n").expect("write main");

    let root_uri: lsp_types::Uri = format!("file://{}", tmp_dir.display())
        .parse()
        .expect("root uri");
    let manifest_uri: lsp_types::Uri = format!("file://{}", manifest_path.display())
        .parse()
        .expect("manifest uri");

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| {
        run_with_options(
            server,
            ServerOptions {
                workspace_manifest: true,
                diagnostic_context: false,
            },
        )
    });

    client
        .sender
        .send(Message::Request(Request {
            id: RequestId::from(1_i32),
            method: Initialize::METHOD.to_owned(),
            params: serde_json::to_value(InitializeParams {
                workspace_folders: Some(vec![WorkspaceFolder {
                    uri: root_uri,
                    name: "demo".to_owned(),
                }]),
                ..InitializeParams::default()
            })
            .expect("params"),
        }))
        .expect("init");
    let _ = receive_response(&client);
    send_notification(
        &client,
        Initialized::METHOD,
        serde_json::to_value(InitializedParams {}).expect("initialized"),
    );
    let _ = receive_diagnostics(&client);

    // Corrupt project.toml on disk and notify watched-files change.
    std::fs::write(&manifest_path, "schema = \"wrong.schema\"\nversion = 1\n")
        .expect("corrupt manifest");
    send_notification(
        &client,
        DidChangeWatchedFiles::METHOD,
        serde_json::to_value(DidChangeWatchedFilesParams {
            changes: vec![FileEvent::new(manifest_uri, FileChangeType::CHANGED)],
        })
        .expect("watched"),
    );

    // Server must emit a window/logMessage error rather than silently swallowing the failure.
    let msg = client
        .receiver
        .recv_timeout(std::time::Duration::from_secs(2))
        .expect("expected window/logMessage notification on invalid project.toml reload");
    let Message::Notification(note) = msg else {
        panic!("expected Notification, got: {msg:?}");
    };
    assert_eq!(
        note.method,
        LogMessage::METHOD,
        "unexpected method: {note:?}"
    );
    let params: LogMessageParams = serde_json::from_value(note.params).expect("log params");
    assert_eq!(params.typ, MessageType::ERROR);
    assert!(
        params.message.contains("project.toml"),
        "expected project.toml context in log message, got: {}",
        params.message
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
    let _ = std::fs::remove_dir_all(&tmp_dir);
}
