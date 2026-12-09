use super::*;
use lsp_types::{
    CodeActionContext, CodeActionKind, CodeActionOrCommand, CodeActionParams, CodeActionResponse,
    CompletionParams, CompletionResponse, DocumentSymbolParams, DocumentSymbolResponse, Range,
    SignatureHelp, SignatureHelpParams, TextDocumentPositionParams, WorkspaceSymbolParams,
    WorkspaceSymbolResponse,
    request::{
        CodeActionRequest, Completion, DocumentSymbolRequest, SignatureHelpRequest,
        WorkspaceSymbolRequest,
    },
};

fn quickfix_caps() -> lsp_types::ClientCapabilities {
    lsp_types::ClientCapabilities {
        text_document: Some(lsp_types::TextDocumentClientCapabilities {
            code_action: Some(lsp_types::CodeActionClientCapabilities {
                code_action_literal_support: Some(lsp_types::CodeActionLiteralSupport {
                    code_action_kind: lsp_types::CodeActionKindLiteralSupport {
                        value_set: vec![CodeActionKind::QUICKFIX.as_str().to_owned()],
                    },
                }),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// P2 #1: `CallableSignatureKey` must distinguish generic type parameter arity (`fun f(x: Int)` vs
/// `fun <T> f(x: Int)`) and same-named nominal types from different packages (`p1.Token` vs `p2.Token`)
/// in both signatureHelp merging and L0101 QuickFix stub generation.
#[test]
fn p2_1_signature_key_distinguishes_generic_arity_and_cross_package_same_named_types() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let p1_uri: lsp_types::Uri = "file:///pr754_p2_1/p1/token.ko".parse().expect("uri");
    let p2_uri: lsp_types::Uri = "file:///pr754_p2_1/p2/token.ko".parse().expect("uri");
    let app_uri: lsp_types::Uri = "file:///pr754_p2_1/app/main.ko".parse().expect("uri");

    let p1_src = "\
package p1
public class Token(public val id: Int)
";
    let p2_src = "\
package p2
public class Token(public val label: String)
";
    let app_src = "\
package app

import p1.Token as T1
import p2.Token as T2

public interface Ops {
    public fun f(x: Int): Int = x
    public fun <T> f(x: Int): Int = x
    public fun handle(t: T1): Int
    public fun handle(t: T2): Int
}

public class Impl() : Ops {
    public override fun f(x: Int): Int = x + 1
    public override fun handle(t: T1): Int = t.id
}

fun caller(o: Impl): Int = o.f(1)
";
    initialize_with_capabilities_and_options(
        &client,
        quickfix_caps(),
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "p1/token.ko", "uri": p1_uri.as_str(), "text": p1_src},
                {"root": "src", "logicalPath": "p2/token.ko", "uri": p2_uri.as_str(), "text": p2_src},
                {"root": "src", "logicalPath": "app/main.ko", "uri": app_uri.as_str(), "text": app_src}
            ]
        }}})),
    );
    let _ = receive_publications(&client, 3);

    // 1. Complete call `o.f(1)` signatureHelp must include BOTH `fun f(x: Int)` AND inherited `fun <T> f(x: Int)`.
    let call_pos = position_of(app_src, "o.f(1)", 0);
    send_request(
        &client,
        RequestId::from(1401_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams::new(
                TextDocumentIdentifier::new(app_uri.clone()),
                Position::new(call_pos.line, call_pos.character + 4),
            ),
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sig help"),
    );
    let sig_help: SignatureHelp = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("sig help ok"),
    )
    .expect("sig help");
    assert_eq!(
        sig_help.signatures.len(),
        2,
        "expected both non-generic `f(x: Int)` and inherited generic `<T> f(x: Int)` overloads, got: {:?}",
        sig_help.signatures
    );

    // 2. L0101 QuickFix on `Impl` must still generate `handle(t: T2): Int` even though `handle(t: T1): Int` is implemented.
    let impl_pos = position_of(app_src, "Impl", 0);
    send_request(
        &client,
        RequestId::from(1402_i32),
        CodeActionRequest::METHOD,
        serde_json::to_value(CodeActionParams {
            text_document: TextDocumentIdentifier::new(app_uri.clone()),
            range: Range::new(impl_pos, impl_pos),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::QUICKFIX]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("code action"),
    );
    let actions: CodeActionResponse =
        serde_json::from_value(receive_response(&client).response_result.expect("ca ok"))
            .expect("ca");
    let impl_ca = actions
        .iter()
        .find_map(|a| match a {
            CodeActionOrCommand::CodeAction(ca)
                if ca.title == "Implement missing interface members" =>
            {
                Some(ca)
            }
            _ => None,
        })
        .unwrap_or_else(|| {
            panic!(
                "expected Implement missing interface members for `handle(t: T2)`, got: {actions:?}"
            )
        });
    #[allow(clippy::mutable_key_type)]
    let changes = impl_ca
        .edit
        .as_ref()
        .and_then(|e| e.changes.as_ref())
        .expect("changes");
    let stub_text = &changes.get(&app_uri).expect("app edits")[0].new_text;
    assert!(
        stub_text.contains("fun handle(t: T2): Int"),
        "expected L0101 QuickFix to generate missing `handle(t: T2): Int`, got: {stub_text:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

/// P2 #3: `super<I>.` must reject top-level / unimplemented interfaces and omit abstract interface
/// methods (only offering default-implemented methods when the enclosing class implements `I`).
#[test]
fn p2_3_super_interface_requires_enclosing_implementation_and_default_method_body() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///pr754_p2_3/main.ko".parse().expect("uri");

    let impl_src = "\
interface Base {
    fun abstractOnly(): Int
    fun defaulted(): Int = 42
}

class Impl() : Base {
    override fun abstractOnly(): Int = 1
    fun probe(): Int {
        return super<Base>.
    }
}
";
    initialize_with_options(
        &client,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": impl_src}
            ]
        }}})),
    );
    let _ = receive_diagnostics(&client);

    // 1. Inside `Impl` (implements `Base`): `super<Base>.` must suggest `defaulted` and NOT `abstractOnly`.
    let impl_super = position_of(impl_src, "super<Base>.", 0);
    send_request(
        &client,
        RequestId::from(1403_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams::new(
                TextDocumentIdentifier::new(uri.clone()),
                Position::new(
                    impl_super.line,
                    impl_super.character + "super<Base>.".len() as u32,
                ),
            ),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("comp impl"),
    );
    let Some(CompletionResponse::Array(impl_items)) =
        serde_json::from_value::<Option<CompletionResponse>>(
            receive_response(&client).response_result.expect("ok"),
        )
        .expect("resp")
    else {
        panic!("expected completion array");
    };
    let impl_labels: Vec<&str> = impl_items.iter().map(|i| i.label.as_str()).collect();
    assert!(
        impl_labels.contains(&"defaulted"),
        "expected default method `defaulted`, got {impl_labels:?}"
    );
    assert!(
        !impl_labels.contains(&"abstractOnly"),
        "abstract method `abstractOnly` must not be offered on `super<Base>.`, got {impl_labels:?}"
    );

    // 2. Inside `Unrelated` (does NOT implement `Base`): `super<Base>.` must return empty.
    let unrelated_src = "\
interface Base {
    fun defaulted(): Int = 42
}

