//! SPEC-0392 §845–§847 端到端 LSP 集成测试：
//! - §845 `textDocument/prepareTypeHierarchy`、`typeHierarchy/supertypes` 与 `typeHierarchy/subtypes`
//! - §846 `Invert 'if' condition` 重构（条件智能取反 + 分支互换，排除 `else if` 链与无 `else`）
//! - §847 `signatureHelp` 支持类内隐式成员/伴生无限定调用，并尊重同名局部绑定遮蔽

use std::collections::BTreeMap;

use super::*;
use lsp_types::{
    ClientCapabilities, CodeActionClientCapabilities, CodeActionContext, CodeActionKind,
    CodeActionLiteralSupport, CodeActionOrCommand, CodeActionParams, CodeActionResponse,
    CodeActionTriggerKind, Range, SignatureHelp, SignatureHelpParams, SymbolKind,
    TextDocumentClientCapabilities, TextDocumentIdentifier, TextDocumentPositionParams, TextEdit,
    TypeHierarchyItem, TypeHierarchyPrepareParams, TypeHierarchySubtypesParams,
    TypeHierarchySupertypesParams, Uri, WorkspaceEdit,
    request::{
        CodeActionRequest, SignatureHelpRequest, TypeHierarchyPrepare, TypeHierarchySubtypes,
        TypeHierarchySupertypes,
    },
};

fn spawn_server() -> (Connection, thread::JoinHandle<()>) {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || {
        run(server).expect("server exit");
    });
    (client, handle)
}

fn shutdown_server(client: &Connection, handle: thread::JoinHandle<()>) {
    client
        .sender
        .send(Message::Request(Request {
            id: RequestId::from(999_i32),
            method: Shutdown::METHOD.to_owned(),
            params: serde_json::Value::Null,
        }))
        .expect("shutdown");
    let _ = client
        .receiver
        .recv_timeout(TIMEOUT)
        .expect("shutdown resp");
    send_notification(client, Exit::METHOD, serde_json::Value::Null);
    handle.join().expect("join");
}

fn test_uri(name: &str) -> Uri {
    format!("file:///batch845/{name}").parse().expect("uri")
}

fn initialize_server(client: &Connection, options: Option<serde_json::Value>) -> serde_json::Value {
    let capabilities = ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
            code_action: Some(CodeActionClientCapabilities {
                code_action_literal_support: Some(CodeActionLiteralSupport::default()),
                ..CodeActionClientCapabilities::default()
            }),
            ..TextDocumentClientCapabilities::default()
        }),
        ..ClientCapabilities::default()
    };
    let mut params = serde_json::to_value(InitializeParams {
        capabilities,
        ..InitializeParams::default()
    })
    .expect("params");
    if let Some(options) = options {
        params["initializationOptions"] = options;
    }
    client
        .sender
        .send(Message::Request(Request {
            id: RequestId::from(1_i32),
            method: Initialize::METHOD.to_owned(),
            params,
        }))
        .expect("initialize request");
    let Message::Response(response) = client.receiver.recv_timeout(TIMEOUT).expect("response")
    else {
        panic!("expected initialize response");
    };
    let raw = response.response_result.expect("initialize result");
    let _: InitializeResult = serde_json::from_value(raw.clone()).expect("typed initialize result");
    send_notification(
        client,
        Initialized::METHOD,
        serde_json::to_value(InitializedParams {}).expect("initialized params"),
    );
    raw
}

fn open_doc(client: &Connection, uri: &Uri, text: &str) -> PublishDiagnosticsParams {
    send_notification(
        client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: uri.clone(),
                language_id: "koven".to_owned(),
                version: 1,
                text: text.to_owned(),
            },
        })
        .expect("didOpen"),
    );
    receive_diagnostics(client)
}

fn pos_of(text: &str, needle: &str) -> Position {
    let idx = text
        .find(needle)
        .unwrap_or_else(|| panic!("missing needle `{needle}` in:\n{text}"));
    let prefix = &text[..idx];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() as u32;
    let line_start = prefix.rfind('\n').map_or(0, |i| i + 1);
    let character = text[line_start..idx]
        .chars()
        .map(|c| c.len_utf16() as u32)
        .sum();
    Position::new(line, character)
}

