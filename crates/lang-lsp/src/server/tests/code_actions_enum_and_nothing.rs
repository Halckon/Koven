use super::*;
use lsp_types::{
    CodeActionClientCapabilities, CodeActionContext, CodeActionKind, CodeActionLiteralSupport,
    CodeActionOrCommand, CodeActionParams, CodeActionResponse, CompletionParams,
    CompletionResponse, GotoDefinitionResponse, Hover, HoverContents, HoverParams, InlayHint,
    InlayHintParams, Range, TextDocumentClientCapabilities, TextDocumentPositionParams,
    request::{CodeActionRequest, Completion, GotoTypeDefinition, HoverRequest, InlayHintRequest},
};

fn code_action_literal_caps() -> lsp_types::ClientCapabilities {
    lsp_types::ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
            code_action: Some(CodeActionClientCapabilities {
                code_action_literal_support: Some(CodeActionLiteralSupport {
                    code_action_kind: Default::default(),
                }),
                ..CodeActionClientCapabilities::default()
            }),
            ..TextDocumentClientCapabilities::default()
        }),
        ..lsp_types::ClientCapabilities::default()
    }
}

#[test]
fn code_actions_auto_imports_enum_class_for_value_reference() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let model_uri: lsp_types::Uri = "file:///enum_imp/model/color.ko".parse().expect("uri");
    let app_uri: lsp_types::Uri = "file:///enum_imp/app/main.ko".parse().expect("uri");

    let model_src = "package model\n\npublic enum class Color {\n    Red,\n    Blue\n}\n";
    let app_src = "\
package app

fun useMissing(): Int {
    val c = Color.Red
    return 0
}
";
    initialize_with_capabilities_and_options(
        &client,
        code_action_literal_caps(),
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "model/color.ko", "uri": model_uri.as_str(), "text": model_src},
                {"root": "src", "logicalPath": "app/main.ko", "uri": app_uri.as_str(), "text": app_src}
            ]
        }}})),
    );
    let _ = receive_diagnostics(&client);
    let _ = receive_diagnostics(&client);

    let missing_pos = position_of(app_src, "Color.Red", 0);
    send_request(
        &client,
        RequestId::from(801_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(app_uri.clone()),
            range: Range::new(missing_pos, missing_pos),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::QUICKFIX]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("enum import ca"),
    );
    let import_actions: CodeActionResponse =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    assert!(
        import_actions.iter().any(|item| matches!(
            item,
            CodeActionOrCommand::CodeAction(action) if action.title == "Import model.Color"
        )),
        "expected `Import model.Color` QuickFix for EnumClass value reference, got {import_actions:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn code_actions_formats_enum_case_type_and_skips_nothing_annotation() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let model_uri: lsp_types::Uri = "file:///enum_ref/model/color.ko".parse().expect("uri");
    let app_uri: lsp_types::Uri = "file:///enum_ref/app/main.ko".parse().expect("uri");

    let model_src = "package model\n\npublic enum class Color {\n    Red,\n    Blue\n}\n";
    let app_src = "\
package app

import model.Color as Palette

fun useImported(): Int {
    val c = Palette.Red
    return 0
}

fun diverging(): Int {
    val dead = return 0
    return 1
}
";
    initialize_with_capabilities_and_options(
        &client,
        code_action_literal_caps(),
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "model/color.ko", "uri": model_uri.as_str(), "text": model_src},
                {"root": "src", "logicalPath": "app/main.ko", "uri": app_uri.as_str(), "text": app_src}
            ]
        }}})),
    );
    let d1 = receive_diagnostics(&client);
    let d2 = receive_diagnostics(&client);
    assert!(d1.diagnostics.is_empty(), "d1: {:?}", d1.diagnostics);
    assert!(d2.diagnostics.is_empty(), "d2: {:?}", d2.diagnostics);

    // 1. Explicit type annotation Refactor on `val c = Palette.Pair(1)` (`EnumCase` -> `Palette`).
    let enum_val_pos = position_of(app_src, "val c = Palette.Red", 0);
    send_request(
        &client,
        RequestId::from(802_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(app_uri.clone()),
            range: Range::new(enum_val_pos, enum_val_pos),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::REFACTOR_REWRITE]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("enum refactor ca"),
    );
    let enum_refactors: CodeActionResponse =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    assert!(
        enum_refactors.iter().any(|item| matches!(
            item,
            CodeActionOrCommand::CodeAction(action) if action.title == "Add explicit type ': Palette'"
        )),
        "expected `Add explicit type ': Palette'` for EnumCase binding, got {enum_refactors:?}"
    );

    // 2. Explicit type annotation Refactor must NOT suggest `: Nothing` on `val dead = return 0`.
    let dead_pos = position_of(app_src, "val dead = return 0", 0);
    send_request(
        &client,
        RequestId::from(803_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(app_uri.clone()),
            range: Range::new(dead_pos, dead_pos),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::REFACTOR_REWRITE]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("dead refactor ca"),
    );
    let dead_refactors: CodeActionResponse =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    assert!(
        dead_refactors.is_empty(),
        "must not offer `: Nothing` type annotation refactor, got {dead_refactors:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn completion_suggests_instance_members_for_enum_case_receiver() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let comp_uri: lsp_types::Uri = "file:///enum_comp/comp.ko".parse().expect("uri");

    let comp_src = "\
enum class Color {
    Red,
    Blue;

    fun label(): String = \"color\"
}

