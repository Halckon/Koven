use super::*;
use crate::server::{ServerOptions, run_with_options};
use lsp_types::{
    DidChangeWatchedFilesParams, FileChangeType, FileEvent, WorkspaceFolder,
    notification::DidChangeWatchedFiles,
};

#[test]
fn watched_files_changed_updates_base_text_of_open_document_for_did_close() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "koven_lsp_batch762_open_base_refresh_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(tmp_dir.join("src")).expect("mkdir");
    let tmp_dir = std::fs::canonicalize(&tmp_dir).expect("canonical tmp");
    std::fs::write(
        tmp_dir.join("project.toml"),
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nname = \"demo\"\nsource-roots = [\"src\"]\n",
    )
    .expect("manifest");
    let main_path = tmp_dir.join("src/main.ko");
    std::fs::write(&main_path, "fun broken(): Int = \"initial\"\n").expect("write initial");

    let root_uri: lsp_types::Uri = format!("file://{}", tmp_dir.display())
        .parse()
        .expect("root uri");
    let main_uri: lsp_types::Uri = format!("file://{}", main_path.display())
        .parse()
        .expect("main uri");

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
    let init_diag = receive_diagnostics(&client);
    assert!(
        !init_diag.diagnostics.is_empty(),
        "expected initial type error on broken()"
    );

    // 1. Open main.ko with clean overlay text.
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(
                main_uri.clone(),
                "koven".to_owned(),
                1,
                "fun edited(): Int = 1\n".to_owned(),
            ),
        })
        .expect("open"),
    );
    let open_diag = receive_diagnostics(&client);
    assert!(open_diag.diagnostics.is_empty(), "open: {open_diag:?}");

    // 2. External tool updates main.ko on disk to clean code and fires didChangeWatchedFiles(CHANGED).
    std::fs::write(&main_path, "fun diskClean(): Int = 2\n").expect("write diskClean");
    send_notification(
        &client,
        DidChangeWatchedFiles::METHOD,
        serde_json::to_value(DidChangeWatchedFilesParams {
            changes: vec![FileEvent::new(main_uri.clone(), FileChangeType::CHANGED)],
        })
        .expect("watched"),
    );

    // 3. User closes main.ko without saving; it must revert to the refreshed on-disk base (`diskClean`),
    // NOT the stale initial base (`broken`).
    send_notification(
        &client,
        DidCloseTextDocument::METHOD,
        serde_json::to_value(DidCloseTextDocumentParams {
            text_document: TextDocumentIdentifier::new(main_uri),
        })
        .expect("close"),
    );
    let close_diag = receive_diagnostics(&client);
    assert!(
        close_diag.diagnostics.is_empty(),
        "expected didClose to revert to refreshed disk base with 0 diagnostics, got: {:?}",
        close_diag.diagnostics
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
    let _ = std::fs::remove_dir_all(&tmp_dir);
}
