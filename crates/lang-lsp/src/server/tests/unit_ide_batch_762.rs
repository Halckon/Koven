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

#[test]
fn l0101_quickfix_skips_super_interface_method_implemented_by_sub_interface_default() {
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

    let uri: lsp_types::Uri = "file:///workspace/sub_iface_default.ko"
        .parse()
        .expect("uri");
    let src = "interface Base {\n    fun ping(): Int\n    fun pong(): Int\n}\n\
               interface Sub : Base {\n    fun ping(): Int = 1\n}\n\
               class Impl : Base, Sub {}\n";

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
            .any(|d| d.code == Some(lsp_types::NumberOrString::String("L0101".to_owned()))),
        "expected L0101 on Impl, got: {:?}",
        diag.diagnostics
    );

    let diags_for_msg = diag.diagnostics.clone();
    let impl_pos = position_of(src, "Impl", 0);
    send_request(
        &client,
        RequestId::from(1240_i32),
        lsp_types::request::CodeActionRequest::METHOD,
        serde_json::to_value(lsp_types::CodeActionParams {
            text_document: TextDocumentIdentifier::new(uri),
            range: lsp_types::Range::new(impl_pos, impl_pos),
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
            panic!("expected L0101 quickfix; diags={diags_for_msg:?}, actions={actions:?}")
        });
    let edit_json = serde_json::to_string(&fix.edit).expect("json");
    assert!(
        edit_json.contains("fun pong()"),
        "expected stub for missing abstract pong(): {edit_json}"
    );
    assert!(
        !edit_json.contains("fun ping()"),
        "must not generate redundant stub for Base.ping() already defaulted in Sub: {edit_json}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn signature_help_selects_matching_overload_for_positional_and_named_arguments() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///workspace/overload_sig.ko".parse().expect("uri");
    let src = "fun render(a: Int): Int = a\n\
               fun render(a: Int, label: String): Int = a\n\
               fun demo(): Int {\n\
                   val x = render(1, \n\
                   val y = render(label = \n\
                   0\n\
               }\n";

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
    let _ = receive_diagnostics(&client);

    // 1. Positional second argument `render(1, |`: must select the 2-param overload (index 1).
    let pos_marker = "render(1, ";
    let pos_idx = src.find(pos_marker).expect("pos_marker") + pos_marker.len();
    let pos_line = src[..pos_idx].bytes().filter(|&b| b == b'\n').count() as u32;
    let pos_col = (pos_idx - src[..pos_idx].rfind('\n').map_or(0, |i| i + 1)) as u32;
    send_request(
        &client,
        RequestId::from(1250_i32),
        lsp_types::request::SignatureHelpRequest::METHOD,
        serde_json::to_value(lsp_types::SignatureHelpParams {
            text_document_position_params: lsp_types::TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri.clone()),
                position: lsp_types::Position::new(pos_line, pos_col),
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sig help positional"),
    );
    let resp = receive_response(&client);
    let sig: lsp_types::SignatureHelp =
        serde_json::from_value(resp.response_result.expect("ok")).expect("sig");
    assert_eq!(sig.signatures.len(), 2, "expected 2 overloads: {sig:?}");
    assert_eq!(
        sig.active_signature,
        Some(1),
        "expected 2-param overload to be active for `render(1, `: {sig:?}"
    );
    assert_eq!(sig.active_parameter, Some(1), "active param: {sig:?}");

    // 2. Named argument `render(label = |`: must select the overload containing `label` (index 1)
    // and highlight `label` (parameter index 1).
    let named_marker = "render(label = ";
    let named_idx = src.find(named_marker).expect("named_marker") + named_marker.len();
    let named_line = src[..named_idx].bytes().filter(|&b| b == b'\n').count() as u32;
    let named_col = (named_idx - src[..named_idx].rfind('\n').map_or(0, |i| i + 1)) as u32;
    send_request(
        &client,
        RequestId::from(1251_i32),
        lsp_types::request::SignatureHelpRequest::METHOD,
        serde_json::to_value(lsp_types::SignatureHelpParams {
            text_document_position_params: lsp_types::TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri),
                position: lsp_types::Position::new(named_line, named_col),
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sig help named"),
    );
    let resp2 = receive_response(&client);
    let sig2: lsp_types::SignatureHelp =
        serde_json::from_value(resp2.response_result.expect("ok")).expect("sig2");
    assert_eq!(sig2.signatures.len(), 2, "expected 2 overloads: {sig2:?}");
    assert_eq!(
        sig2.active_signature,
        Some(1),
        "expected overload with `label` to be active for `render(label = `: {sig2:?}"
    );
    assert_eq!(
        sig2.active_parameter,
        Some(1),
        "expected `label` parameter index 1: {sig2:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn auto_import_completion_includes_same_name_declarations_from_multiple_packages() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "koven_lsp_batch767_multi_pkg_auto_import_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(tmp_dir.join("src/alpha")).expect("mkdir alpha");
    std::fs::create_dir_all(tmp_dir.join("src/beta")).expect("mkdir beta");
    std::fs::create_dir_all(tmp_dir.join("src/app")).expect("mkdir app");
    let tmp_dir = std::fs::canonicalize(&tmp_dir).expect("canonical tmp");
    std::fs::write(
        tmp_dir.join("project.toml"),
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nname = \"demo\"\nsource-roots = [\"src\"]\n",
    )
    .expect("manifest");
    let alpha_path = tmp_dir.join("src/alpha/tool.ko");
    let beta_path = tmp_dir.join("src/beta/tool.ko");
    let app_path = tmp_dir.join("src/app/main.ko");
    std::fs::write(
        &alpha_path,
        "package alpha\npublic fun sharedTool(): Int = 1\npublic fun sharedTool(x: Int): Int = x\n",
    )
    .expect("write alpha");
    std::fs::write(
        &beta_path,
        "package beta\npublic fun sharedTool(): Int = 2\n",
    )
    .expect("write beta");
    let app_src = "package app\nfun main(): Int {\n    sharedT\n}\n";
    std::fs::write(&app_path, app_src).expect("write app");

    let root_uri: lsp_types::Uri = format!("file://{}", tmp_dir.display())
        .parse()
        .expect("root uri");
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
    let _ = receive_publications(&client, 3);

    let marker = "sharedT";
    let offset = app_src.find(marker).expect("marker") + marker.len();
    let line = app_src[..offset].bytes().filter(|&b| b == b'\n').count() as u32;
    let col = (offset - app_src[..offset].rfind('\n').map_or(0, |i| i + 1)) as u32;
    send_request(
        &client,
        RequestId::from(1260_i32),
        lsp_types::request::Completion::METHOD,
        serde_json::to_value(lsp_types::CompletionParams {
            text_document_position: lsp_types::TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(app_uri),
                position: lsp_types::Position::new(line, col),
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("completion"),
    );
    let resp = receive_response(&client);
    let list: lsp_types::CompletionResponse =
        serde_json::from_value(resp.response_result.expect("ok")).expect("completion resp");
    let items = match list {
        lsp_types::CompletionResponse::Array(items) => items,
        lsp_types::CompletionResponse::List(l) => l.items,
    };
    let shared_items: Vec<&lsp_types::CompletionItem> =
        items.iter().filter(|i| i.label == "sharedTool").collect();
    assert_eq!(
        shared_items.len(),
        2,
        "expected distinct auto-import items for alpha.sharedTool and beta.sharedTool (with alpha overloads deduped), got: {shared_items:?}"
    );
    let edits_joined: Vec<String> = shared_items
        .iter()
        .map(|i| serde_json::to_string(&i.additional_text_edits).expect("edits json"))
        .collect();
    assert!(
        edits_joined
            .iter()
            .any(|e| e.contains("import alpha.sharedTool")),
        "missing alpha.sharedTool auto-import: {edits_joined:?}"
    );
    assert!(
        edits_joined
            .iter()
            .any(|e| e.contains("import beta.sharedTool")),
        "missing beta.sharedTool auto-import: {edits_joined:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn implementation_of_interface_method_includes_sub_interface_default_and_skips_abstract() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///workspace/sub_iface_impl.ko".parse().expect("uri");
    let src = "interface Base {\n    fun ping(): Int\n}\n\
               interface AbstractSub : Base {\n    fun ping(): Int\n}\n\
               interface DefaultSub : Base {\n    fun ping(): Int = 1\n}\n\
               class Impl : Base {\n    override fun ping(): Int = 2\n}\n";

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
    let _ = receive_diagnostics(&client);

    let base_ping_pos = position_of(src, "ping", 0);
    let default_sub_ping_line = position_of(src, "ping", 2).line;
    let impl_ping_line = position_of(src, "ping", 3).line;
    let abstract_sub_ping_line = position_of(src, "ping", 1).line;

    send_request(
        &client,
        RequestId::from(1270_i32),
        lsp_types::request::GotoImplementation::METHOD,
        serde_json::to_value(lsp_types::GotoDefinitionParams {
            text_document_position_params: lsp_types::TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(uri),
                position: base_ping_pos,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("implementation"),
    );
    let resp = receive_response(&client);
    let goto: lsp_types::GotoDefinitionResponse =
        serde_json::from_value(resp.response_result.expect("ok")).expect("goto");
    let locs = match goto {
        lsp_types::GotoDefinitionResponse::Scalar(l) => vec![l],
        lsp_types::GotoDefinitionResponse::Array(ls) => ls,
        lsp_types::GotoDefinitionResponse::Link(ls) => ls
            .into_iter()
            .map(|l| lsp_types::Location::new(l.target_uri, l.target_selection_range))
            .collect(),
    };
    let lines: Vec<u32> = locs.iter().map(|l| l.range.start.line).collect();
    assert!(
        lines.contains(&default_sub_ping_line),
        "expected DefaultSub.ping (line {default_sub_ping_line}) in implementations, got lines: {lines:?}"
    );
    assert!(
        lines.contains(&impl_ping_line),
        "expected Impl.ping (line {impl_ping_line}) in implementations, got lines: {lines:?}"
    );
    assert!(
        !lines.contains(&abstract_sub_ping_line),
        "must not include abstract AbstractSub.ping (line {abstract_sub_ping_line}), got lines: {lines:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn semantic_tokens_colors_import_alias_declaration_with_target_token_type() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "koven_lsp_batch770_import_alias_tokens_{}",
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
    let lib_path = tmp_dir.join("src/lib/types.ko");
    let app_path = tmp_dir.join("src/app/main.ko");
    std::fs::write(
        &lib_path,
        "package lib\npublic class Point(val x: Int)\npublic fun make(x: Int): Point = Point(x)\n",
    )
    .expect("write lib");
    let app_src = "package app\nimport lib.Point as Pt\nimport lib.make as createPt\nfun demo(): Pt = createPt(1)\n";
    std::fs::write(&app_path, app_src).expect("write app");

    let root_uri: lsp_types::Uri = format!("file://{}", tmp_dir.display())
        .parse()
        .expect("root uri");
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
    let _ = receive_publications(&client, 2);

    send_request(
        &client,
        RequestId::from(1285_i32),
        lsp_types::request::SemanticTokensFullRequest::METHOD,
        serde_json::to_value(lsp_types::SemanticTokensParams {
            text_document: TextDocumentIdentifier::new(app_uri),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("semanticTokens"),
    );
    let resp = receive_response(&client);
    let result: lsp_types::SemanticTokensResult =
        serde_json::from_value(resp.response_result.expect("ok")).expect("tokens");
    let data = match result {
        lsp_types::SemanticTokensResult::Tokens(t) => t.data,
        lsp_types::SemanticTokensResult::Partial(p) => p.data,
    };

    // Decode delta tokens to `(line, col, len, token_type, modifiers)`.
    let mut decoded = Vec::new();
    let mut line = 0u32;
    let mut col = 0u32;
    for tok in data {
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

    let pt_alias_pos = position_of(app_src, "Pt", 0);
    let create_alias_pos = position_of(app_src, "createPt", 0);
    let pt_tok = decoded
        .iter()
        .find(|&&(l, c, _, _, _)| l == pt_alias_pos.line && c == pt_alias_pos.character);
    let create_tok = decoded
        .iter()
        .find(|&&(l, c, _, _, _)| l == create_alias_pos.line && c == create_alias_pos.character);

    // TT_CLASS = 1, TT_FUNCTION = 6, MOD_DECLARATION = 1 << 0.
    assert!(
        matches!(pt_tok, Some(&(_, _, 2, 1, mods)) if mods & 1 != 0),
        "expected `Pt` import alias at {pt_alias_pos:?} to be CLASS+DECLARATION, got: {pt_tok:?} (all={decoded:?})"
    );
    assert!(
        matches!(create_tok, Some(&(_, _, 8, 6, mods)) if mods & 1 != 0),
        "expected `createPt` import alias at {create_alias_pos:?} to be FUNCTION+DECLARATION, got: {create_tok:?} (all={decoded:?})"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
    let _ = std::fs::remove_dir_all(&tmp_dir);
}