fun test(): Int {
    val c = Color.Red
    val text = c.
    return 0
}
";
    initialize_with_capabilities_and_options(
        &client,
        code_action_literal_caps(),
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "comp.ko", "uri": comp_uri.as_str(), "text": comp_src}
            ]
        }}})),
    );
    let _ = receive_diagnostics(&client);

    let dot_pos = position_of(comp_src, "c.", 0);
    let after_dot = Position::new(dot_pos.line, dot_pos.character + 2);
    send_request(
        &client,
        RequestId::from(804_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(comp_uri.clone()),
                position: after_dot,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("completion"),
    );
    let comp_resp: Option<CompletionResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let labels: Vec<String> = match comp_resp {
        Some(CompletionResponse::Array(items)) => items.into_iter().map(|i| i.label).collect(),
        Some(CompletionResponse::List(list)) => list.items.into_iter().map(|i| i.label).collect(),
        None => Vec::new(),
    };
    assert!(
        labels.iter().any(|l| l == "label"),
        "expected `label` member completion on `EnumCase` receiver `c.`, got {labels:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn inlay_hints_skip_nothing_binding_and_keep_ordinary_types() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let valid_uri: lsp_types::Uri = "file:///enum_inlay/valid.ko".parse().expect("uri");

    let valid_src = "\
enum class Palette {
    Gold,
    Silver;

    fun label(): String = \"palette\"
}

fun check(): Int {
    val p = Palette.Gold
    val text = p.label()
    val dead = return 0
    return 1
}
";
    initialize_with_capabilities_and_options(
        &client,
        code_action_literal_caps(),
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "valid.ko", "uri": valid_uri.as_str(), "text": valid_src}
            ]
        }}})),
    );
    let diag = receive_diagnostics(&client);
    assert!(
        diag.diagnostics.is_empty(),
        "valid_src: {:?}",
        diag.diagnostics
    );

    send_request(
        &client,
        RequestId::from(805_i32),
        InlayHintRequest::METHOD,
        serde_json::to_value(InlayHintParams {
            text_document: TextDocumentIdentifier::new(valid_uri.clone()),
            range: Range::new(Position::new(0, 0), Position::new(20, 0)),
            work_done_progress_params: Default::default(),
        })
        .expect("inlay"),
    );
    let hints: Vec<InlayHint> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let hint_labels: Vec<String> = hints
        .into_iter()
        .map(|h| match h.label {
            lsp_types::InlayHintLabel::String(s) => s,
            lsp_types::InlayHintLabel::LabelParts(parts) => {
                parts.into_iter().map(|p| p.value).collect()
            }
        })
        .collect();
    assert!(
        !hint_labels.iter().any(|l| l.contains("Nothing")),
        "InlayHints must skip `: Nothing` on diverging local binding, got {hint_labels:?}"
    );
    assert!(
        hint_labels.iter().any(|l| l == ": String"),
        "expected `: String` InlayHint on `val text = p.label()`, got {hint_labels:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn type_definition_jumps_through_enum_case_and_hover_formats_destructuring_as_val() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let model_uri: lsp_types::Uri = "file:///typedef_hover/model/color.ko".parse().expect("uri");
    let app_uri: lsp_types::Uri = "file:///typedef_hover/app/main.ko".parse().expect("uri");

    let model_src = "package model\n\npublic enum class Color {\n    Red,\n    Blue\n}\n";
    let app_src = "\
package app

import model.Color

class Pair(public val first: Int, public val second: Int)

fun run(own pair: Pair): Int {
    val chosen = Color.Red
    val (left, right) = pair
    val _ = chosen
    return left + right
}
";
    initialize_with_capabilities_and_options(
        &client,
        code_action_literal_caps(),
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "model/color.ko", "uri": model_uri.as_str(), "text": model_src},
                {"root": "src", "logicalPath": "app/main.ko", "uri": app_uri.as_str(), "text": app_src}
            ]
        }}})),
    );
    let d1 = receive_diagnostics(&client);
    let d2 = receive_diagnostics(&client);
    assert!(d1.diagnostics.is_empty(), "d1: {:?}", d1.diagnostics);
    assert!(d2.diagnostics.is_empty(), "d2: {:?}", d2.diagnostics);

    // 1. Go to Type Definition on `chosen` (`EnumCase` -> `model.Color`).
    let chosen_pos = position_of(app_src, "chosen", 1);
    send_request(
        &client,
        RequestId::from(806_i32),
        GotoTypeDefinition::METHOD,
        serde_json::to_value(lsp_types::GotoDefinitionParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(app_uri.clone()),
                position: chosen_pos,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("typedef"),
    );
    let typedef_resp: Option<GotoDefinitionResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    match typedef_resp {
        Some(GotoDefinitionResponse::Scalar(loc)) => {
            assert_eq!(loc.uri, model_uri);
            assert_eq!(loc.range.start.line, 2);
        }
        other => panic!("expected Scalar typeDefinition to model.Color, got {other:?}"),
    }

    // 2. Hover on destructuring binding `left` should say `val left: Int`, not `symbol left: Int`.
    let left_pos = position_of(app_src, "left", 1);
    send_request(
        &client,
        RequestId::from(807_i32),
        HoverRequest::METHOD,
        serde_json::to_value(HoverParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(app_uri.clone()),
                position: left_pos,
            },
            work_done_progress_params: Default::default(),
        })
        .expect("hover"),
    );
    let hover_resp: Option<Hover> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let hover_text = match hover_resp.expect("hover").contents {
        HoverContents::Markup(m) => m.value,
        other => panic!("unexpected hover contents: {other:?}"),
    };
    assert!(
        hover_text.contains("val left"),
        "expected `val left` in hover, got {hover_text:?}"
    );
    assert!(
        !hover_text.contains("symbol left"),
        "must not render generic `symbol` prefix, got {hover_text:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn signature_help_resolves_enum_case_method_and_payload_constructor() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let sig_uri: lsp_types::Uri = "file:///sig_enum/main.ko".parse().expect("uri");

    let sig_src = "\
enum class Palette {
    Solo,
    Pair(count: Int, tag: String);

    fun format(prefix: String, repeat: Int): String = prefix
}

