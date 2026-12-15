//! SPEC-0392 §914–§916 回归测试：
//! - §914: LSP 3.17 `inlayHint/resolve`（声明 `resolveProvider: true`，保留 `textDocument/inlayHint` 紧凑字符串标签，解析时升级为带可点击类型定义 `location` 与文档 `tooltip` 的 `LabelParts`）
//! - §915: 可应用 Inlay Hint `text_edits`（为可安全拼写的 `val`/`var`/`const` 推断类型提供双击插入显式类型注解的 `text_edits`，跳过 `for`/lambda/解构绑定与未导入跨包类型，并实测应用编辑后零诊断）
//! - §916: `textDocument/signatureHelp` 文档透传与 `@param` 标签解析（将 `///` / `/** ... */` 摘要写入 `SignatureInformation::documentation`，并将 `@param <name>` 精确绑定至对应 `ParameterInformation::documentation`）

use lsp_types::{Range, TextEdit};

use super::*;

fn pos_in(src: &str, needle: &str, col_offset: u32) -> Position {
    let p = position_of(src, needle, 0);
    Position::new(p.line, p.character + col_offset)
}

fn initialize_returning_result(
    client: &Connection,
    options: Option<serde_json::Value>,
) -> InitializeResult {
    let mut params = serde_json::to_value(InitializeParams::default()).expect("params");
    if let Some(options) = options {
        params["initializationOptions"] = options;
    }
    send_request(client, RequestId::from(1_i32), Initialize::METHOD, params);
    let resp = receive_response(client);
    let result: InitializeResult =
        serde_json::from_value(resp.response_result.expect("init result")).expect("typed init");
    send_notification(
        client,
        Initialized::METHOD,
        serde_json::to_value(InitializedParams {}).expect("initialized"),
    );
    result
}

fn apply_text_edits(src: &str, edits: &[TextEdit]) -> String {
    let mut sorted = edits.to_vec();
    sorted.sort_by(|a, b| {
        b.range
            .start
            .line
            .cmp(&a.range.start.line)
            .then_with(|| b.range.start.character.cmp(&a.range.start.character))
    });
    let mut out = src.to_owned();
    for edit in sorted {
        let start = lsp_pos_to_byte(&out, edit.range.start);
        let end = lsp_pos_to_byte(&out, edit.range.end);
        out.replace_range(start..end, &edit.new_text);
    }
    out
}

fn lsp_pos_to_byte(src: &str, pos: Position) -> usize {
    let mut byte = 0usize;
    for (line, seg) in src.split_inclusive('\n').enumerate() {
        if line as u32 == pos.line {
            let mut utf16 = 0u32;
            for (idx, ch) in seg.char_indices() {
                if utf16 >= pos.character {
                    return byte + idx;
                }
                utf16 += ch.len_utf16() as u32;
            }
            return byte + seg.trim_end_matches(['\r', '\n']).len();
        }
        byte += seg.len();
    }
    src.len()
}

#[test]
fn spec_0392_914_inlay_hint_resolve_label_parts_location_and_tooltip() {
    use lsp_types::{
        InlayHint, InlayHintLabel, InlayHintOptions, InlayHintParams, InlayHintServerCapabilities,
        InlayHintTooltip, OneOf, request::InlayHintRequest, request::InlayHintResolveRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));

    let model_uri: lsp_types::Uri = "file:///batch914_resolve/src/model/user.ko"
        .parse()
        .expect("model uri");
    let app_uri: lsp_types::Uri = "file:///batch914_resolve/src/app/main.ko"
        .parse()
        .expect("app uri");

    let model_src = "\
package model

/**
 * Core user account entity.
 */
public class Account(val id: Int)
";
    let app_src = "\
package app

import model.Account

