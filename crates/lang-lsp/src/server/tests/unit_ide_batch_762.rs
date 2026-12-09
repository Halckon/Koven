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

#[test]
fn watched_files_batches_multiple_closed_changes_atomically() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "koven_lsp_batch763_atomic_watch_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(tmp_dir.join("src/lib")).expect("mkdir lib");
    std::fs::create_dir_all(tmp_dir.join("src/app")).expect("mkdir app");
    let tmp_dir = std::fs::canonicalize(&tmp_dir).expect("canonical tmp");
    std::fs::write(
        tmp_dir.join("project.toml"),
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nname = \"demo\"\nsource-roots = [\"src\"]\n",
    )
    .expect("manifest");
    let lib_path = tmp_dir.join("src/lib/api.ko");
    let app_path = tmp_dir.join("src/app/main.ko");
    std::fs::write(&lib_path, "package lib\npublic fun foo(x: Int): Int = x\n").expect("write lib");
    std::fs::write(
        &app_path,
        "package app\nimport lib.foo\nfun main(): Int = foo(1)\n",
    )
    .expect("write app");

    let root_uri: lsp_types::Uri = format!("file://{}", tmp_dir.display())
        .parse()
        .expect("root uri");
    let lib_uri: lsp_types::Uri = format!("file://{}", lib_path.display())
        .parse()
        .expect("lib uri");
    let app_uri: lsp_types::Uri = format!("file://{}", app_path.display())
        .parse()
        .expect("app uri");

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
    let init_pubs = receive_publications(&client, 2);
    assert!(
        init_pubs.iter().all(|p| p.diagnostics.is_empty()),
        "init: {init_pubs:?}"
    );

    // Refactor `foo` -> `bar` across both closed files on disk and deliver one batched watched-files event.
    std::fs::write(&lib_path, "package lib\npublic fun bar(x: Int): Int = x\n")
        .expect("write lib2");
    std::fs::write(
        &app_path,
        "package app\nimport lib.bar\nfun main(): Int = bar(1)\n",
    )
    .expect("write app2");
    send_notification(
        &client,
        DidChangeWatchedFiles::METHOD,
        serde_json::to_value(DidChangeWatchedFilesParams {
            changes: vec![
                FileEvent::new(lib_uri, FileChangeType::CHANGED),
                FileEvent::new(app_uri.clone(), FileChangeType::CHANGED),
            ],
        })
        .expect("watched"),
    );

    // Must receive exactly ONE atomic publication wave (2 notifications) with 0 diagnostics.
    let pubs = receive_publications(&client, 2);
    assert!(
        pubs.iter().all(|p| p.diagnostics.is_empty()),
        "expected atomic batch refresh with 0 transient diagnostics, got: {pubs:?}"
    );

    // Next message after a request must be its direct Response, not a second diagnostics wave.
    send_request(
        &client,
        RequestId::from(1220_i32),
        lsp_types::request::DocumentSymbolRequest::METHOD,
        serde_json::to_value(lsp_types::DocumentSymbolParams {
            text_document: TextDocumentIdentifier::new(app_uri),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("doc symbols"),
    );
    let next_msg = client.receiver.recv_timeout(TIMEOUT).expect("next message");
    assert!(
        matches!(next_msg, Message::Response(ref r) if r.id == RequestId::from(1220_i32)),
        "expected single atomic publish wave followed by direct response, got: {next_msg:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn prepare_rename_rejects_when_affected_closed_file_is_stale_on_disk() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "koven_lsp_batch764_stale_prepare_rename_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(tmp_dir.join("src/lib")).expect("mkdir lib");
    std::fs::create_dir_all(tmp_dir.join("src/app")).expect("mkdir app");
    let tmp_dir = std::fs::canonicalize(&tmp_dir).expect("canonical tmp");
    std::fs::write(
        tmp_dir.join("project.toml"),
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nname = \"demo\"\nsource-roots = [\"src\"]\n",
    )
    .expect("manifest");
    let lib_path = tmp_dir.join("src/lib/api.ko");
    let app_path = tmp_dir.join("src/app/main.ko");
    let lib_src = "package lib\npublic fun target(x: Int): Int = x\n";
    let app_src = "package app\nimport lib.target\nfun main(): Int = target(1)\n";
    std::fs::write(&lib_path, lib_src).expect("write lib");
    std::fs::write(&app_path, app_src).expect("write app");

    let root_uri: lsp_types::Uri = format!("file://{}", tmp_dir.display())
        .parse()
        .expect("root uri");
    let lib_uri: lsp_types::Uri = format!("file://{}", lib_path.display())
        .parse()
        .expect("lib uri");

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
    let _ = receive_publications(&client, 2);

    // Open lib/api.ko, while app/main.ko remains closed and is silently modified on disk.
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(
                lib_uri.clone(),
                "koven".to_owned(),
                1,
                lib_src.to_owned(),
            ),
        })
        .expect("open"),
    );
    let _ = receive_publications(&client, 2);
    std::fs::write(&app_path, "// externally modified\n").expect("mutate closed file");

    // prepareRename on `target` in lib/api.ko must reject because closed app/main.ko is stale on disk.
    let target_pos = position_of(lib_src, "target", 0);
    send_request(
        &client,
        RequestId::from(1230_i32),
        lsp_types::request::PrepareRenameRequest::METHOD,
        serde_json::to_value(lsp_types::TextDocumentPositionParams {
            text_document: TextDocumentIdentifier::new(lib_uri),
            position: target_pos,
        })
        .expect("prepareRename"),
    );
    let resp = receive_response(&client);
    let err = resp.response_result.expect_err(
        "expected prepareRename to reject when an affected closed file is stale on disk",
    );
    assert!(
        err.message.contains("on-disk content changed"),
        "expected StaleClosedFile message, got: {}",
        err.message
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
    let _ = std::fs::remove_dir_all(&tmp_dir);
}
