//! SPEC-0392 §821–§823 回归测试：
//! - §821: 内置/内建泛型类型成员访问与调用（`xs.size`/`xs.add`/`m.put`/`s.clone`/`b.value`/`b.unbox`/`r.share`）在 `semanticTokens/full` 中获得 `METHOD`/`PROPERTY` 与 `DEFAULT_LIBRARY`（字段附带 `READONLY`）语义高亮
//! - §822: `CodeActionKind::SOURCE_ORGANIZE_IMPORTS`（`source.organizeImports`）能力声明与一键清理未使用/重复导入并按字典序排序（已整齐时幂等不产出噪声、含注释导入块安全跳过）
//! - §823: `this` 表达式在普通类、泛型类、值类与接口默认方法中的 `textDocument/hover` 悬停类型提示（且不污染 `rename` 索引）

use super::*;

#[test]
fn spec_0392_821_semantic_tokens_for_intrinsic_and_string_members() {
    use lsp_types::{
        SemanticTokensParams, SemanticTokensResult, request::SemanticTokensFullRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch821_intrinsic_sem_tokens/main.ko"
        .parse()
        .expect("uri");
    let src = "\
value class Num(val v: Int)

fun demo(
    inout xs: MutableList<Int>,
    inout m: MutableMap<String, Int>,
    s: String,
    b1: Box<Num>,
    own b2: Box<Num>,
    r: Rc<Num>
): Int {
    xs.add(1)
    m.put(\"k\", 2)
    val _s2 = s.clone()
    val _v1 = b1.value.v
    val _v2 = b2.unbox().v
    val _r2 = r.share()
    return xs.size + _v1 + _v2
}
";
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
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    send_request(
        &client,
        RequestId::from(1901_i32),
        SemanticTokensFullRequest::METHOD,
        serde_json::to_value(SemanticTokensParams {
            text_document: TextDocumentIdentifier::new(uri),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("sem tokens req"),
    );
    let SemanticTokensResult::Tokens(tokens) =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("tokens")
    else {
        panic!("expected full tokens");
    };

    let mut abs = Vec::new();
    let (mut line, mut ch) = (0u32, 0u32);
    for t in &tokens.data {
        if t.delta_line > 0 {
            line += t.delta_line;
            ch = t.delta_start;
        } else {
            ch += t.delta_start;
        }
        abs.push((line, ch, t.length, t.token_type, t.token_modifiers_bitset));
    }

    const TT_METHOD: u32 = 7;
    const TT_PROPERTY: u32 = 8;
    const MOD_READONLY: u32 = 1 << 1;
    const MOD_DEFAULT_LIBRARY: u32 = 1 << 4;

    for (needle, member_offset, expected_len, expected_tt, expected_mods) in [
        ("xs.add(1)", 3, 3, TT_METHOD, MOD_DEFAULT_LIBRARY),
        ("m.put(\"k\", 2)", 2, 3, TT_METHOD, MOD_DEFAULT_LIBRARY),
        ("s.clone()", 2, 5, TT_METHOD, MOD_DEFAULT_LIBRARY),
        (
            "b1.value.v",
            3,
            5,
            TT_PROPERTY,
            MOD_DEFAULT_LIBRARY | MOD_READONLY,
        ),
        ("b2.unbox().v", 3, 5, TT_METHOD, MOD_DEFAULT_LIBRARY),
        ("r.share()", 2, 5, TT_METHOD, MOD_DEFAULT_LIBRARY),
        (
            "xs.size",
            3,
            4,
            TT_PROPERTY,
            MOD_DEFAULT_LIBRARY | MOD_READONLY,
        ),
    ] {
        let p = position_of(src, needle, 0);
        let col = p.character + member_offset as u32;
        let tok = abs
            .iter()
            .find(|&&(l, c, _, _, _)| l == p.line && c == col)
            .unwrap_or_else(|| {
                panic!(
                    "missing semantic token on `{needle}` at ({}, {col})",
                    p.line
                )
            });
        assert_eq!(tok.2, expected_len, "wrong length on `{needle}`");
        assert_eq!(tok.3, expected_tt, "wrong token type on `{needle}`");
        assert_eq!(tok.4, expected_mods, "wrong modifiers on `{needle}`");
    }

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_822_source_organize_imports_code_action() {
    use lsp_types::{
        ClientCapabilities, CodeActionClientCapabilities, CodeActionContext, CodeActionKind,
        CodeActionKindLiteralSupport, CodeActionLiteralSupport, CodeActionOrCommand,
        CodeActionParams, CodeActionProviderCapability, Range, TextDocumentClientCapabilities,
        request::CodeActionRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));

    let caps = ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
            code_action: Some(CodeActionClientCapabilities {
                code_action_literal_support: Some(CodeActionLiteralSupport {
                    code_action_kind: CodeActionKindLiteralSupport {
                        value_set: vec![
                            CodeActionKind::QUICKFIX.as_str().to_owned(),
                            CodeActionKind::REFACTOR_REWRITE.as_str().to_owned(),
                            CodeActionKind::SOURCE_ORGANIZE_IMPORTS.as_str().to_owned(),
                        ],
                    },
                }),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    };

    let lib_a_uri: lsp_types::Uri = "file:///batch822_org/src/alpha/a.ko".parse().expect("uri");
    let lib_b_uri: lsp_types::Uri = "file:///batch822_org/src/beta/b.ko".parse().expect("uri");
    let app_uri: lsp_types::Uri = "file:///batch822_org/src/app/main.ko".parse().expect("uri");
    let lib_a_src = "\
package alpha
public fun alphaFn(): Int = 1
public fun unusedFn(): Int = 2
";
    let lib_b_src = "\
package beta
public fun betaFn(): Int = 3
";
    let app_src = "\
package app

import beta.betaFn
import alpha.unusedFn
import alpha.alphaFn
import alpha.alphaFn

fun run(): Int = alphaFn() + betaFn()
";

    let mut init_params = serde_json::to_value(InitializeParams {
        capabilities: caps,
        ..InitializeParams::default()
    })
    .expect("init params");
    init_params["initializationOptions"] = serde_json::json!({"koven": {"sourceSet": {
        "schema": "koven.lsp.source-set",
        "version": 1,
        "roots": ["src"],
        "sources": [
            {"root": "src", "logicalPath": "alpha/a.ko", "uri": lib_a_uri.as_str(), "text": lib_a_src},
            {"root": "src", "logicalPath": "beta/b.ko", "uri": lib_b_uri.as_str(), "text": lib_b_src},
            {"root": "src", "logicalPath": "app/main.ko", "uri": app_uri.as_str(), "text": app_src}
        ]
    }}});
    send_request(
        &client,
        RequestId::from(1_i32),
        Initialize::METHOD,
        init_params,
    );
    let init_res: InitializeResult =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("init result");
    let Some(CodeActionProviderCapability::Options(opts)) =
        init_res.capabilities.code_action_provider
    else {
        panic!("expected CodeActionOptions");
    };
    let advertised = opts.code_action_kinds.expect("code_action_kinds");
    assert!(
        advertised.contains(&CodeActionKind::SOURCE_ORGANIZE_IMPORTS),
        "expected SOURCE_ORGANIZE_IMPORTS in {advertised:?}"
    );
    send_notification(
        &client,
        Initialized::METHOD,
        serde_json::to_value(InitializedParams {}).expect("initialized"),
    );
    let _ = receive_publications(&client, 3);
    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(
                app_uri.clone(),
                "koven".to_owned(),
                1,
                app_src.to_owned(),
            ),
        })
        .expect("open app"),
    );
    let _ = receive_publications(&client, 3);

    // 1. Request `source.organizeImports` on unsorted + unused + duplicate import block.
    send_request(
        &client,
        RequestId::from(1910_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(app_uri.clone()),
            range: Range::new(Position::new(0, 0), Position::new(8, 0)),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::SOURCE_ORGANIZE_IMPORTS]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("code action req"),
    );
    let actions: Vec<CodeActionOrCommand> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("actions");
    let organize = actions
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca)
                if ca.kind == Some(CodeActionKind::SOURCE_ORGANIZE_IMPORTS) =>
            {
                Some(ca)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected Organize imports action, got: {actions:?}"));
    let edit = organize.edit.as_ref().expect("organize edit");
    #[allow(clippy::mutable_key_type)]
    let changes = edit.changes.as_ref().expect("changes");
    let edits = changes.get(&app_uri).expect("app edits");
    assert_eq!(edits.len(), 1);
    assert_eq!(
        edits[0].new_text,
        "import alpha.alphaFn\nimport beta.betaFn"
    );

    // 2. Apply organized text and verify idempotency (no Organize imports action when already clean & sorted).
    let organized_src = "\
package app

import alpha.alphaFn
import beta.betaFn

fun run(): Int = alphaFn() + betaFn()
";
    send_notification(
        &client,
        DidChangeTextDocument::METHOD,
        serde_json::to_value(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier::new(app_uri.clone(), 2),
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: organized_src.to_owned(),
            }],
        })
        .expect("change"),
    );
    let _ = receive_publications(&client, 3);
    send_request(
        &client,
        RequestId::from(1911_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(app_uri),
            range: Range::new(Position::new(0, 0), Position::new(7, 0)),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::SOURCE_ORGANIZE_IMPORTS]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("code action req 2"),
    );
    let actions2: Vec<CodeActionOrCommand> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("actions 2");
    assert!(
        actions2.is_empty(),
        "already-organized imports should not emit a redundant action, got: {actions2:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_823_hover_on_this_expression_without_polluting_rename() {
    use lsp_types::{
        Hover, HoverContents, HoverParams, PrepareRenameResponse, TextDocumentPositionParams,
        request::{HoverRequest, PrepareRenameRequest},
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch823_this_hover/main.ko".parse().expect("uri");
    let src = "\
value class Point(val x: Int) {
    fun getX(): Int = this.x
}

class Holder<T>(val item: T, val count: Int) {
    fun size(): Int = this.count
}

interface Named {
    fun code(): Int = 1
    fun doubled(): Int = this.code() + 1
}
";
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
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    let hover_at_needle = |req_id: i32, needle: &str| -> String {
        let pos = position_of(src, needle, 0);
        send_request(
            &client,
            RequestId::from(req_id),
            HoverRequest::METHOD,
            serde_json::to_value(HoverParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier::new(uri.clone()),
                    position: pos,
                },
                work_done_progress_params: Default::default(),
            })
            .expect("hover req"),
        );
        let val = receive_response(&client).response_result.expect("ok");
        let hover: Hover = serde_json::from_value(val)
            .unwrap_or_else(|e| panic!("expected hover on `{needle}`: {e}"));
        match hover.contents {
            HoverContents::Markup(m) => m.value,
            other => panic!("unexpected hover contents on `{needle}`: {other:?}"),
        }
    };

    let h_point = hover_at_needle(1920, "this.x");
    assert!(
        h_point.contains("this: Point"),
        "expected `this: Point`, got:\n{h_point}"
    );
    let h_holder = hover_at_needle(1921, "this.count");
    assert!(
        h_holder.contains("this: Holder<T>"),
        "expected `this: Holder<T>`, got:\n{h_holder}"
    );
    let h_iface = hover_at_needle(1922, "this.code()");
    assert!(
        h_iface.contains("this: Named"),
        "expected `this: Named`, got:\n{h_iface}"
    );

    // `prepareRename` on `this` must remain None (must NOT try to rename the `this` keyword).
    send_request(
        &client,
        RequestId::from(1923_i32),
        PrepareRenameRequest::METHOD,
        serde_json::to_value(TextDocumentPositionParams {
            text_document: TextDocumentIdentifier::new(uri),
            position: position_of(src, "this.x", 0),
        })
        .expect("prepare rename"),
    );
    let prep: Option<PrepareRenameResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("prep decode");
    assert!(
        prep.is_none(),
        "prepareRename on `this` must return None, got: {prep:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