fun test(): Int {
    val c = Palette.Solo
    val text = c.format(\"ok\", 
    return 0
}
";
    initialize_with_capabilities_and_options(
        &client,
        code_action_literal_caps(),
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "main.ko", "uri": sig_uri.as_str(), "text": sig_src}
            ]
        }}})),
    );
    let _ = receive_diagnostics(&client);

    // 1. Instance method signatureHelp on `EnumCase` receiver `c.format("ok", `.
    let method_anchor = position_of(sig_src, "c.format(\"ok\", ", 0);
    let method_pos = Position::new(method_anchor.line, method_anchor.character + 15);
    send_request(
        &client,
        RequestId::from(808_i32),
        lsp_types::request::SignatureHelpRequest::METHOD,
        serde_json::to_value(lsp_types::SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(sig_uri.clone()),
                position: method_pos,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("method sig"),
    );
    let method_sig: Option<lsp_types::SignatureHelp> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let method_sig = method_sig.expect("signatureHelp for EnumCase receiver method");
    assert_eq!(method_sig.active_parameter, Some(1));
    assert!(
        method_sig.signatures[0]
            .label
            .contains("fun format(prefix: String, repeat: Int): String"),
        "unexpected method signature label: {:?}",
        method_sig.signatures[0].label
    );

    // 2. Enum payload constructor signatureHelp on `Palette.Pair(1, `.
    let sig_src_2 = "\
enum class Palette {
    Solo,
    Pair(count: Int, tag: String);

    fun format(prefix: String, repeat: Int): String = prefix
}

