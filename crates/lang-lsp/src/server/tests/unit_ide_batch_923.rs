//! SPEC-0392 §923–§925 回归测试：
//! - §923: `workspace/symbol` 智能匹配与相关性排序（精确 > 前缀 > CamelCase/snake_case 首字母缩写 > 子串；支持 `pkg.Name` / `Class.member` 限定路径查询）
//! - §924: `override` 方法悬停显示父接口来源（`Overrides \`Interface.method\``）并在重写方无自身文档时继承父接口 KDoc（有自身文档时保留自身文档）
//! - §925: 名义类型 `DocumentSymbol::detail` 富化（展示泛型形参与实现的父接口列表，无泛型且无父接口时保持 `None`）

use lsp_types::{
    DocumentSymbol, DocumentSymbolParams, DocumentSymbolResponse, Hover, HoverContents,
    HoverParams, MarkupContent, SymbolInformation, TextDocumentPositionParams,
    WorkspaceSymbolParams,
    request::{DocumentSymbolRequest, HoverRequest, WorkspaceSymbolRequest},
};

use super::*;

fn pos_in(src: &str, needle: &str, col_offset: u32) -> Position {
    let p = position_of(src, needle, 0);
    Position::new(p.line, p.character + col_offset)
}

fn initialize_with_hierarchical(
    client: &Connection,
    options: Option<serde_json::Value>,
) -> InitializeResult {
    let mut params = serde_json::to_value(InitializeParams::default()).expect("params");
    params["capabilities"]["textDocument"]["documentSymbol"]["hierarchicalDocumentSymbolSupport"] =
        serde_json::json!(true);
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

#[test]
fn spec_0392_923_workspace_symbol_camelcase_qualified_and_ranked() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));

    let math_uri: lsp_types::Uri = "file:///batch923_ws_sym/src/math/ops.ko"
        .parse()
        .expect("math uri");
    let app_uri: lsp_types::Uri = "file:///batch923_ws_sym/src/app/profile.ko"
        .parse()
        .expect("app uri");

    let math_src = "\
package math

public fun computeScore(x: Int): Int {
    return x * 2
}

public fun score(x: Int): Int {
    return x
}

public fun scoreBonus(x: Int): Int {
    return x + 1
}

public fun read_pair(a: Int, b: Int): Int {
    return a + b
}
";
    let app_src = "\
package app

