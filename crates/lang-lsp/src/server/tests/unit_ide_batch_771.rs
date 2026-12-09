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

#[test]
fn completion_skips_call_parens_snippet_in_imports_and_before_existing_parens() {
    use crate::server::{ServerOptions, run_with_options};
    use lsp_types::{
        ClientCapabilities, CompletionClientCapabilities, CompletionItemCapability,
        CompletionParams, CompletionResponse, InsertTextFormat, TextDocumentClientCapabilities,
        TextDocumentPositionParams, WorkspaceFolder, request::Completion,
    };

    let tmp_dir = std::env::temp_dir().join(format!(
        "koven_lsp_batch773_snippet_context_{}",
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
    std::fs::write(
        tmp_dir.join("src/lib/api.ko"),
        "package lib\npublic fun helper(x: Int): Int = x\n",
    )
    .expect("write lib");
    let app_path = tmp_dir.join("src/app/main.ko");
    let app_src =
        "package app\nimport lib.hel\nfun localFn(x: Int): Int = x\nfun main(): Int = localFn(1)\n";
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

    let caps = ClientCapabilities {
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
    };
    client
        .sender
        .send(Message::Request(Request {
            id: RequestId::from(1_i32),
            method: Initialize::METHOD.to_owned(),
            params: serde_json::to_value(InitializeParams {
                capabilities: caps,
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

    // 1. Inside `import lib.hel|`: `helper` must NOT insert `helper($1)` snippet.
    let imp_pos = position_of(app_src, "hel", 0);
    let imp_cursor = lsp_types::Position::new(imp_pos.line, imp_pos.character + 3);
    send_request(
        &client,
        RequestId::from(1300_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(app_uri.clone()),
                position: imp_cursor,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("completion import"),
    );
    let resp = receive_response(&client);
    let list: CompletionResponse =
        serde_json::from_value(resp.response_result.expect("ok")).expect("resp");
    let items = match list {
        CompletionResponse::Array(items) => items,
        CompletionResponse::List(l) => l.items,
    };
    let helper_item = items
        .iter()
        .find(|i| i.label == "helper")
        .unwrap_or_else(|| panic!("expected `helper` in import completion, got: {items:?}"));
    assert_ne!(
        helper_item.insert_text_format,
        Some(InsertTextFormat::SNIPPET),
        "must not emit call-parens snippet inside import statement: {helper_item:?}"
    );
    assert!(
        helper_item.insert_text.is_none(),
        "must not emit insert_text with parens inside import statement: {helper_item:?}"
    );

    // 2. Inside `local|Fn(1)` (already followed by `(`): `localFn` must NOT emit duplicate parens snippet.
    let call_pos = position_of(app_src, "localFn", 1);
    let call_cursor = lsp_types::Position::new(call_pos.line, call_pos.character + 5);
    send_request(
        &client,
        RequestId::from(1301_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(app_uri),
                position: call_cursor,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("completion before paren"),
    );
    let resp2 = receive_response(&client);
    let list2: CompletionResponse =
        serde_json::from_value(resp2.response_result.expect("ok")).expect("resp2");
    let items2 = match list2 {
        CompletionResponse::Array(items) => items,
        CompletionResponse::List(l) => l.items,
    };
    let local_item = items2
        .iter()
        .find(|i| i.label == "localFn")
        .unwrap_or_else(|| panic!("expected `localFn` in completion, got: {items2:?}"));
    assert_ne!(
        local_item.insert_text_format,
        Some(InsertTextFormat::SNIPPET),
        "must not emit duplicate call-parens snippet before existing `(`: {local_item:?}"
    );
    assert!(
        local_item.insert_text.is_none(),
        "must not emit insert_text with parens before existing `(`: {local_item:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn l0101_quickfix_skips_overridden_super_interface_default_chain() {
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

    let uri: lsp_types::Uri = "file:///workspace/sub_override_default.ko"
        .parse()
        .expect("uri");
    let src = "interface Base {\n    fun ping(): Int = 1\n    fun pong(): Int\n}\n\
               interface Sub : Base {\n    fun ping(): Int = 2\n}\n\
               class Impl : Sub {}\n";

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

    let impl_pos = position_of(src, "Impl", 0);
    send_request(
        &client,
        RequestId::from(1310_i32),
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
        .unwrap_or_else(|| panic!("expected L0101 quickfix, got: {actions:?}"));
    let edit_json = serde_json::to_string(&fix.edit).expect("json");
    assert!(
        edit_json.contains("fun pong()"),
        "expected stub for missing abstract pong(): {edit_json}"
    );
    assert!(
        !edit_json.contains("fun ping()"),
        "must not treat Sub.ping() overriding Base.ping() as a diamond conflict: {edit_json}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn unused_import_quickfix_flags_duplicate_exact_import() {
    use crate::server::{ServerOptions, run_with_options};
    use lsp_types::{
        ClientCapabilities, CodeActionClientCapabilities, CodeActionContext, CodeActionKind,
        CodeActionKindLiteralSupport, CodeActionLiteralSupport, CodeActionOrCommand,
        CodeActionParams, TextDocumentClientCapabilities, WorkspaceFolder,
        request::CodeActionRequest,
    };

    let tmp_dir = std::env::temp_dir().join(format!(
        "koven_lsp_batch775_dup_import_{}",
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
    std::fs::write(
        tmp_dir.join("src/lib/api.ko"),
        "package lib\npublic fun helper(): Int = 42\n",
    )
    .expect("write lib");
    let app_path = tmp_dir.join("src/app/main.ko");
    let app_src = "package app\nimport lib.helper\nimport lib.helper\nfun main(): Int = helper()\n";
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

    let caps = ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
            code_action: Some(CodeActionClientCapabilities {
                code_action_literal_support: Some(CodeActionLiteralSupport {
                    code_action_kind: CodeActionKindLiteralSupport {
                        value_set: vec![CodeActionKind::QUICKFIX.as_str().to_owned()],
                    },
                }),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    client
        .sender
        .send(Message::Request(Request {
            id: RequestId::from(1_i32),
            method: Initialize::METHOD.to_owned(),
            params: serde_json::to_value(InitializeParams {
                capabilities: caps,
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

    // 1. First `import lib.helper` (line 1) is the active import -> must NOT offer Remove.
    let first_pos = position_of(app_src, "import lib.helper", 0);
    send_request(
        &client,
        RequestId::from(1320_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(app_uri.clone()),
            range: lsp_types::Range::new(first_pos, first_pos),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::QUICKFIX]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("codeAction first"),
    );
    let resp1 = receive_response(&client);
    let actions1: Vec<CodeActionOrCommand> =
        serde_json::from_value(resp1.response_result.expect("ok")).expect("actions1");
    assert!(
        actions1.is_empty(),
        "first active import must not be flagged as unused: {actions1:?}"
    );

    // 2. Second `import lib.helper` (line 2) is a redundant duplicate -> MUST offer Remove.
    let second_pos = position_of(app_src, "import lib.helper", 1);
    send_request(
        &client,
        RequestId::from(1321_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(app_uri),
            range: lsp_types::Range::new(second_pos, second_pos),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::QUICKFIX]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("codeAction second"),
    );
    let resp2 = receive_response(&client);
    let actions2: Vec<CodeActionOrCommand> =
        serde_json::from_value(resp2.response_result.expect("ok")).expect("actions2");
    assert!(
        actions2.iter().any(|a| matches!(
            a,
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Remove unused import"
        )),
        "expected Remove unused import QuickFix on duplicate import, got: {actions2:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn signature_help_and_explicit_type_respect_same_package_shadowing_of_wildcard_import() {
    use crate::server::{ServerOptions, run_with_options};
    use lsp_types::{
        ClientCapabilities, CodeActionClientCapabilities, CodeActionContext, CodeActionKind,
        CodeActionKindLiteralSupport, CodeActionLiteralSupport, CodeActionOrCommand,
        CodeActionParams, SignatureHelp, SignatureHelpParams, TextDocumentClientCapabilities,
        TextDocumentPositionParams, WorkspaceFolder,
        request::{CodeActionRequest, SignatureHelpRequest},
    };

    let tmp_dir = std::env::temp_dir().join(format!(
        "koven_lsp_batch776_same_pkg_wildcard_shadow_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(tmp_dir.join("src/other")).expect("mkdir other");
    std::fs::create_dir_all(tmp_dir.join("src/app")).expect("mkdir app");
    let tmp_dir = std::fs::canonicalize(&tmp_dir).expect("canonical tmp");
    std::fs::write(
        tmp_dir.join("project.toml"),
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nname = \"demo\"\nsource-roots = [\"src\"]\n",
    )
    .expect("manifest");
    std::fs::write(
        tmp_dir.join("src/other/api.ko"),
        "package other\npublic class Item(val label: String)\npublic fun helper(s: String): String = s\n",
    )
    .expect("write other");
    std::fs::write(
        tmp_dir.join("src/app/local.ko"),
        "package app\npublic class Item(val id: Int)\npublic fun helper(n: Int): Int = n\n",
    )
    .expect("write app local");
    let main_path = tmp_dir.join("src/app/main.ko");
    let main_src =
        "package app\nimport other.*\nfun demo(): Int {\n    val it = Item(1)\n    helper(\n}\n";
    std::fs::write(&main_path, main_src).expect("write main");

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

    let caps = ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
            code_action: Some(CodeActionClientCapabilities {
                code_action_literal_support: Some(CodeActionLiteralSupport {
                    code_action_kind: CodeActionKindLiteralSupport {
                        value_set: vec![CodeActionKind::REFACTOR_REWRITE.as_str().to_owned()],
                    },
                }),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    client
        .sender
        .send(Message::Request(Request {
            id: RequestId::from(1_i32),
            method: Initialize::METHOD.to_owned(),
            params: serde_json::to_value(InitializeParams {
                capabilities: caps,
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

    // 1. `helper(` must show ONLY same-package `app.helper(n: Int)`, NOT wildcard-imported `other.helper(s: String)`.
    let call_marker = "helper(";
    let idx = main_src.find(call_marker).expect("marker") + call_marker.len();
    let line = main_src[..idx].bytes().filter(|&b| b == b'\n').count() as u32;
    let col = (idx - main_src[..idx].rfind('\n').map_or(0, |i| i + 1)) as u32;
    send_request(
        &client,
        RequestId::from(1330_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(main_uri.clone()),
                position: lsp_types::Position::new(line, col),
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sigHelp"),
    );
    let resp = receive_response(&client);
    let sig: SignatureHelp =
        serde_json::from_value(resp.response_result.expect("ok")).expect("sig");
    assert_eq!(
        sig.signatures.len(),
        1,
        "same-package helper must shadow wildcard-imported other.helper, got: {:?}",
        sig.signatures
    );
    assert!(
        sig.signatures[0].label.contains("n: Int"),
        "expected same-package helper(n: Int), got: {:?}",
        sig.signatures
    );

    // 2. Fix syntax so `val it = Item(1)` is cleanly typed, then check explicit type refactor uses bare `Item`.
    let clean_src = "package app\nimport other.*\nfun demo(): Int {\n    val it = Item(1)\n    helper(it.id)\n}\n";
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(
                main_uri.clone(),
                "koven".to_owned(),
                1,
                clean_src.to_owned(),
            ),
        })
        .expect("open"),
    );
    let _ = receive_publications(&client, 3);

    let val_pos = position_of(clean_src, "val it", 0);
    send_request(
        &client,
        RequestId::from(1331_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(main_uri),
            range: lsp_types::Range::new(val_pos, val_pos),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::REFACTOR_REWRITE]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("codeAction"),
    );
    let resp2 = receive_response(&client);
    let actions: Vec<CodeActionOrCommand> =
        serde_json::from_value(resp2.response_result.expect("ok")).expect("actions");
    assert!(
        actions.iter().any(|a| matches!(
            a,
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Add explicit type ': Item'"
        )),
        "expected bare ': Item' when same-package Item shadows wildcard other.*, got: {actions:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
    let _ = std::fs::remove_dir_all(&tmp_dir);
}