class Unrelated() {
    fun probe(): Int {
        return super<Base>.
    }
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
                unrelated_src.to_owned(),
            ),
        })
        .expect("open unrelated"),
    );
    let _ = receive_diagnostics(&client);

    let unrelated_super = position_of(unrelated_src, "super<Base>.", 0);
    send_request(
        &client,
        RequestId::from(1404_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams::new(
                TextDocumentIdentifier::new(uri.clone()),
                Position::new(
                    unrelated_super.line,
                    unrelated_super.character + "super<Base>.".len() as u32,
                ),
            ),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("comp unrelated"),
    );
    let Some(CompletionResponse::Array(unrelated_items)) =
        serde_json::from_value::<Option<CompletionResponse>>(
            receive_response(&client).response_result.expect("ok"),
        )
        .expect("resp")
    else {
        panic!("expected completion array");
    };
    assert!(
        unrelated_items.is_empty(),
        "expected no `super<Base>.` completions in unrelated class, got: {unrelated_items:?}"
    );

    // 3. Top-level function: `super<Base>.` must return empty.
    let top_src = "\
interface Base {
    fun defaulted(): Int = 42
}

fun topLevel(): Int {
    return super<Base>.
}
";
    send_notification(
        &client,
        DidChangeTextDocument::METHOD,
        serde_json::to_value(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier::new(uri.clone(), 2),
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: top_src.to_owned(),
            }],
        })
        .expect("change top"),
    );
    let _ = receive_diagnostics(&client);

    let top_super = position_of(top_src, "super<Base>.", 0);
    send_request(
        &client,
        RequestId::from(1405_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams::new(
                TextDocumentIdentifier::new(uri),
                Position::new(
                    top_super.line,
                    top_super.character + "super<Base>.".len() as u32,
                ),
            ),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("comp top"),
    );
    let Some(CompletionResponse::Array(top_items)) =
        serde_json::from_value::<Option<CompletionResponse>>(
            receive_response(&client).response_result.expect("ok"),
        )
        .expect("resp")
    else {
        panic!("expected completion array");
    };
    assert!(
        top_items.is_empty(),
        "expected no `super<Base>.` completions at top level, got: {top_items:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

/// P2 #4: A regular method named `deinit` (`fun deinit(x: Int): Int`) must not be duplicated in
/// `documentSymbol` or `workspace/symbol` (only real `Item::Deinit` destructors use the AST branch).
#[test]
fn p2_4_regular_method_named_deinit_is_not_duplicated_in_symbols() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///pr754_p2_4/main.ko".parse().expect("uri");

    let src = "\
class Resource(val id: Int) {
    fun deinit(x: Int): Int = x
}
";
    initialize_with_options(
        &client,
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

    // 1. workspace/symbol must return exactly 1 `deinit`.
    send_request(
        &client,
        RequestId::from(1406_i32),
        WorkspaceSymbolRequest::METHOD,
        serde_json::to_value(WorkspaceSymbolParams {
            query: "deinit".to_owned(),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("ws sym"),
    );
    let Some(WorkspaceSymbolResponse::Flat(ws_syms)) =
        serde_json::from_value::<Option<WorkspaceSymbolResponse>>(
            receive_response(&client).response_result.expect("ws ok"),
        )
        .expect("ws")
    else {
        panic!("expected flat workspace symbols");
    };
    assert_eq!(
        ws_syms.len(),
        1,
        "expected exactly 1 workspace symbol for `fun deinit`, got: {ws_syms:?}"
    );

    // 2. documentSymbol (flat) must also return exactly 1 `deinit`.
    send_request(
        &client,
        RequestId::from(1407_i32),
        DocumentSymbolRequest::METHOD,
        serde_json::to_value(DocumentSymbolParams {
            text_document: TextDocumentIdentifier::new(uri),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("doc sym"),
    );
    let Some(DocumentSymbolResponse::Flat(doc_syms)) =
        serde_json::from_value::<Option<DocumentSymbolResponse>>(
            receive_response(&client).response_result.expect("doc ok"),
        )
        .expect("doc")
    else {
        panic!("expected flat doc symbols");
    };
    let deinit_count = doc_syms.iter().filter(|s| s.name == "deinit").count();
    assert_eq!(
        deinit_count, 1,
        "expected exactly 1 document symbol for `fun deinit`, got: {doc_syms:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

/// P2 #5: `this.` inside a `companion` function must NOT suggest outer class instance members.
#[test]
fn p2_5_this_dot_inside_companion_function_does_not_suggest_instance_members() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let uri: lsp_types::Uri = "file:///pr754_p2_5/main.ko".parse().expect("uri");

    let src = "\
class Boxed(val secretField: Int) {
    fun instanceOnly(): Int = secretField
    companion {
        fun make(): Int {
            return this.
        }
    }
}
";
    initialize_with_options(
        &client,
        Some(serde_json::json!({"koven": {"sourceSet": {
            "schema": "koven.lsp.source-set",
            "version": 1,
            "roots": ["src"],
            "sources": [
                {"root": "src", "logicalPath": "main.ko", "uri": uri.as_str(), "text": src}
            ]
        }}})),
    );
    let _ = receive_diagnostics(&client);

    let this_pos = position_of(src, "this.", 0);
    send_request(
        &client,
        RequestId::from(1408_i32),
        Completion::METHOD,
        serde_json::to_value(CompletionParams {
            text_document_position: TextDocumentPositionParams::new(
                TextDocumentIdentifier::new(uri),
                Position::new(this_pos.line, this_pos.character + "this.".len() as u32),
            ),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        })
        .expect("comp this"),
    );
    let Some(CompletionResponse::Array(items)) =
        serde_json::from_value::<Option<CompletionResponse>>(
            receive_response(&client).response_result.expect("ok"),
        )
        .expect("resp")
    else {
        panic!("expected completion array");
    };
    assert!(
        items.is_empty(),
        "expected no instance member completions for `this.` inside companion function, got: {items:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
