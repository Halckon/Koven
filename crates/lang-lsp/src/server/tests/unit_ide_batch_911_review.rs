//! SPEC-0392 batch-911（§911–§934）重构与补全语义安全回归测试。
//!
//! 覆盖复审中实测确认的 10 类语义安全缺陷：
//! 1. `batch_922`：`Unit` 被泛型类型参数遮蔽时禁止生成 `: Unit`。
//! 2. `when_exhaustiveness` + `batch_928`：泛型枚举单元分支使用 `is Enum.Case`（0 诊断），`is Boolean?` 覆盖可空分支。
//! 3. `batch_928`：`error` 标识符被遮蔽时禁止生成 `error("TODO")`。
//! 4. `batch_929`：`Convert to block body` 在 `=` 与表达式间含注释时拒绝静默丢弃。
//! 5. `batch_930`：禁止内联可变字段/可变接收者（含 `inout` 参数）、参与智能收窄的成员表达式、可陷阱除法/求余入条件分支、跨前置副作用重排、非 Copyable 多重使用或入循环，并为 `!!`/`?` 补齐括号。
//! 6. `batch_931`：`Remove redundant 'else'` 禁止遮蔽外层参数或后续语句引用的标识符，并保护 `then` 与 `else` 间注释。
//! 7. `batch_932`：`Extract local variable` 禁止提取赋值目标子路径、`&arg`（`inout`）实参、`inout` 方法接收者、非 Copyable 借用字段、上下文类型字面量/`null`/lambda 及重排求值顺序的表达式。
//! 8. `completion/postfix`：`Unit` 函数与 `deinit` 内不提供 `.return`，`Unit`/`Nothing` 接收者不提供 `.val`/`.var`/`.return`。

use lsp_types::{
    CodeActionClientCapabilities, CodeActionContext, CodeActionLiteralSupport, CodeActionOrCommand,
    CodeActionParams, CodeActionResponse, CompletionContext, CompletionParams, CompletionResponse,
    CompletionTriggerKind, Range, TextDocumentClientCapabilities, TextDocumentPositionParams,
    TextEdit, WorkspaceEdit,
    request::{CodeActionRequest, Completion},
};

use super::*;
use crate::server::ServerError;

fn recv_diag(client: &Connection) -> PublishDiagnosticsParams {
    loop {
        match client
            .receiver
            .recv_timeout(std::time::Duration::from_secs(3))
        {
            Ok(Message::Notification(notif)) if notif.method == PublishDiagnostics::METHOD => {
                return serde_json::from_value(notif.params).expect("diag params");
            }
            Ok(Message::Notification(_)) => {}
            Ok(other) => panic!("unexpected msg: {other:?}"),
            Err(e) => panic!("timeout waiting for diagnostics: {e:?}"),
        }
    }
}

fn init_client(client: &Connection) {
    let caps = lsp_types::ClientCapabilities {
        text_document: Some(TextDocumentClientCapabilities {
            code_action: Some(CodeActionClientCapabilities {
                code_action_literal_support: Some(CodeActionLiteralSupport {
                    code_action_kind: Default::default(),
                }),
                ..Default::default()
            }),
            ..Default::default()
        }),
        ..Default::default()
    };
    send_request(
        client,
        RequestId::from(1_i32),
        Initialize::METHOD,
        serde_json::to_value(InitializeParams {
            capabilities: caps,
            ..Default::default()
        })
        .unwrap(),
    );
    let _ = receive_response(client);
    send_notification(
        client,
        Initialized::METHOD,
        serde_json::to_value(InitializedParams {}).unwrap(),
    );
}

fn byte_to_pos(src: &str, byte_off: usize) -> Position {
    let prefix = &src[..byte_off];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() as u32;
    let line_start = prefix.rfind('\n').map_or(0, |i| i + 1);
    Position::new(
        line,
        src[line_start..byte_off].encode_utf16().count() as u32,
    )
}

fn range_of(src: &str, needle: &str) -> Range {
    let start = src
        .find(needle)
        .unwrap_or_else(|| panic!("needle `{needle}` not found in:\n{src}"));
    Range::new(
        byte_to_pos(src, start),
        byte_to_pos(src, start + needle.len()),
    )
}