fun test(): Int {
    val p = Palette.Pair(1, 
    return 0
}
";
    send_notification(
        &client,
        lsp_types::notification::DidOpenTextDocument::METHOD,
        serde_json::to_value(lsp_types::DidOpenTextDocumentParams {
            text_document: lsp_types::TextDocumentItem::new(
                sig_uri.clone(),
                "koven".to_owned(),
                1,
                sig_src_2.to_owned(),
            ),
        })
        .expect("didOpen"),
    );
    let _ = receive_diagnostics(&client);

    let ctor_anchor = position_of(sig_src_2, "Palette.Pair(1, ", 0);
    let ctor_pos = Position::new(ctor_anchor.line, ctor_anchor.character + 16);
    send_request(
        &client,
        RequestId::from(809_i32),
        lsp_types::request::SignatureHelpRequest::METHOD,
        serde_json::to_value(lsp_types::SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(sig_uri.clone()),
                position: ctor_pos,
            },
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("ctor sig"),
    );
    let ctor_sig: Option<lsp_types::SignatureHelp> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let ctor_sig = ctor_sig.expect("signatureHelp for EnumCase payload constructor");
    assert_eq!(ctor_sig.active_parameter, Some(1));
    assert_eq!(
        ctor_sig.signatures[0].label,
        "Pair(count: Int, tag: String)"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn code_actions_interface_stub_preserves_nothing_and_document_symbols_include_companion_constants()
{
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let doc_uri: lsp_types::Uri = "file:///stub_symbols/main.ko".parse().expect("uri");

    let doc_src = "\
interface Sink {
    fun fail(): Nothing
}

class Impl : Sink {
    companion {
        const val LIMIT: Int = 7
    }
}
";
    initialize_with_capabilities_and_options(
        &client,
        code_action_literal_caps(),
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "main.ko", "uri": doc_uri.as_str(), "text": doc_src}
            ]
        }}})),
    );
    let _ = receive_diagnostics(&client);

    // 1. Implement missing interface members on `Impl` should emit `: Nothing`, not `: Unit`.
    let impl_pos = position_of(doc_src, "Impl", 0);
    send_request(
        &client,
        RequestId::from(810_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(doc_uri.clone()),
            range: Range::new(impl_pos, impl_pos),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::QUICKFIX]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("stub ca"),
    );
    let stub_actions: CodeActionResponse =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let stub_json = serde_json::to_string(&stub_actions).expect("json");
    assert!(
        stub_json.contains("fun fail(): Nothing"),
        "expected `: Nothing` in generated interface stub, got {stub_json}"
    );

    // 2. DocumentSymbol on valid unit should include companion `const val LIMIT` in `Holder` children.
    let valid_src = "\
class Holder {
    companion {
        const val LIMIT: Int = 7
    }
}
";
    send_notification(
        &client,
        lsp_types::notification::DidOpenTextDocument::METHOD,
        serde_json::to_value(lsp_types::DidOpenTextDocumentParams {
            text_document: lsp_types::TextDocumentItem::new(
                doc_uri.clone(),
                "koven".to_owned(),
                1,
                valid_src.to_owned(),
            ),
        })
        .expect("didOpen"),
    );
    let _ = receive_diagnostics(&client);

    send_request(
        &client,
        RequestId::from(811_i32),
        lsp_types::request::DocumentSymbolRequest::METHOD,
        serde_json::to_value(lsp_types::DocumentSymbolParams {
            text_document: TextDocumentIdentifier::new(doc_uri.clone()),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("docSym"),
    );
    let sym_resp: Option<lsp_types::DocumentSymbolResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let sym_json = serde_json::to_string(&sym_resp).expect("json");
    assert!(
        sym_json.contains("\"LIMIT\""),
        "expected companion constant `LIMIT` in DocumentSymbol response, got {sym_json}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn semantic_tokens_highlight_destructuring_bindings_and_untyped_enum_fields() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let tok_uri: lsp_types::Uri = "file:///sem_tokens/main.ko".parse().expect("uri");

    let tok_src = "\
enum class Flag { On, Off }
class Pair(public val first: Int, public var second: Int)

fun run(own pair: Pair): Int {
    val (left, right) = pair
    val f = Flag.On
    val broken: Int = \"oops\"
    return left + right
}
";
    initialize_with_capabilities_and_options(
        &client,
        code_action_literal_caps(),
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "main.ko", "uri": tok_uri.as_str(), "text": tok_src}
            ]
        }}})),
    );
    let _ = receive_diagnostics(&client);

    send_request(
        &client,
        RequestId::from(812_i32),
        lsp_types::request::SemanticTokensFullRequest::METHOD,
        serde_json::to_value(lsp_types::SemanticTokensParams {
            text_document: TextDocumentIdentifier::new(tok_uri.clone()),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("semTokens"),
    );
    let resp: Option<lsp_types::SemanticTokensResult> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let data = match resp.expect("semantic tokens") {
        lsp_types::SemanticTokensResult::Tokens(t) => t.data,
        lsp_types::SemanticTokensResult::Partial(p) => p.data,
    };
    // Decode `(line, start_col, length, token_type, modifiers)` from delta-encoded tokens.
    let mut decoded = Vec::new();
    let mut cur_line = 0u32;
    let mut cur_col = 0u32;
    for tok in data {
        cur_line += tok.delta_line;
        cur_col = if tok.delta_line == 0 {
            cur_col + tok.delta_start
        } else {
            tok.delta_start
        };
        decoded.push((
            cur_line,
            cur_col,
            tok.length,
            tok.token_type,
            tok.token_modifiers_bitset,
        ));
    }
    let left_decl = position_of(tok_src, "left", 0);
    let left_use = position_of(tok_src, "left", 1);
    let on_decl = position_of(tok_src, "On", 0);
    let first_decl = position_of(tok_src, "first", 0);
    // `left` decl & usage -> TT_VARIABLE (10) with MOD_READONLY (2).
    assert!(
        decoded.iter().any(|&(l, c, len, tt, _)| l == left_decl.line
            && c == left_decl.character
            && len == 4
            && tt == 10),
        "expected TT_VARIABLE token for destructuring decl `left`, got {decoded:?}"
    );
    assert!(
        decoded.iter().any(|&(l, c, len, tt, _)| l == left_use.line
            && c == left_use.character
            && len == 4
            && tt == 10),
        "expected TT_VARIABLE token for destructuring usage `left`, got {decoded:?}"
    );
    // Even with a type error (`val broken: Int = "oops"`), untyped fallback keeps EnumVariant (4) & Field (8).
    assert!(
        decoded.iter().any(|&(l, c, len, tt, _)| l == on_decl.line
            && c == on_decl.character
            && len == 2
            && tt == 4),
        "expected TT_ENUM_MEMBER token for `On` in untyped fallback, got {decoded:?}"
    );
    assert!(
        decoded
            .iter()
            .any(|&(l, c, len, tt, _)| l == first_decl.line
                && c == first_decl.character
                && len == 5
                && tt == 8),
        "expected TT_PROPERTY token for `first` in untyped fallback, got {decoded:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn completion_maps_destructuring_binding_to_variable_and_refines_classifier_kinds() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let comp_uri: lsp_types::Uri = "file:///comp_kinds/main.ko".parse().expect("uri");

    let comp_src = "\
interface Renderable {
    fun draw(): Int
}

enum class Shade {
    Light,
    Dark
}

class Pair(public val first: Int, public val second: Int)

fun run(own pair: Pair): Int {
    val (left, right) = pair
    val x = 0
    return x + left + right
}
";
    initialize_with_capabilities_and_options(
        &client,
        code_action_literal_caps(),
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "main.ko", "uri": comp_uri.as_str(), "text": comp_src}
            ]
        }}})),
    );
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    let cursor = position_of(comp_src, "val x = 0", 0);
    let cursor = Position::new(cursor.line, cursor.character + 8);
    send_request(
        &client,
        RequestId::from(813_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier::new(comp_uri.clone()),
                position: cursor,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("completion"),
    );
    let comp_resp: Option<CompletionResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let items = match comp_resp {
        Some(CompletionResponse::Array(items)) => items,
        Some(CompletionResponse::List(list)) => list.items,
        None => Vec::new(),
    };
    let kind_of = |label: &str| items.iter().find(|i| i.label == label).and_then(|i| i.kind);
    assert_eq!(
        kind_of("left"),
        Some(lsp_types::CompletionItemKind::VARIABLE),
        "expected VARIABLE kind for destructuring binding `left`, got {items:?}"
    );
    assert_eq!(
        kind_of("Renderable"),
        Some(lsp_types::CompletionItemKind::INTERFACE),
        "expected INTERFACE kind for `Renderable`"
    );
    assert_eq!(
        kind_of("Shade"),
        Some(lsp_types::CompletionItemKind::ENUM),
        "expected ENUM kind for `Shade`"
    );
    assert_eq!(
        kind_of("Pair"),
        Some(lsp_types::CompletionItemKind::CLASS),
        "expected CLASS kind for `Pair`"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn inlay_hints_emit_destructuring_types_and_symbols_refine_classifier_kinds() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///inlay_sym_kinds/main.ko".parse().expect("uri");

    let src = "\
interface Renderable {
    fun draw(): Int
}

enum class Shade {
    Light,
    Dark
}

object Registry {
    const val ID: Int = 1
}

class Boxed(public val id: Int)

value class Pair(public val first: Int, public val second: Int)

fun run(own pair: Pair): Int {
    val (first, second) = pair
    return first + second
}
";
    initialize_with_capabilities_and_options(
        &client,
        code_action_literal_caps(),
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": src}
            ]
        }}})),
    );
    let diag = receive_diagnostics(&client);
    assert!(diag.diagnostics.is_empty(), "diag: {:?}", diag.diagnostics);

    // 1. InlayHints should include `: Int` for destructuring bindings `first` and `second`.
    send_request(
        &client,
        RequestId::from(814_i32),
        InlayHintRequest::METHOD,
        serde_json::to_value(InlayHintParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            range: Range::new(Position::new(0, 0), Position::new(30, 0)),
            work_done_progress_params: Default::default(),
        })
        .expect("inlay"),
    );
    let hints: Vec<InlayHint> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let int_hints = hints
        .iter()
        .filter(|h| matches!(&h.label, lsp_types::InlayHintLabel::String(s) if s == ": Int"))
        .count();
    assert_eq!(
        int_hints, 2,
        "expected 2 `: Int` InlayHints for `first` and `second`, got {hints:?}"
    );

    // 2. DocumentSymbol should emit INTERFACE, ENUM, OBJECT, and CLASS.
    send_request(
        &client,
        RequestId::from(815_i32),
        lsp_types::request::DocumentSymbolRequest::METHOD,
        serde_json::to_value(lsp_types::DocumentSymbolParams {
            text_document: TextDocumentIdentifier::new(uri.clone()),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("docSym"),
    );
    let sym_resp: Option<lsp_types::DocumentSymbolResponse> =
        serde_json::from_value(receive_response(&client).response_result.expect("ok"))
            .expect("resp");
    let kind_of = |name: &str| match sym_resp.as_ref().expect("doc symbols") {
        lsp_types::DocumentSymbolResponse::Nested(s) => {
            s.iter().find(|i| i.name == name).map(|i| i.kind)
        }
        lsp_types::DocumentSymbolResponse::Flat(s) => {
            s.iter().find(|i| i.name == name).map(|i| i.kind)
        }
    };
    assert_eq!(
        kind_of("Renderable"),
        Some(lsp_types::SymbolKind::INTERFACE)
    );
    assert_eq!(kind_of("Shade"), Some(lsp_types::SymbolKind::ENUM));
    assert_eq!(kind_of("Registry"), Some(lsp_types::SymbolKind::OBJECT));
    assert_eq!(kind_of("Boxed"), Some(lsp_types::SymbolKind::CLASS));

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