fn send_request_value(
    client: &Connection,
    id: i32,
    method: &str,
    params: serde_json::Value,
) -> serde_json::Value {
    client
        .sender
        .send(Message::Request(Request {
            id: RequestId::from(id),
            method: method.to_owned(),
            params,
        }))
        .expect("send request");
    let Message::Response(resp) = client.receiver.recv_timeout(TIMEOUT).expect("response") else {
        panic!("expected response for {method}");
    };
    assert_eq!(resp.id, RequestId::from(id));
    resp.response_result
        .unwrap_or_else(|e| panic!("request {method} failed with error: {e:?}"))
}

fn apply_edits(text: &str, edits: &[TextEdit]) -> String {
    let line_starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(idx, _)| idx + 1))
        .collect();
    let offset_of = |pos: Position| -> usize {
        let line_start = line_starts[pos.line as usize];
        let mut utf16 = 0u32;
        for (rel, ch) in text[line_start..].char_indices() {
            if utf16 == pos.character {
                return line_start + rel;
            }
            utf16 += ch.len_utf16() as u32;
        }
        line_start + text[line_start..].len()
    };
    let mut spans: Vec<(usize, usize, &str)> = edits
        .iter()
        .map(|e| {
            (
                offset_of(e.range.start),
                offset_of(e.range.end),
                e.new_text.as_str(),
            )
        })
        .collect();
    spans.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let mut out = text.to_owned();
    for (s, e, replacement) in spans {
        out.replace_range(s..e, replacement);
    }
    out
}

fn extract_edits_for(edit: &WorkspaceEdit, uri: &Uri) -> Vec<TextEdit> {
    if let Some(lsp_types::DocumentChanges::Edits(doc_edits)) = &edit.document_changes {
        return doc_edits
            .iter()
            .filter(|de| &de.text_document.uri == uri)
            .flat_map(|de| de.edits.iter())
            .map(|e| match e {
                lsp_types::OneOf::Left(te) => te.clone(),
                lsp_types::OneOf::Right(annotated) => annotated.text_edit.clone(),
            })
            .collect();
    }
    if let Some(changes) = &edit.changes {
        return changes.get(uri).cloned().unwrap_or_default();
    }
    Vec::new()
}

fn request_code_actions(
    client: &Connection,
    id: i32,
    uri: &Uri,
    pos: Position,
) -> Vec<lsp_types::CodeAction> {
    let params = CodeActionParams {
        text_document: TextDocumentIdentifier::new(uri.clone()),
        range: Range::new(pos, pos),
        context: CodeActionContext {
            diagnostics: Vec::new(),
            only: None,
            trigger_kind: Some(CodeActionTriggerKind::INVOKED),
        },
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
    };
    let val = send_request_value(
        client,
        id,
        CodeActionRequest::METHOD,
        serde_json::to_value(params).expect("codeAction params"),
    );
    let result: Option<CodeActionResponse> = serde_json::from_value(val).expect("codeAction resp");
    result
        .unwrap_or_default()
        .into_iter()
        .filter_map(|item| match item {
            CodeActionOrCommand::CodeAction(ca) => Some(ca),
            CodeActionOrCommand::Command(_) => None,
        })
        .collect()
}

fn request_signature_help(
    client: &Connection,
    id: i32,
    uri: &Uri,
    pos: Position,
) -> Option<SignatureHelp> {
    let params = SignatureHelpParams {
        text_document_position_params: TextDocumentPositionParams::new(
            TextDocumentIdentifier::new(uri.clone()),
            pos,
        ),
        work_done_progress_params: Default::default(),
        context: None,
    };
    let val = send_request_value(
        client,
        id,
        SignatureHelpRequest::METHOD,
        serde_json::to_value(params).expect("signatureHelp params"),
    );
    serde_json::from_value(val).expect("signatureHelp resp")
}