fun demo(): Int {
    val acc = Account(7)
    return acc.id
}
";
    let opts = serde_json::json!({"koven": {"sourceSet": {
        "schema": "koven.lsp.source-set",
        "version": 1,
        "roots": ["src"],
        "sources": [
            {"root": "src", "logicalPath": "model/user.ko", "uri": model_uri.as_str(), "text": model_src},
            {"root": "src", "logicalPath": "app/main.ko", "uri": app_uri.as_str(), "text": app_src}
        ]
    }}});
    let init = initialize_returning_result(&client, Some(opts));
    assert!(
        matches!(
            init.capabilities.inlay_hint_provider,
            Some(OneOf::Right(InlayHintServerCapabilities::Options(
                InlayHintOptions {
                    resolve_provider: Some(true),
                    ..
                }
            )))
        ),
        "expected inlayHintProvider.resolveProvider == true, got {:?}",
        init.capabilities.inlay_hint_provider
    );
    let _ = receive_publications(&client, 2);

    // 1. textDocument/inlayHint keeps compact String label + carries resolve data.
    send_request(
        &client,
        RequestId::from(10_i32),
        InlayHintRequest::METHOD,
        serde_json::to_value(InlayHintParams {
            text_document: TextDocumentIdentifier::new(app_uri),
            range: Range::new(Position::new(0, 0), Position::new(20, 0)),
            work_done_progress_params: Default::default(),
        })
        .expect("inlay params"),
    );
    let hints: Vec<InlayHint> = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("inlay result"),
    )
    .expect("parse hints");
    let acc_hint = hints
        .into_iter()
        .find(|h| matches!(&h.label, InlayHintLabel::String(s) if s == ": Account"))
        .expect("expected `: Account` string inlay hint");
    assert!(
        acc_hint.data.is_some(),
        "inlay hint must carry resolve data payload"
    );

    // 2. inlayHint/resolve upgrades label to LabelParts with clickable location -> model/user.ko + KDoc tooltip.
    send_request(
        &client,
        RequestId::from(11_i32),
        InlayHintResolveRequest::METHOD,
        serde_json::to_value(acc_hint).expect("resolve params"),
    );
    let resolved: InlayHint = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("resolve result"),
    )
    .expect("parse resolved hint");
    let InlayHintLabel::LabelParts(parts) = &resolved.label else {
        panic!(
            "expected resolved inlay hint label to be LabelParts, got {:?}",
            resolved.label
        );
    };
    let acc_part = parts
        .iter()
        .find(|p| p.value == "Account")
        .expect("expected `Account` label part");
    let loc = acc_part
        .location
        .as_ref()
        .expect("expected clickable location on `Account` label part");
    assert_eq!(loc.uri, model_uri);
    assert_eq!(loc.range.start, pos_in(model_src, "Account", 0));

    let tooltip_text = match resolved.tooltip.as_ref().expect("resolved tooltip") {
        InlayHintTooltip::String(s) => s.as_str(),
        InlayHintTooltip::MarkupContent(m) => m.value.as_str(),
    };
    assert!(
        tooltip_text.contains("class Account")
            && tooltip_text.contains("Core user account entity."),
        "expected declaration header and KDoc in resolved tooltip, got:\n{tooltip_text}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_915_inlay_hint_text_edits_apply_cleanly_and_guard_unsound_sites() {
    use lsp_types::{InlayHint, InlayHintLabel, InlayHintParams, request::InlayHintRequest};

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));

    let hidden_uri: lsp_types::Uri = "file:///batch915_edits/src/secret/hidden.ko"
        .parse()
        .expect("hidden uri");
    let main_uri: lsp_types::Uri = "file:///batch915_edits/src/app/main.ko"
        .parse()
        .expect("main uri");

    let hidden_src = "\
package secret

public class HiddenBox(val v: Int)
public fun makeHidden(): HiddenBox { return HiddenBox(1) }
";
    let main_src = "\
package app

import secret.makeHidden

const val LIMIT = 10

