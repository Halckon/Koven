//! SPEC-0392 §783+ 端到端 LSP 回归测试。

use super::*;
use lsp_types::{
    SemanticTokensParams, SemanticTokensResult, TextDocumentIdentifier,
    request::SemanticTokensFullRequest,
};

fn decode_semantic_tokens(tokens: &[lsp_types::SemanticToken]) -> Vec<(u32, u32, u32, u32, u32)> {
    let mut line = 0u32;
    let mut col = 0u32;
    let mut out = Vec::with_capacity(tokens.len());
    for tok in tokens {
        if tok.delta_line > 0 {
            line += tok.delta_line;
            col = tok.delta_start;
        } else {
            col += tok.delta_start;
        }
        out.push((
            line,
            col,
            tok.length,
            tok.token_type,
            tok.token_modifiers_bitset,
        ));
    }
    out
}

#[test]
fn semantic_tokens_marks_builtin_display_import_alias_as_declaration() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///workspace/app/display_alias.ko"
        .parse()
        .expect("uri");
    let source = concat!(
        "package app\n",
        "import koven.core.Display as D\n",
        "class Item : D {\n",
        "    public override fun toString(): String = \"item\"\n",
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

    send_request(
        &client,
        RequestId::from(10_i32),
        SemanticTokensFullRequest::METHOD,
        serde_json::to_value(SemanticTokensParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("semanticTokens params"),
    );
    let response = receive_response(&client);
    let result: Option<SemanticTokensResult> =
        serde_json::from_value(response.response_result.expect("semanticTokens result"))
            .expect("typed semanticTokens");
    let SemanticTokensResult::Tokens(tokens) = result.expect("tokens") else {
        panic!("expected full tokens");
    };
    let decoded = decode_semantic_tokens(&tokens.data);

    let display_pos = position_of(source, "Display", 0);
    let alias_pos = position_of(source, "D", 1); // `D` after `as `

    let display_tok = decoded
        .iter()
        .find(|&&(l, c, _, _, _)| l == display_pos.line && c == display_pos.character)
        .copied()
        .expect("Display token");
    let alias_tok = decoded
        .iter()
        .find(|&&(l, c, _, _, _)| l == alias_pos.line && c == alias_pos.character)
        .copied()
        .expect("alias D token");

    const TT_INTERFACE: u32 = 2;
    const MOD_DECLARATION: u32 = 1 << 0;
    const MOD_DEFAULT_LIBRARY: u32 = 1 << 4;

    assert_eq!(display_tok.3, TT_INTERFACE);
    assert_ne!(display_tok.4 & MOD_DEFAULT_LIBRARY, 0);
    assert_eq!(display_tok.4 & MOD_DECLARATION, 0);

    assert_eq!(alias_tok.3, TT_INTERFACE);
    assert_ne!(
        alias_tok.4 & MOD_DEFAULT_LIBRARY,
        0,
        "alias D of Display should retain DEFAULT_LIBRARY"
    );
    assert_ne!(
        alias_tok.4 & MOD_DECLARATION,
        0,
        "alias D in `import Display as D` must carry DECLARATION modifier"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

fn code_action_capabilities() -> lsp_types::ClientCapabilities {
    lsp_types::ClientCapabilities {
        text_document: Some(lsp_types::TextDocumentClientCapabilities {
            code_action: Some(lsp_types::CodeActionClientCapabilities {
                code_action_literal_support: Some(lsp_types::CodeActionLiteralSupport {
                    code_action_kind: lsp_types::CodeActionKindLiteralSupport {
                        value_set: vec![
                            lsp_types::CodeActionKind::QUICKFIX.as_str().to_owned(),
                            lsp_types::CodeActionKind::REFACTOR_REWRITE
                                .as_str()
                                .to_owned(),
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

fn request_code_actions(
    client: &Connection,
    id: RequestId,
    uri: &lsp_types::Uri,
    range: lsp_types::Range,
) -> Vec<lsp_types::CodeAction> {
    send_request(
        client,
        id.clone(),
        lsp_types::request::CodeActionRequest::METHOD,
        serde_json::to_value(lsp_types::CodeActionParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            range,
            context: lsp_types::CodeActionContext::default(),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("codeAction params"),
    );
    let response = receive_response(client);
    assert_eq!(response.id, id);
    let resp: Option<lsp_types::CodeActionResponse> =
        serde_json::from_value(response.response_result.expect("codeAction result"))
            .expect("typed codeAction response");
    resp.unwrap_or_default()
        .into_iter()
        .filter_map(|item| match item {
            lsp_types::CodeActionOrCommand::CodeAction(ca) => Some(ca),
            lsp_types::CodeActionOrCommand::Command(_) => None,
        })
        .collect()
}

#[test]
fn add_explicit_type_refactor_triggers_when_cursor_is_on_visibility_modifier() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    initialize_with_capabilities_and_options(&client, code_action_capabilities(), None);

    let uri: lsp_types::Uri = "file:///workspace/app/modified_bindings.ko"
        .parse()
        .expect("uri");
    let source = concat!(
        "package app\n",
        "public val answer = 42\n",
        "private const val LIMIT = 10\n",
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

    // 1. Cursor on `public` in `public val answer = 42`.
    let pub_pos = position_of(source, "public", 0);
    let actions_val = request_code_actions(
        &client,
        RequestId::from(20_i32),
        &uri,
        lsp_types::Range::new(pub_pos, pub_pos),
    );
    let val_action = actions_val
        .iter()
        .find(|a| a.title == "Add explicit type ': Int'")
        .unwrap_or_else(|| {
            panic!("expected Add explicit type refactor on `public` modifier, got {actions_val:?}")
        });
    let val_changes = val_action
        .edit
        .as_ref()
        .and_then(|e| e.changes.as_ref())
        .and_then(|c| c.get(&uri))
        .expect("val edit");
    let answer_start = position_of(source, "answer", 0);
    assert_eq!(
        val_changes[0].range.start,
        Position::new(
            answer_start.line,
            answer_start.character + "answer".len() as u32
        )
    );
    assert_eq!(val_changes[0].new_text, ": Int");

    // 2. Cursor on `private` in `private const val LIMIT = 10`.
    let priv_pos = position_of(source, "private", 0);
    let actions_const = request_code_actions(
        &client,
        RequestId::from(21_i32),
        &uri,
        lsp_types::Range::new(priv_pos, priv_pos),
    );
    let const_action = actions_const
        .iter()
        .find(|a| a.title == "Add explicit type ': Int'")
        .unwrap_or_else(|| {
            panic!(
                "expected Add explicit type refactor on `private` modifier, got {actions_const:?}"
            )
        });
    let const_changes = const_action
        .edit
        .as_ref()
        .and_then(|e| e.changes.as_ref())
        .and_then(|c| c.get(&uri))
        .expect("const edit");
    let limit_start = position_of(source, "LIMIT", 0);
    assert_eq!(
        const_changes[0].range.start,
        Position::new(
            limit_start.line,
            limit_start.character + "LIMIT".len() as u32
        )
    );
    assert_eq!(const_changes[0].new_text, ": Int");

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

#[test]
fn remove_unused_import_deletes_leading_indentation_without_shifting_next_line() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));

    let lib_uri: lsp_types::Uri = "file:///workspace/lib/unused_mod.ko"
        .parse()
        .expect("lib uri");
    let app_uri: lsp_types::Uri = "file:///workspace/app/main.ko".parse().expect("app uri");
    let lib_src = "package lib\npublic fun unusedHelper(): Int = 1\n";
    let app_src = concat!(
        "package app\n",
        "    import lib.unusedHelper\n",
        "public fun main(): Int = 42\n",
    );

    initialize_with_capabilities_and_options(
        &client,
        code_action_capabilities(),
        Some(serde_json::json!({
            "koven": {
                "sourceSet": {
                    "schema": "koven.lsp.source-set",
                    "version": 1,
                    "roots": ["src"],
                    "sources": [
                        { "root": "src", "logicalPath": "lib/unused_mod.ko", "uri": lib_uri, "text": lib_src },
                        { "root": "src", "logicalPath": "app/main.ko", "uri": app_uri, "text": app_src }
                    ]
                }
            }
        })),
    );
    let _ = receive_publications(&client, 2);

    let imp_pos = position_of(app_src, "import lib.unusedHelper", 0);
    let actions = request_code_actions(
        &client,
        RequestId::from(30_i32),
        &app_uri,
        lsp_types::Range::new(imp_pos, imp_pos),
    );
    let remove_action = actions
        .iter()
        .find(|a| a.title == "Remove unused import")
        .unwrap_or_else(|| panic!("expected Remove unused import action, got {actions:?}"));
    let edits = remove_action
        .edit
        .as_ref()
        .and_then(|e| e.changes.as_ref())
        .and_then(|c| c.get(&app_uri))
        .expect("remove import edit");
    assert_eq!(edits.len(), 1);
    assert_eq!(
        edits[0].range,
        lsp_types::Range::new(Position::new(1, 0), Position::new(2, 0)),
        "deleting indented unused import must start at column 0 so the next line is not shifted"
    );
    assert_eq!(edits[0].new_text, "");

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

#[test]
fn signature_help_uses_named_arguments_after_cursor_to_select_overload() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///workspace/app/sig_named_after_cursor.ko"
        .parse()
        .expect("uri");
    let source = concat!(
        "package app\n",
        "fun pick(first: Int, other: Int): Int = first + other\n",
        "fun pick(first: Int, tail: Int): Int = first * tail\n",
        "fun demo(): Int = pick(, tail = 2)\n",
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

    // Cursor right after `(` in `pick(|, tail = 2)` while user retypes the first argument
    // and `tail = 2` appears after the cursor.
    let call_arg_pos = position_of(source, ", tail = 2", 0);
    send_request(
        &client,
        RequestId::from(40_i32),
        lsp_types::request::SignatureHelpRequest::METHOD,
        serde_json::to_value(lsp_types::SignatureHelpParams {
            text_document_position_params: lsp_types::TextDocumentPositionParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                position: call_arg_pos,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("signatureHelp params"),
    );
    let response = receive_response(&client);
    assert_eq!(response.id, RequestId::from(40_i32));
    let help: lsp_types::SignatureHelp =
        serde_json::from_value(response.response_result.expect("signatureHelp result"))
            .expect("typed signatureHelp");
    assert_eq!(help.signatures.len(), 2);
    let active_sig = help.active_signature.expect("active signature") as usize;
    assert!(
        help.signatures[active_sig].label.contains("tail: Int"),
        "expected overload with `tail: Int` to be active when cursor is at `pick(|, tail = 2)`, got {:?}",
        help
    );
    assert_eq!(help.active_parameter, Some(0));

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

#[test]
fn dot_completion_on_object_includes_accessible_const_val_members() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));

    let lib_uri: lsp_types::Uri = "file:///workspace/lib/config.ko".parse().expect("lib uri");
    let app_uri: lsp_types::Uri = "file:///workspace/app/use_config.ko"
        .parse()
        .expect("app uri");
    let lib_src = concat!(
        "package lib\n",
        "public object Config {\n",
        "    public const val MAX_RETRIES: Int = 3\n",
        "    private const val SECRET_KEY: Int = 9\n",
        "    public fun version(): Int = 1\n",
        "}\n",
    );
    let app_src = concat!(
        "package app\n",
        "import lib.Config\n",
        "fun demo(): Int {\n",
        "    val x = Config.\n",
        "    return 0\n",
        "}\n",
    );

    initialize_with_capabilities_and_options(
        &client,
        lsp_types::ClientCapabilities::default(),
        Some(serde_json::json!({
            "koven": {
                "sourceSet": {
                    "schema": "koven.lsp.source-set",
                    "version": 1,
                    "roots": ["src"],
                    "sources": [
                        { "root": "src", "logicalPath": "lib/config.ko", "uri": lib_uri, "text": lib_src },
                        { "root": "src", "logicalPath": "app/use_config.ko", "uri": app_uri, "text": app_src }
                    ]
                }
            }
        })),
    );
    let _ = receive_publications(&client, 2);

    let dot_pos = position_of(app_src, "Config.", 0);
    let pos = Position::new(dot_pos.line, dot_pos.character + "Config.".len() as u32);
    send_request(
        &client,
        RequestId::from(41_i32),
        lsp_types::request::Completion::METHOD,
        serde_json::to_value(lsp_types::CompletionParams {
            text_document_position: lsp_types::TextDocumentPositionParams {
                text_document: TextDocumentIdentifier {
                    uri: app_uri.clone(),
                },
                position: pos,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("completion params"),
    );
    let response = receive_response(&client);
    assert_eq!(response.id, RequestId::from(41_i32));
    let list: Option<lsp_types::CompletionResponse> =
        serde_json::from_value(response.response_result.expect("completion result"))
            .expect("typed completion");
    let items = match list.expect("completion response") {
        lsp_types::CompletionResponse::Array(items) => items,
        lsp_types::CompletionResponse::List(list) => list.items,
    };
    let max_item = items
        .iter()
        .find(|i| i.label == "MAX_RETRIES")
        .unwrap_or_else(|| panic!("expected MAX_RETRIES on `Config.`, got {items:?}"));
    assert_eq!(max_item.kind, Some(lsp_types::CompletionItemKind::CONSTANT));
    assert_eq!(max_item.detail.as_deref(), Some("Int"));
    assert!(
        !items.iter().any(|i| i.label == "SECRET_KEY"),
        "private const val SECRET_KEY must not be exposed outside Config"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

#[test]
fn auto_import_skips_enum_class_in_bare_value_position_but_offers_for_member_access() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));

    let lib_uri: lsp_types::Uri = "file:///workspace/lib/palette.ko".parse().expect("lib uri");
    let app_uri: lsp_types::Uri = "file:///workspace/app/use_palette.ko"
        .parse()
        .expect("app uri");
    let lib_src = concat!(
        "package lib\n",
        "public enum class Palette {\n",
        "    Red,\n",
        "    Green,\n",
        "}\n",
    );
    let app_src = concat!(
        "package app\n",
        "fun bare() {\n",
        "    val a = Palette\n",
        "}\n",
        "fun qualified() {\n",
        "    val b = Palette.Red\n",
        "}\n",
    );

    initialize_with_capabilities_and_options(
        &client,
        code_action_capabilities(),
        Some(serde_json::json!({
            "koven": {
                "sourceSet": {
                    "schema": "koven.lsp.source-set",
                    "version": 1,
                    "roots": ["src"],
                    "sources": [
                        { "root": "src", "logicalPath": "lib/palette.ko", "uri": lib_uri, "text": lib_src },
                        { "root": "src", "logicalPath": "app/use_palette.ko", "uri": app_uri, "text": app_src }
                    ]
                }
            }
        })),
    );
    let _ = receive_publications(&client, 2);

    // 1. Bare value position `val a = Palette` must NOT offer `Import lib.Palette`.
    let bare_pos = position_of(app_src, "Palette", 0);
    let bare_actions = request_code_actions(
        &client,
        RequestId::from(42_i32),
        &app_uri,
        lsp_types::Range::new(bare_pos, bare_pos),
    );
    assert!(
        !bare_actions.iter().any(|a| a.title == "Import lib.Palette"),
        "bare value `val a = Palette` must not suggest importing enum class Palette, got {bare_actions:?}"
    );

    // 2. Member access position `val b = Palette.Red` MUST offer `Import lib.Palette`.
    let member_pos = position_of(app_src, "Palette.Red", 0);
    let member_actions = request_code_actions(
        &client,
        RequestId::from(43_i32),
        &app_uri,
        lsp_types::Range::new(member_pos, member_pos),
    );
    assert!(
        member_actions
            .iter()
            .any(|a| a.title == "Import lib.Palette"),
        "member access `Palette.Red` should suggest `Import lib.Palette`, got {member_actions:?}"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}

#[test]
fn auto_import_skips_class_in_bare_value_position_but_offers_for_constructor_or_member_access() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server));

    let lib_uri: lsp_types::Uri = "file:///workspace/lib/point_cls.ko"
        .parse()
        .expect("lib uri");
    let app_uri: lsp_types::Uri = "file:///workspace/app/use_point_cls.ko"
        .parse()
        .expect("app uri");
    let lib_src = concat!(
        "package lib\n",
        "public class Point(public val x: Int) {\n",
        "    companion object {\n",
        "        public fun origin(): Point = Point(0)\n",
        "    }\n",
        "}\n",
    );
    let app_src = concat!(
        "package app\n",
        "fun bare() {\n",
        "    val a = Point\n",
        "}\n",
        "fun ctor() {\n",
        "    val b = Point(1)\n",
        "}\n",
        "fun member() {\n",
        "    val c = Point.origin()\n",
        "}\n",
    );

    initialize_with_capabilities_and_options(
        &client,
        code_action_capabilities(),
        Some(serde_json::json!({
            "koven": {
                "sourceSet": {
                    "schema": "koven.lsp.source-set",
                    "version": 1,
                    "roots": ["src"],
                    "sources": [
                        { "root": "src", "logicalPath": "lib/point_cls.ko", "uri": lib_uri, "text": lib_src },
                        { "root": "src", "logicalPath": "app/use_point_cls.ko", "uri": app_uri, "text": app_src }
                    ]
                }
            }
        })),
    );
    let _ = receive_publications(&client, 2);

    // 1. Bare value `val a = Point` must NOT offer `Import lib.Point`.
    let bare_pos = position_of(app_src, "Point\n", 0);
    let bare_actions = request_code_actions(
        &client,
        RequestId::from(44_i32),
        &app_uri,
        lsp_types::Range::new(bare_pos, bare_pos),
    );
    assert!(
        !bare_actions.iter().any(|a| a.title == "Import lib.Point"),
        "bare value `val a = Point` must not suggest importing class Point, got {bare_actions:?}"
    );

    // 2. Constructor call `Point(1)` MUST offer `Import lib.Point`.
    let ctor_pos = position_of(app_src, "Point(1)", 0);
    let ctor_actions = request_code_actions(
        &client,
        RequestId::from(45_i32),
        &app_uri,
        lsp_types::Range::new(ctor_pos, ctor_pos),
    );
    assert!(
        ctor_actions.iter().any(|a| a.title == "Import lib.Point"),
        "constructor call `Point(1)` should suggest `Import lib.Point`, got {ctor_actions:?}"
    );

    // 3. Companion member access `Point.origin()` MUST offer `Import lib.Point`.
    let member_pos = position_of(app_src, "Point.origin()", 0);
    let member_actions = request_code_actions(
        &client,
        RequestId::from(46_i32),
        &app_uri,
        lsp_types::Range::new(member_pos, member_pos),
    );
    assert!(
        member_actions.iter().any(|a| a.title == "Import lib.Point"),
        "companion access `Point.origin()` should suggest `Import lib.Point`, got {member_actions:?}"
    );

    shutdown(&client);
    handle.join().expect("server thread").expect("server exit");
}