/// SPEC-0392 §845: `textDocument/prepareTypeHierarchy` + `supertypes` / `subtypes` 跨文件类型继承层级。
#[test]
fn type_hierarchy_prepare_supertypes_and_subtypes_work_cross_file() {
    let base_uri = test_uri("base.ko");
    let impls_uri = test_uri("impls.ko");
    let base_text = concat!(
        "package demo\n",
        "\n",
        "public interface Node {\n",
        "    fun id(): Int\n",
        "}\n",
        "\n",
        "public interface Named : Node {\n",
        "    fun label(): String\n",
        "}\n",
    );
    let impls_text = concat!(
        "package demo\n",
        "\n",
        "public class User(val uid: Int) : Named {\n",
        "    override fun id(): Int = uid\n",
        "    override fun label(): String = \"user\"\n",
        "}\n",
        "\n",
        "public object Guest : Node {\n",
        "    override fun id(): Int = 0\n",
        "}\n",
        "\n",
        "fun <T: Named> inspect(u: T): Int = u.id()\n",
    );
    let source_set = serde_json::json!({
        "koven": {
            "sourceSet": {
                "schema": "koven.lsp.source-set",
                "version": 1,
                "roots": ["src"],
                "sources": [
                    {"root": "src", "logicalPath": "demo/base.ko", "uri": base_uri.as_str(), "text": base_text},
                    {"root": "src", "logicalPath": "demo/impls.ko", "uri": impls_uri.as_str(), "text": impls_text}
                ]
            }
        }
    });

    let (client, handle) = spawn_server();
    let init = initialize_server(&client, Some(source_set));
    let pubs = receive_publications(&client, 2);
    assert!(
        pubs.iter().all(|p| p.diagnostics.is_empty()),
        "expected clean sourceSet, got {pubs:?}"
    );
    assert_eq!(
        init.pointer("/capabilities/typeHierarchyProvider"),
        Some(&serde_json::Value::Bool(true)),
        "server must advertise typeHierarchyProvider"
    );

    // 1. Prepare from type reference `Named` in `fun <T: Named> inspect(u: T): Int` (impls.ko).
    let named_ref_pos = pos_of(impls_text, "Named> inspect");
    let prepared: Option<Vec<TypeHierarchyItem>> = serde_json::from_value(send_request_value(
        &client,
        2,
        TypeHierarchyPrepare::METHOD,
        serde_json::to_value(TypeHierarchyPrepareParams {
            text_document_position_params: TextDocumentPositionParams::new(
                TextDocumentIdentifier::new(impls_uri.clone()),
                named_ref_pos,
            ),
            work_done_progress_params: Default::default(),
        })
        .expect("prepare params"),
    ))
    .expect("prepare result");
    let prepared = prepared.expect("prepared items");
    assert_eq!(prepared.len(), 1);
    let named_item = prepared[0].clone();
    assert_eq!(named_item.name, "Named");
    assert_eq!(named_item.uri, base_uri);
    assert_eq!(named_item.kind, SymbolKind::INTERFACE);

    // 2. Supertypes of `Named` -> `[Node]`.
    let supers: Option<Vec<TypeHierarchyItem>> = serde_json::from_value(send_request_value(
        &client,
        3,
        TypeHierarchySupertypes::METHOD,
        serde_json::to_value(TypeHierarchySupertypesParams {
            item: named_item.clone(),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("supertypes params"),
    ))
    .expect("supertypes result");
    let supers = supers.expect("supertypes items");
    assert_eq!(supers.len(), 1);
    let node_item = supers[0].clone();
    assert_eq!(node_item.name, "Node");
    assert_eq!(node_item.uri, base_uri);

    // 3. Subtypes of `Named` -> `[User]`.
    let named_subs: Option<Vec<TypeHierarchyItem>> = serde_json::from_value(send_request_value(
        &client,
        4,
        TypeHierarchySubtypes::METHOD,
        serde_json::to_value(TypeHierarchySubtypesParams {
            item: named_item,
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("subtypes params"),
    ))
    .expect("subtypes result");
    let named_subs = named_subs.expect("named subtypes");
    assert_eq!(named_subs.len(), 1);
    assert_eq!(named_subs[0].name, "User");
    assert_eq!(named_subs[0].uri, impls_uri);
    assert_eq!(named_subs[0].kind, SymbolKind::CLASS);

    // 4. Direct subtypes of `Node` -> `Guest` (object in impls.ko) and `Named` (interface in base.ko).
    let node_subs: Option<Vec<TypeHierarchyItem>> = serde_json::from_value(send_request_value(
        &client,
        5,
        TypeHierarchySubtypes::METHOD,
        serde_json::to_value(TypeHierarchySubtypesParams {
            item: node_item,
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("node subtypes params"),
    ))
    .expect("node subtypes result");
    let node_subs = node_subs.expect("node subtypes");
    let sub_map: BTreeMap<&str, &Uri> = node_subs
        .iter()
        .map(|it| (it.name.as_str(), &it.uri))
        .collect();
    assert_eq!(
        sub_map.len(),
        2,
        "expected Guest and Named, got {node_subs:?}"
    );
    assert_eq!(sub_map.get("Guest"), Some(&&impls_uri));
    assert_eq!(sub_map.get("Named"), Some(&&base_uri));

    // 5. Supertypes of `User` -> `[Named]`.
    let user_supers: Option<Vec<TypeHierarchyItem>> = serde_json::from_value(send_request_value(
        &client,
        6,
        TypeHierarchySupertypes::METHOD,
        serde_json::to_value(TypeHierarchySupertypesParams {
            item: named_subs[0].clone(),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("user supertypes params"),
    ))
    .expect("user supertypes result");
    let user_supers = user_supers.expect("user supertypes");
    assert_eq!(user_supers.len(), 1);
    assert_eq!(user_supers[0].name, "Named");

    shutdown_server(&client, handle);
}

/// SPEC-0392 §846: `Invert 'if' condition` 重构（智能条件取反 + 分支互换，排除 `else if` 链与无 `else`）。
#[test]
fn invert_if_condition_refactor_simplifies_condition_and_swaps_branches() {
    let text = concat!(
        "fun check(x: Int, ready: Boolean, ok: Boolean): Int {\n",
        "    val a = if (x == 0) {\n",
        "        10\n",
        "    } else {\n",
        "        20\n",
        "    }\n",
        "    val b = if (!ready) 1 else 2\n",
        "    val c = if (x < 5 && ok) {\n",
        "        100\n",
        "    } else {\n",
        "        200\n",
        "    }\n",
        "    val d = if (x > 0) {\n",
        "        1\n",
        "    } else if (x < 0) {\n",
        "        -1\n",
        "    } else {\n",
        "        0\n",
        "    }\n",
        "    if (ready) {\n",
        "        println(\"yes\")\n",
        "    }\n",
        "    return a + b + c + d\n",
        "}\n",
    );
    let uri = test_uri("invert_if.ko");
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client, None);
    let diag = open_doc(&client, &uri, text);
    assert!(diag.diagnostics.is_empty(), "got {:?}", diag.diagnostics);

    // 1. Block `if (x == 0) { 10 } else { 20 }` -> `if (x != 0) { 20 } else { 10 }`.
    let pos_eq = pos_of(text, "if (x == 0)");
    let actions_eq = request_code_actions(&client, 2, &uri, pos_eq);
    let invert_eq = actions_eq
        .iter()
        .find(|a| a.title == "Invert 'if' condition")
        .expect("expected Invert 'if' condition action for x == 0");
    assert_eq!(invert_eq.kind, Some(CodeActionKind::REFACTOR_REWRITE));
    let edited_eq = apply_edits(
        text,
        &extract_edits_for(invert_eq.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        edited_eq.contains("val a = if (x != 0) {\n        20\n    } else {\n        10\n    }"),
        "unexpected edited_eq:\n{edited_eq}"
    );

    // 2. Inline `if (!ready) 1 else 2` -> `if (ready) 2 else 1`.
    let pos_not = pos_of(text, "if (!ready)");
    let actions_not = request_code_actions(&client, 3, &uri, pos_not);
    let invert_not = actions_not
        .iter()
        .find(|a| a.title == "Invert 'if' condition")
        .expect("expected Invert 'if' condition action for !ready");
    let edited_not = apply_edits(
        text,
        &extract_edits_for(invert_not.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        edited_not.contains("val b = if (ready) 2 else 1"),
        "unexpected edited_not:\n{edited_not}"
    );

    // 3. Compound `if (x < 5 && ok)` -> `if (!(x < 5 && ok))` with swapped branches.
    let pos_and = pos_of(text, "if (x < 5 && ok)");
    let actions_and = request_code_actions(&client, 4, &uri, pos_and);
    let invert_and = actions_and
        .iter()
        .find(|a| a.title == "Invert 'if' condition")
        .expect("expected Invert 'if' condition action for compound &&");
    let edited_and = apply_edits(
        text,
        &extract_edits_for(invert_and.edit.as_ref().unwrap(), &uri),
    );
    assert!(
        edited_and.contains(
            "val c = if (!(x < 5 && ok)) {\n        200\n    } else {\n        100\n    }"
        ),
        "unexpected edited_and:\n{edited_and}"
    );

    // 4. `else if` chain should NOT offer Invert on the outer `if`.
    let pos_elseif = pos_of(text, "if (x > 0)");
    let actions_elseif = request_code_actions(&client, 5, &uri, pos_elseif);
    assert!(
        actions_elseif
            .iter()
            .all(|a| a.title != "Invert 'if' condition"),
        "should not offer invert on else-if chain: {actions_elseif:?}"
    );

    // 5. Single-branch `if (ready)` without `else` should NOT offer Invert.
    let pos_noelse = pos_of(text, "if (ready)");
    let actions_noelse = request_code_actions(&client, 6, &uri, pos_noelse);
    assert!(
        actions_noelse
            .iter()
            .all(|a| a.title != "Invert 'if' condition"),
        "should not offer invert on if without else: {actions_noelse:?}"
    );

    shutdown_server(&client, handle);
}

/// SPEC-0392 §847: `signatureHelp` 支持类内隐式成员/伴生无限定调用，并尊重同名局部绑定遮蔽。
#[test]
fn signature_help_resolves_enclosing_class_methods_and_respects_local_shadowing() {
    let (client, handle) = spawn_server();
    let _ = initialize_server(&client, None);

    // 1. Bare instance method call inside class (unclosed paren during live edit) + overloads.
    let text_method = concat!(
        "class Calculator {\n",
        "    fun compute(a: Int, b: Int): Int = a + b\n",
        "    fun compute(label: String): Int = 0\n",
        "    companion {\n",
        "        fun scale(v: Int): Int = v * 2\n",
        "    }\n",
        "    fun run(): Int {\n",
        "        compute(1, \n",
        "    }\n",
        "}\n",
    );
    let uri1 = test_uri("sig_method.ko");
    let _ = open_doc(&client, &uri1, text_method);
    let pos_compute = {
        let mut p = pos_of(text_method, "compute(1, ");
        p.character += "compute(1, ".len() as u32;
        p
    };
    let help_compute = request_signature_help(&client, 2, &uri1, pos_compute)
        .expect("expected signatureHelp for bare enclosing method call");
    assert_eq!(
        help_compute.signatures.len(),
        2,
        "expected both overloads: {help_compute:?}"
    );
    assert_eq!(help_compute.active_parameter, Some(1));
    let active_idx = help_compute.active_signature.unwrap_or(0) as usize;
    assert!(
        help_compute.signatures[active_idx]
            .label
            .contains("compute(a: Int, b: Int)"),
        "unexpected active signature: {:?}",
        help_compute.signatures[active_idx].label
    );

    // 2. Bare companion method call inside class.
    let text_comp = concat!(
        "class Calculator2 {\n",
        "    companion {\n",
        "        fun scale(v: Int): Int = v * 2\n",
        "    }\n",
        "    fun run(): Int {\n",
        "        scale(\n",
        "    }\n",
        "}\n",
    );
    let uri2 = test_uri("sig_comp.ko");
    let _ = open_doc(&client, &uri2, text_comp);
    let pos_scale = {
        let mut p = pos_of(text_comp, "scale(");
        p.character += "scale(".len() as u32;
        p
    };
    let help_scale = request_signature_help(&client, 3, &uri2, pos_scale)
        .expect("expected signatureHelp for bare companion method call");
    assert!(
        help_scale
            .signatures
            .iter()
            .any(|s| s.label.contains("scale(v: Int)")),
        "unexpected companion signatures: {help_scale:?}"
    );

    // 3. Local non-callable variable shadows enclosing instance method -> must return None.
    let text_shadow_member = concat!(
        "class ShadowMember {\n",
        "    fun run(x: Int): Int = x\n",
        "    fun test() {\n",
        "        val run = 1\n",
        "        run(\n",
        "    }\n",
        "}\n",
    );
    let uri3 = test_uri("sig_shadow_member.ko");
    let _ = open_doc(&client, &uri3, text_shadow_member);
    let pos_shadow_m = {
        let mut p = pos_of(text_shadow_member, "        run(");
        p.character += "        run(".len() as u32;
        p
    };
    let help_shadow_m = request_signature_help(&client, 4, &uri3, pos_shadow_m);
    assert!(
        help_shadow_m.is_none(),
        "local val should shadow instance method, got {help_shadow_m:?}"
    );

    // 4. Local non-callable variable shadows top-level function -> must return None.
    let text_shadow_top = concat!(
        "fun ping(x: Int): Int = x\n",
        "fun test() {\n",
        "    val ping = 42\n",
        "    ping(\n",
        "}\n",
    );
    let uri4 = test_uri("sig_shadow_top.ko");
    let _ = open_doc(&client, &uri4, text_shadow_top);
    let pos_shadow_t = {
        let mut p = pos_of(text_shadow_top, "    ping(");
        p.character += "    ping(".len() as u32;
        p
    };
    let help_shadow_t = request_signature_help(&client, 5, &uri4, pos_shadow_t);
    assert!(
        help_shadow_t.is_none(),
        "local val should shadow top-level function, got {help_shadow_t:?}"
    );

    shutdown_server(&client, handle);
}