fun work(items: List<Int>): Int {
    val count = LIMIT + 1
    var total = 0
    val opaque = makeHidden()
    for (item in items) {
        total = total + item
    }
    return count + total + opaque.v
}
";
    let opts = serde_json::json!({"koven": {"sourceSet": {
        "schema": "koven.lsp.source-set",
        "version": 1,
        "roots": ["src"],
        "sources": [
            {"root": "src", "logicalPath": "secret/hidden.ko", "uri": hidden_uri.as_str(), "text": hidden_src},
            {"root": "src", "logicalPath": "app/main.ko", "uri": main_uri.as_str(), "text": main_src}
        ]
    }}});
    initialize_with_options(&client, Some(opts));
    let _ = receive_publications(&client, 2);

    send_request(
        &client,
        RequestId::from(20_i32),
        InlayHintRequest::METHOD,
        serde_json::to_value(InlayHintParams {
            text_document: TextDocumentIdentifier::new(main_uri.clone()),
            range: Range::new(Position::new(0, 0), Position::new(30, 0)),
            work_done_progress_params: Default::default(),
        })
        .expect("inlay params"),
    );
    let hints: Vec<InlayHint> = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("inlay result"),
    )
    .expect("parse hints");

    let hint_at_line = |needle: &str| {
        let p = position_of(main_src, needle, 0);
        hints
            .iter()
            .find(|h| h.position.line == p.line)
            .unwrap_or_else(|| panic!("missing hint on line of `{needle}`: {hints:?}"))
    };

    // Safe val/var/const bindings must carry actionable text_edits.
    let limit_hint = hint_at_line("const val LIMIT");
    let count_hint = hint_at_line("val count =");
    let total_hint = hint_at_line("var total =");
    assert!(
        limit_hint
            .text_edits
            .as_ref()
            .is_some_and(|e| !e.is_empty())
    );
    assert!(
        count_hint
            .text_edits
            .as_ref()
            .is_some_and(|e| !e.is_empty())
    );
    assert!(
        total_hint
            .text_edits
            .as_ref()
            .is_some_and(|e| !e.is_empty())
    );

    // Unimported cross-package nominal (`HiddenBox`) must NOT emit broken text_edits.
    let opaque_hint = hint_at_line("val opaque =");
    assert!(
        matches!(&opaque_hint.label, InlayHintLabel::String(s) if s == ": HiddenBox"),
        "expected `: HiddenBox` hint label"
    );
    assert!(
        opaque_hint.text_edits.is_none(),
        "must not emit text_edits for unimported cross-package type: {:?}",
        opaque_hint.text_edits
    );

    // `for (item in items)` binding must NOT emit invalid `: Int` text_edits.
    let for_hint = hint_at_line("for (item in items)");
    assert!(
        for_hint.text_edits.is_none(),
        "must not emit text_edits for for-loop binding: {:?}",
        for_hint.text_edits
    );

    // Applying all emitted text_edits produces clean zero-diagnostic Koven code!
    let all_edits: Vec<TextEdit> = hints
        .iter()
        .filter_map(|h| h.text_edits.as_ref())
        .flatten()
        .cloned()
        .collect();
    assert_eq!(all_edits.len(), 3, "expected exactly 3 safe edits");
    let updated = apply_text_edits(main_src, &all_edits);
    assert!(updated.contains("const val LIMIT: Int = 10"), "{updated}");
    assert!(updated.contains("val count: Int = LIMIT + 1"), "{updated}");
    assert!(updated.contains("var total: Int = 0"), "{updated}");

    send_notification(
        &client,
        DidOpenTextDocument::METHOD,
        serde_json::to_value(DidOpenTextDocumentParams {
            text_document: TextDocumentItem::new(main_uri.clone(), "koven".to_owned(), 1, updated),
        })
        .expect("open updated"),
    );
    let pubs = receive_publications(&client, 2);
    let main_pub = pubs
        .iter()
        .find(|p| p.uri == main_uri)
        .expect("main publication");
    assert!(
        main_pub.diagnostics.is_empty(),
        "applied inlay hint text_edits must produce zero diagnostics: {:?}",
        main_pub.diagnostics
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_916_signature_help_doc_and_param_tags() {
    use lsp_types::{
        Documentation, SignatureHelp, SignatureHelpParams, TextDocumentPositionParams,
        request::SignatureHelpRequest,
    };

    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    initialize(&client);

    let uri: lsp_types::Uri = "file:///batch916_sig_doc/main.ko".parse().expect("uri");
    let src = "\
/**
 * Computes weighted sum of two integers.
 *
 * @param base The initial offset value.
 * @param scale Multiplier applied to delta.
 */
fun weighted(base: Int, scale: Int): Int {
    return base + scale * 2
}

/**
 * Coordinate pair in 2D space.
 * @param x Horizontal axis coordinate.
 * @param y Vertical axis coordinate.
 */
class Point(val x: Int, val y: Int)

fun main(): Int {
    val a = weighted(1, 2)
    val p = Point(3, 4)
    return a + p.x + p.y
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

    let doc_text = |doc: Option<&Documentation>| -> Option<String> {
        match doc? {
            Documentation::String(s) => Some(s.clone()),
            Documentation::MarkupContent(m) => Some(m.value.clone()),
        }
    };

    // 1. SignatureHelp on `weighted(1, 2)` carries summary doc + per-param docs from `@param`.
    send_request(
        &client,
        RequestId::from(30_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams::new(
                TextDocumentIdentifier::new(uri.clone()),
                pos_in(src, "weighted(1, 2)", 12),
            ),
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sig params 1"),
    );
    let sig1: Option<SignatureHelp> = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("sig result 1"),
    )
    .expect("parse sig1");
    let sig1 = sig1.expect("expected signature help for weighted");
    let s1 = sig1.signatures.first().expect("first signature");
    let s1_doc = doc_text(s1.documentation.as_ref()).expect("signature documentation");
    assert!(
        s1_doc.contains("Computes weighted sum of two integers."),
        "expected function summary doc, got:\n{s1_doc}"
    );
    assert!(
        !s1_doc.contains("@param base"),
        "signature summary should strip parsed @param lines, got:\n{s1_doc}"
    );
    let params1 = s1.parameters.as_ref().expect("parameters");
    assert_eq!(params1.len(), 2);
    assert!(
        doc_text(params1[0].documentation.as_ref())
            .is_some_and(|d| d.contains("The initial offset value.")),
        "expected @param base doc, got {:?}",
        params1[0].documentation
    );
    assert!(
        doc_text(params1[1].documentation.as_ref())
            .is_some_and(|d| d.contains("Multiplier applied to delta.")),
        "expected @param scale doc, got {:?}",
        params1[1].documentation
    );

    // 2. SignatureHelp on constructor `Point(3, 4)` carries class KDoc + `@param x`/`@param y`.
    send_request(
        &client,
        RequestId::from(31_i32),
        SignatureHelpRequest::METHOD,
        serde_json::to_value(SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams::new(
                TextDocumentIdentifier::new(uri),
                pos_in(src, "Point(3, 4)", 9),
            ),
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("sig params 2"),
    );
    let sig2: Option<SignatureHelp> = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("sig result 2"),
    )
    .expect("parse sig2");
    let sig2 = sig2.expect("expected signature help for Point");
    let s2 = sig2.signatures.first().expect("Point signature");
    assert!(
        doc_text(s2.documentation.as_ref())
            .is_some_and(|d| d.contains("Coordinate pair in 2D space.")),
        "expected constructor KDoc, got {:?}",
        s2.documentation
    );
    let params2 = s2.parameters.as_ref().expect("Point parameters");
    assert!(
        doc_text(params2[0].documentation.as_ref())
            .is_some_and(|d| d.contains("Horizontal axis coordinate.")),
        "expected @param x doc, got {:?}",
        params2[0].documentation
    );
    assert!(
        doc_text(params2[1].documentation.as_ref())
            .is_some_and(|d| d.contains("Vertical axis coordinate.")),
        "expected @param y doc, got {:?}",
        params2[1].documentation
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