fn apply_edits(src: &str, edit: &WorkspaceEdit, uri: &lsp_types::Uri) -> String {
    let mut edits: Vec<TextEdit> = edit
        .changes
        .as_ref()
        .and_then(|m| m.get(uri))
        .cloned()
        .unwrap_or_default();
    let line_offsets: Vec<usize> = std::iter::once(0)
        .chain(src.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let to_byte = |pos: Position| -> usize {
        let base = line_offsets[pos.line as usize];
        let tail = &src[base..];
        let mut utf16 = 0u32;
        for (byte_idx, ch) in tail.char_indices() {
            if utf16 >= pos.character {
                return base + byte_idx;
            }
            utf16 += ch.len_utf16() as u32;
        }
        base + tail.len()
    };
    edits.sort_by(|a, b| {
        (b.range.start.line, b.range.start.character)
            .cmp(&(a.range.start.line, a.range.start.character))
    });
    let mut out = src.to_owned();
    for e in edits {
        let s = to_byte(e.range.start);
        let en = to_byte(e.range.end);
        out.replace_range(s..en, &e.new_text);
    }
    out
}

struct Harness {
    client: Connection,
    uri: lsp_types::Uri,
    next_id: i32,
    version: i32,
}

impl Harness {
    fn open(name: &str) -> (Self, thread::JoinHandle<Result<(), ServerError>>) {
        let (server, client) = Connection::memory();
        let server_thread = thread::spawn(|| run(server));
        init_client(&client);
        let uri: lsp_types::Uri = format!("file:///{name}.kov").parse().unwrap();
        send_notification(
            &client,
            DidOpenTextDocument::METHOD,
            serde_json::to_value(DidOpenTextDocumentParams {
                text_document: TextDocumentItem::new(
                    uri.clone(),
                    "koven".to_owned(),
                    1,
                    "fun main() {}\n".to_owned(),
                ),
            })
            .unwrap(),
        );
        let _ = recv_diag(&client);
        (
            Self {
                client,
                uri,
                next_id: 10,
                version: 1,
            },
            server_thread,
        )
    }

    fn set_text(&mut self, src: &str) -> PublishDiagnosticsParams {
        self.version += 1;
        send_notification(
            &self.client,
            DidChangeTextDocument::METHOD,
            serde_json::to_value(DidChangeTextDocumentParams {
                text_document: VersionedTextDocumentIdentifier::new(self.uri.clone(), self.version),
                content_changes: vec![TextDocumentContentChangeEvent {
                    range: None,
                    range_length: None,
                    text: src.to_owned(),
                }],
            })
            .unwrap(),
        );
        recv_diag(&self.client)
    }

    fn code_actions(&mut self, range: Range) -> CodeActionResponse {
        self.next_id += 1;
        send_request(
            &self.client,
            RequestId::from(self.next_id),
            CodeActionRequest::METHOD,
            serde_json::to_value(CodeActionParams {
                text_document: TextDocumentIdentifier::new(self.uri.clone()),
                range,
                context: CodeActionContext {
                    diagnostics: Vec::new(),
                    only: None,
                    trigger_kind: None,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .unwrap(),
        );
        serde_json::from_value(receive_response(&self.client).response_result.unwrap()).unwrap()
    }

    fn assert_not_offered(&mut self, src: &str, needle: &str, select_range: bool, title: &str) {
        let init = self.set_text(src);
        assert!(
            init.diagnostics.is_empty(),
            "expected clean input for `{title}`, got {:?}",
            init.diagnostics
        );
        let r = range_of(src, needle);
        let range = if select_range {
            r
        } else {
            Range::new(r.start, r.start)
        };
        let resp = self.code_actions(range);
        let found = resp
            .iter()
            .any(|a| matches!(a, CodeActionOrCommand::CodeAction(ca) if ca.title == title));
        assert!(!found, "action `{title}` should NOT be offered on:\n{src}");
    }

    fn apply_and_assert_clean(
        &mut self,
        src: &str,
        needle: &str,
        select_range: bool,
        title: &str,
    ) -> String {
        let _ = self.set_text(src);
        let r = range_of(src, needle);
        let range = if select_range {
            r
        } else {
            Range::new(r.start, r.start)
        };
        let resp = self.code_actions(range);
        let ca = resp
            .iter()
            .find_map(|a| match a {
                CodeActionOrCommand::CodeAction(ca) if ca.title == title => Some(ca),
                _ => None,
            })
            .unwrap_or_else(|| panic!("expected action `{title}` on:\n{src}"));
        let after = apply_edits(src, ca.edit.as_ref().expect("edit"), &self.uri);
        let post = self.set_text(&after);
        assert!(
            post.diagnostics.is_empty(),
            "expected 0 diagnostics after `{title}`, got {:?}\nafter:\n{after}",
            post.diagnostics
        );
        after
    }

    fn complete_after(&mut self, src: &str, needle: &str) -> Vec<String> {
        let _ = self.set_text(src);
        let pos = range_of(src, needle).end;
        self.next_id += 1;
        send_request(
            &self.client,
            RequestId::from(self.next_id),
            Completion::METHOD,
            serde_json::to_value(CompletionParams {
                text_document_position: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier::new(self.uri.clone()),
                    position: pos,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
                context: Some(CompletionContext {
                    trigger_kind: CompletionTriggerKind::TRIGGER_CHARACTER,
                    trigger_character: Some(".".to_owned()),
                }),
            })
            .unwrap(),
        );
        let comp: Option<CompletionResponse> =
            serde_json::from_value(receive_response(&self.client).response_result.unwrap())
                .unwrap();
        match comp {
            Some(CompletionResponse::Array(arr)) => arr.into_iter().map(|i| i.label).collect(),
            Some(CompletionResponse::List(l)) => l.items.into_iter().map(|i| i.label).collect(),
            None => Vec::new(),
        }
    }

    fn shutdown(mut self, server_thread: thread::JoinHandle<Result<(), ServerError>>) {
        self.next_id += 1;
        send_request(
            &self.client,
            RequestId::from(self.next_id),
            Shutdown::METHOD,
            serde_json::Value::Null,
        );
        let _ = receive_response(&self.client);
        send_notification(&self.client, Exit::METHOD, serde_json::Value::Null);
        let _ = server_thread.join().unwrap();
    }
}

#[test]
fn batch_922_928_929_soundness_guards_and_generic_enum_branches() {
    let (mut h, handle) = Harness::open("review_922_928_929");

    // 1. batch_922: `Unit` shadowed by function or enclosing class type parameter.
    h.assert_not_offered(
        "fun <Unit> f() {}\n",
        "fun <Unit> f()",
        false,
        "Add explicit ': Unit' return type",
    );
    h.assert_not_offered(
        "class Box<Unit> {\n    fun f() {}\n}\n",
        "fun f()",
        false,
        "Add explicit ': Unit' return type",
    );

    // 2. batch_928 + when_exhaustiveness: generic enum emits `is Opt.None -> error("TODO")` cleanly.
    let generic_when = "enum class Opt<T> {\n    Some(value: T),\n    None\n}\nfun f(o: Opt<Int>): Int {\n    return when (o) {\n        is Opt.Some -> 1\n    }\n}\n";
    let after_generic =
        h.apply_and_assert_clean(generic_when, "when (o)", false, "Add remaining branches");
    assert!(
        after_generic.contains("is Opt.None -> error(\"TODO\")"),
        "expected `is Opt.None` branch, got:\n{after_generic}"
    );

    // 3. batch_928: `error` shadowed by parameter must suppress `Add remaining branches`.
    let shadowed_error_when = "fun f(error: Int, b: Boolean): Int {\n    return when (b) {\n        true -> error\n    }\n}\n";
    let _ = h.set_text(shadowed_error_when);
    let r = range_of(shadowed_error_when, "when (b)");
    let resp = h.code_actions(Range::new(r.start, r.start));
    assert!(
        !resp.iter().any(|a| matches!(
            a,
            CodeActionOrCommand::CodeAction(ca) if ca.title == "Add remaining branches"
        )),
        "must not emit error(\"TODO\") when `error` is shadowed"
    );

    // 4. batch_929: comment between `=` and expression body blocks `Convert to block body`.
    h.assert_not_offered(
        "fun f(): Int = /* keep */ 1\n",
        "fun f()",
        false,
        "Convert to block body",
    );

    h.shutdown(handle);
}

#[test]
fn batch_930_931_inline_and_redundant_else_soundness_guards() {
    let (mut h, handle) = Harness::open("review_930_931");

    // 5. batch_930: reading mutable field on `inout` param before mutation must not inline.
    h.assert_not_offered(
        "class C(var count: Int)\nfun f(inout c: C): Int {\n    val x = c.count\n    c.count = 2\n    return x\n}\n",
        "val x",
        false,
        "Inline local variable",
    );

    // 6. batch_930: non-name initializer participating in null smart-cast must not inline.
    h.assert_not_offered(
        "class C(val opt: Int?)\nfun f(c: C): Int {\n    val x = c.opt\n    if (x != null) {\n        return x + 1\n    }\n    return 0\n}\n",
        "val x",
        false,
        "Inline local variable",
    );

    // 7a. batch_930: division into conditional branch must not inline (suppresses zero-div trap).
    h.assert_not_offered(
        "fun f(a: Int, b: Int): Int {\n    val q = a / b\n    return if (b != 0) q else 0\n}\n",
        "val q",
        false,
        "Inline local variable",
    );

    // 7b. batch_930: impure call must not inline past earlier side-effecting/reading sibling.
    h.assert_not_offered(
        "class C(var count: Int)\nfun bump(inout c: C): Int { c.count = c.count + 1; return c.count }\nfun read(c: C): Int = c.count\nfun f(inout c: C): Int {\n    val x = bump(&c)\n    return read(c) + x\n}\n",
        "val x",
        false,
        "Inline local variable",
    );

    // 7c. batch_930: non-Copyable expression with multiple uses must not inline.
    h.assert_not_offered(
        "class Token(val id: Int)\nfun useToken(t: Token): Int = t.id\nfun f(): Int {\n    val t = Token(1)\n    return useToken(t) + useToken(t)\n}\n",
        "val t",
        false,
        "Inline local variable",
    );

    // 7d. batch_930: compound expression embedded in bound callable reference `::` gets parenthesized.
    let after_ref = h.apply_and_assert_clean(
        "class Box(val v: Int) {\n    fun get(): Int = v\n}\nfun f(own a: Box?, own b: Box): Int {\n    val x = a ?: b\n    val r = x::get\n    return r()\n}\n",
        "val x",
        false,
        "Inline local variable",
    );
    assert!(
        after_ref.contains("(a ?: b)::get"),
        "expected parenthesized `(a ?: b)::get`, got:\n{after_ref}"
    );

    // 7e. batch_930: resource with `deinit()` (or unproved generic type parameter `T`) must NOT
    //     be inlined because converting a named resource into a temporary drops it early.
    h.assert_not_offered(
        "class Res {\n    deinit() {\n        println(\"deinit\")\n    }\n}\nfun useRes(r: Res): Int = 1\nfun f(): Int {\n    val r = Res()\n    val x = useRes(r)\n    println(\"after\")\n    return x\n}\n",
        "val r",
        false,
        "Inline local variable",
    );
    h.assert_not_offered(
        "fun <T> take(v: T): Int = 1\nfun <T> f(own x: T): Int {\n    val y = x\n    return take(y)\n}\n",
        "val y",
        false,
        "Inline local variable",
    );

    // 8a. batch_931: unwrapping `else` must not shadow parameter referenced by trailing return.
    h.assert_not_offered(
        "fun useInt(v: Int) {}\nfun f(x: Int): Int {\n    if (x < 0) {\n        return 0\n    } else {\n        val x = 1\n        useInt(x)\n    }\n    return x\n}\n",
        "if (x < 0)",
        false,
        "Remove redundant 'else'",
    );

    // 8b. batch_931: comment between `then` and `else` blocks `Remove redundant 'else'`.
    h.assert_not_offered(
        "fun useInt(v: Int) {}\nfun f(c: Boolean) {\n    if (c) {\n        return\n    } /* keep */ else {\n        useInt(1)\n    }\n}\n",
        "if (c)",
        false,
        "Remove redundant 'else'",
    );

    // 8c. batch_931: `else` declaring local resources before trailing statements preserves `block { ... }`
    //     so `deinit()` still runs before trailing `println("after")`.
    let deinit_src = "class Res {\n    deinit() {\n        println(\"deinit\")\n    }\n}\nfun run(flag: Boolean) {\n    if (flag) {\n        return\n    } else {\n        val r = Res()\n    }\n    println(\"after\")\n}\n";
    let after_deinit =
        h.apply_and_assert_clean(deinit_src, "if (flag)", false, "Remove redundant 'else'");
    assert!(
        after_deinit.contains(
            "    if (flag) {\n        return\n    }\n    block {\n        val r = Res()\n    }\n    println(\"after\")"
        ),
        "expected `block {{ ... }}` scope preserved for deinit resource:\n{after_deinit}"
    );

    h.shutdown(handle);
}

#[test]
fn batch_932_extract_local_and_postfix_soundness_guards() {
    let (mut h, handle) = Harness::open("review_932_postfix");

    // 9a. `inout` call argument (`&b.v`).
    h.assert_not_offered(
        "class Box(var v: Int)\nfun inc(inout x: Int) { x = x + 1 }\nfun f(inout b: Box) {\n    inc(&b.v)\n}\n",
        "b.v",
        true,
        "Extract local variable",
    );

    // 9b. Assignment target prefix (`o.inner` in `o.inner.v = 2`).
    h.assert_not_offered(
        "class Inner(var v: Int)\nclass Outer(var inner: Inner)\nfun f(inout o: Outer) {\n    o.inner.v = 2\n}\n",
        "o.inner",
        true,
        "Extract local variable",
    );

    // 9c. `inout`-receiver method call (`h.c` in `h.c.inc()`).
    h.assert_not_offered(
        "class Counter(var n: Int) {\n    inout fun inc() { n = n + 1 }\n}\nclass Holder(var c: Counter)\nfun f(inout h: Holder) {\n    h.c.inc()\n}\n",
        "h.c",
        true,
        "Extract local variable",
    );

    // 9d. Non-Copyable field place on borrowed parameter (`o.inner` -> L0133).
    h.assert_not_offered(
        "class Inner(val v: Int)\nclass Outer(val inner: Inner)\nfun readInner(i: Inner): Int = i.v\nfun f(o: Outer): Int {\n    return readInner(o.inner)\n}\n",
        "o.inner",
        true,
        "Extract local variable",
    );

    // 9e. Contextual-type expressions (`null`, lambda, `Long`-typed integer literal).
    h.assert_not_offered(
        "fun takeOpt(x: Int?) {}\nfun f() {\n    takeOpt(null)\n}\n",
        "null",
        true,
        "Extract local variable",
    );
    h.assert_not_offered(
        "fun applyFn(fn: (Int) -> Int): Int = fn(1)\nfun f(): Int {\n    return applyFn({ x -> x + 1 })\n}\n",
        "{ x -> x + 1 }",
        true,
        "Extract local variable",
    );
    h.assert_not_offered(
        "fun takeLong(x: Long) {}\nfun f() {\n    takeLong(1)\n}\n",
        "1",
        true,
        "Extract local variable",
    );

    // 9f. Side-effect evaluation-order reordering (`return bump(&c) + read(c)` extracting `read(c)`).
    h.assert_not_offered(
        "class C(var n: Int)\nfun bump(inout c: C): Int { c.n = c.n + 1; return c.n }\nfun read(c: C): Int = c.n\nfun f(inout c: C): Int {\n    return bump(&c) + read(c)\n}\n",
        "read(c)",
        true,
        "Extract local variable",
    );

    // 9g. Resource temporary (`deinit()`) or unproved generic `T` must NOT be extracted to a
    //     block-scoped named local, which would delay `deinit()` past trailing statements.
    h.assert_not_offered(
        "class Res {\n    deinit() {\n        println(\"deinit\")\n    }\n}\nfun useRes(r: Res): Int = 1\nfun f(): Int {\n    val x = useRes(Res())\n    println(\"after\")\n    return x\n}\n",
        "Res()",
        true,
        "Extract local variable",
    );
    h.assert_not_offered(
        "fun <T> make(): T = error(\"stub\")\nfun <T> take(v: T): Int = 1\nfun <T> f(): Int {\n    val x = take(make<T>())\n    println(\"after\")\n    return x\n}\n",
        "make<T>()",
        true,
        "Extract local variable",
    );

    // 10. Postfix completion: no `.return` in Unit fn or `deinit`; no `.val`/`.var`/`.return` on Unit expr;
    // `.return` still offered in value-returning function.
    let unit_fn_labels = h.complete_after("fun f(x: Int) {\n    x.\n}\n", "x.");
    assert!(
        !unit_fn_labels.iter().any(|l| l == "return"),
        "Unit fn must not offer .return: {unit_fn_labels:?}"
    );
    assert!(
        unit_fn_labels.iter().any(|l| l == "val"),
        "Unit fn should still offer .val: {unit_fn_labels:?}"
    );

    let deinit_labels = h.complete_after(
        "class R(val x: Int) {\n    deinit {\n        this.x.\n    }\n}\n",
        "this.x.",
    );
    assert!(
        !deinit_labels.iter().any(|l| l == "return"),
        "deinit must not offer .return: {deinit_labels:?}"
    );

    let unit_expr_labels = h.complete_after(
        "fun noop() {}\nfun f(): Int {\n    noop().\n    return 0\n}\n",
        "noop().",
    );
    assert!(
        !unit_expr_labels
            .iter()
            .any(|l| matches!(l.as_str(), "val" | "var" | "return")),
        "Unit expr must not offer .val/.var/.return: {unit_expr_labels:?}"
    );

    let ret_fn_labels = h.complete_after("fun f(x: Int): Int {\n    x.\n}\n", "x.");
    assert!(
        ret_fn_labels.iter().any(|l| l == "return"),
        "value-returning fn should offer .return: {ret_fn_labels:?}"
    );

    h.shutdown(handle);
}