public class UserProfile(val id: Int) {
    public fun greetUser(): Int {
        return this.id
    }
}
";

    let opts = serde_json::json!({"koven": {"sourceSet": {
        "schema": "koven.lsp.source-set",
        "version": 1,
        "roots": ["src"],
        "sources": [
            {"root": "src", "logicalPath": "math/ops.ko", "uri": math_uri.as_str(), "text": math_src},
            {"root": "src", "logicalPath": "app/profile.ko", "uri": app_uri.as_str(), "text": app_src}
        ]
    }}});
    let _ = initialize_with_hierarchical(&client, Some(opts));
    let _ = receive_publications(&client, 2);

    let query_syms = |req_id: i32, q: &str| -> Vec<SymbolInformation> {
        send_request(
            &client,
            RequestId::from(req_id),
            WorkspaceSymbolRequest::METHOD,
            serde_json::to_value(WorkspaceSymbolParams {
                query: q.to_owned(),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .expect("ws sym params"),
        );
        let resp: Option<Vec<SymbolInformation>> = serde_json::from_value(
            receive_response(&client)
                .response_result
                .expect("ws sym result"),
        )
        .expect("parse ws sym");
        resp.unwrap_or_default()
    };

    // 1. CamelCase initials: `UP` matches `UserProfile`, `cS` matches `computeScore`.
    let up = query_syms(10, "UP");
    assert!(
        up.iter().any(|s| s.name == "UserProfile"),
        "expected `UP` CamelCase query to match UserProfile, got: {up:?}"
    );
    let cs = query_syms(11, "cS");
    assert!(
        cs.iter().any(|s| s.name == "computeScore"),
        "expected `cS` CamelCase query to match computeScore, got: {cs:?}"
    );

    // 2. Snake-case initials: `rp` matches `read_pair`.
    let rp = query_syms(12, "rp");
    assert!(
        rp.iter().any(|s| s.name == "read_pair"),
        "expected `rp` snake_case initials query to match read_pair, got: {rp:?}"
    );

    // 3. Qualified dot queries: `math.comp` -> `computeScore`, `UserProfile.gU` -> `greetUser`.
    let q_pkg = query_syms(13, "math.comp");
    assert_eq!(
        q_pkg.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
        vec!["computeScore"],
        "expected `math.comp` to match only math.computeScore, got: {q_pkg:?}"
    );
    let q_member = query_syms(14, "UserProfile.gU");
    assert_eq!(
        q_member.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
        vec!["greetUser"],
        "expected `UserProfile.gU` to match only UserProfile.greetUser, got: {q_member:?}"
    );

    // 4. Relevance ranking for `score`: exact `score` < prefix `scoreBonus` < substring `computeScore`.
    let ranked = query_syms(15, "score");
    let names: Vec<&str> = ranked.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        vec!["score", "scoreBonus", "computeScore"],
        "expected exact > prefix > substring ranking for `score`, got: {names:?}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_924_override_method_hover_inherits_super_interface_docs() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));

    let iface_uri: lsp_types::Uri = "file:///batch924_override_hover/src/api/greeter.ko"
        .parse()
        .expect("iface uri");
    let impl_uri: lsp_types::Uri = "file:///batch924_override_hover/src/app/worker.ko"
        .parse()
        .expect("impl uri");

    let iface_src = "\
package api

public interface Greeter {
    /**
     * Produces the canonical greeting score.
     */
    fun greet(): Int

    /**
     * Produces a secondary greeting tag.
     */
    fun tag(): Int
}
";
    let impl_src = "\
package app

import api.Greeter

public class Worker(val base: Int) : Greeter {
    public override fun greet(): Int {
        return this.base + 1
    }

    /**
     * Worker-specific custom tag implementation.
     */
    public override fun tag(): Int {
        return this.base + 2
    }
}

fun callSite(w: Worker): Int {
    return w.greet() + w.tag()
}
";
    let opts = serde_json::json!({"koven": {"sourceSet": {
        "schema": "koven.lsp.source-set",
        "version": 1,
        "roots": ["src"],
        "sources": [
            {"root": "src", "logicalPath": "api/greeter.ko", "uri": iface_uri.as_str(), "text": iface_src},
            {"root": "src", "logicalPath": "app/worker.ko", "uri": impl_uri.as_str(), "text": impl_src}
        ]
    }}});
    let _ = initialize_with_hierarchical(&client, Some(opts));
    let pubs = receive_publications(&client, 2);
    for p in &pubs {
        assert!(
            p.diagnostics.is_empty(),
            "diag {:?}: {:?}",
            p.uri,
            p.diagnostics
        );
    }

    let hover_at = |req_id: i32, needle: &str, col: u32| -> String {
        send_request(
            &client,
            RequestId::from(req_id),
            HoverRequest::METHOD,
            serde_json::to_value(HoverParams {
                text_document_position_params: TextDocumentPositionParams::new(
                    TextDocumentIdentifier::new(impl_uri.clone()),
                    pos_in(impl_src, needle, col),
                ),
                work_done_progress_params: Default::default(),
            })
            .expect("hover params"),
        );
        let h: Option<Hover> = serde_json::from_value(
            receive_response(&client)
                .response_result
                .expect("hover result"),
        )
        .expect("parse hover");
        let HoverContents::Markup(MarkupContent { value, .. }) = h
            .unwrap_or_else(|| panic!("expected hover at `{needle}`"))
            .contents
        else {
            panic!("expected markdown hover");
        };
        value
    };

    // 1. Undocumented override `greet` at call site inherits Greeter.greet KDoc + origin note.
    let call_greet = hover_at(20, "w.greet()", 3);
    assert!(
        call_greet.contains("Overrides `Greeter.greet`")
            && call_greet.contains("Produces the canonical greeting score."),
        "expected inherited Greeter.greet KDoc + override origin at call site, got:\n{call_greet}"
    );

    // 2. Undocumented override `greet` at declaration site also inherits KDoc + origin note.
    let decl_greet = hover_at(21, "override fun greet()", 14);
    assert!(
        decl_greet.contains("Overrides `Greeter.greet`")
            && decl_greet.contains("Produces the canonical greeting score."),
        "expected inherited Greeter.greet KDoc + override origin at decl site, got:\n{decl_greet}"
    );

    // 3. Documented override `tag` keeps its own KDoc AND shows `Overrides \`Greeter.tag\``.
    let call_tag = hover_at(22, "w.tag()", 3);
    assert!(
        call_tag.contains("Overrides `Greeter.tag`")
            && call_tag.contains("Worker-specific custom tag implementation.")
            && !call_tag.contains("Produces a secondary greeting tag."),
        "expected own KDoc + override origin without overwriting own docs, got:\n{call_tag}"
    );

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}

#[test]
fn spec_0392_925_document_symbol_nominal_detail_type_params_and_interfaces() {
    let (server, client) = Connection::memory();
    let server_thread = thread::spawn(|| run(server));
    let _ = initialize_with_hierarchical(&client, None);

    let uri: lsp_types::Uri = "file:///batch925_doc_sym_detail/main.ko"
        .parse()
        .expect("uri");
    let src = "\
interface Named {
    fun label(): Int
}

interface Boxed<T> {
    fun inspect(v: T): Int
}

class Holder<T>(val item: T) : Boxed<T>, Named {
    override fun inspect(v: T): Int {
        return 0
    }
    override fun label(): Int {
        return 1
    }
}

class Wrapper<T>(val value: T)

class Plain(val x: Int)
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
        RequestId::from(30_i32),
        DocumentSymbolRequest::METHOD,
        serde_json::to_value(DocumentSymbolParams {
            text_document: TextDocumentIdentifier::new(uri),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .expect("doc sym params"),
    );
    let resp: Option<DocumentSymbolResponse> = serde_json::from_value(
        receive_response(&client)
            .response_result
            .expect("doc sym result"),
    )
    .expect("parse doc sym");
    let Some(DocumentSymbolResponse::Nested(syms)) = resp else {
        panic!("expected Nested DocumentSymbolResponse");
    };
    let find_sym = |name: &str| -> &DocumentSymbol {
        syms.iter()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("missing DocumentSymbol `{name}` in {syms:?}"))
    };

    assert_eq!(find_sym("Boxed").detail.as_deref(), Some("<T>"));
    assert_eq!(
        find_sym("Holder").detail.as_deref(),
        Some("<T> : Boxed<T>, Named")
    );
    assert_eq!(find_sym("Wrapper").detail.as_deref(), Some("<T>"));
    assert_eq!(find_sym("Plain").detail.as_deref(), None);

    shutdown(&client);
    server_thread
        .join()
        .expect("server thread")
        .expect("clean exit");
}
