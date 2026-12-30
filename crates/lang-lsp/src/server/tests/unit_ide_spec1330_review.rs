//! SPEC-1330 分层复审回归：重构动作必须保持 Guide 语义，证明不了等价时不得提供。
//!
//! 负例不绑定动作标题，只断言“没有任何已提供的动作会产出这个错误改写”，
//! 这样同一位置的新旧重复动作都在约束范围内。

use super::unit_ide_pr837_review::{
    change_doc, initialize_server, open_doc, request_code_actions, shutdown_server, spawn_server,
    test_uri,
};
use super::*;
use crate::position_adapter::apply_content_changes;
use lsp_types::{
    DocumentChanges, OneOf, Range, TextDocumentContentChangeEvent, Uri, WorkspaceEdit,
};

/// 按 LSP 分行规则（含裸 CR）把源码中的 byte offset 换成 position。
fn position_at(text: &str, offset: usize) -> Position {
    let mut line = 0;
    let mut line_start = 0;
    let bytes = text.as_bytes();
    for index in 0..offset {
        let ends_line = bytes[index] == b'\n'
            || (bytes[index] == b'\r' && bytes.get(index + 1) != Some(&b'\n'));
        if ends_line {
            line += 1;
            line_start = index + 1;
        }
    }
    Position::new(line, text[line_start..offset].encode_utf16().count() as u32)
}

fn apply(text: &str, edit: &WorkspaceEdit) -> String {
    let mut edits: Vec<_> = match (&edit.changes, &edit.document_changes) {
        (Some(changes), _) => changes.values().flatten().cloned().collect(),
        (None, Some(DocumentChanges::Edits(documents))) => documents
            .iter()
            .flat_map(|document| &document.edits)
            .map(|edit| match edit {
                OneOf::Left(edit) => edit.clone(),
                OneOf::Right(edit) => edit.text_edit.clone(),
            })
            .collect(),
        other => panic!("unexpected workspace edit: {other:?}"),
    };
    // 从后往前逐条应用，前面的 range 不受影响。
    edits.sort_by_key(|edit| std::cmp::Reverse((edit.range.start, edit.range.end)));
    let changes: Vec<_> = edits
        .into_iter()
        .map(|edit| TextDocumentContentChangeEvent {
            range: Some(edit.range),
            range_length: None,
            text: edit.new_text,
        })
        .collect();
    apply_content_changes(text, &changes).expect("apply action edits")
}

struct Session {
    client: Connection,
    handle: thread::JoinHandle<()>,
    next_id: i32,
}

impl Session {
    fn start() -> Self {
        let (client, handle) = spawn_server();
        initialize_server(&client);
        Self {
            client,
            handle,
            next_id: 10,
        }
    }

    /// 打开零诊断源码，返回在 `needle` 处可用的 (标题, 应用后的源码)。
    fn rewrites(
        &mut self,
        source: &str,
        needle: &str,
        select: bool,
    ) -> (Uri, Vec<(String, String)>) {
        self.next_id += 1;
        let uri = test_uri(&format!("spec1330_{}.ko", self.next_id));
        let seed = open_doc(&self.client, &uri, source);
        assert!(
            seed.diagnostics.is_empty(),
            "seed must be clean:\n{source}\n{:?}",
            seed.diagnostics
        );
        let start = source.find(needle).expect("needle");
        let end = if select { start + needle.len() } else { start };
        let range = Range::new(position_at(source, start), position_at(source, end));
        let rewrites = request_code_actions(&self.client, self.next_id, &uri, range, None)
            .into_iter()
            .filter_map(|action| Some((action.title, apply(source, action.edit.as_ref()?))))
            .collect();
        (uri, rewrites)
    }

    fn shutdown(self) {
        shutdown_server(&self.client, self.handle);
    }
}

/// (用例, 源码, 光标或选区文本, 是否选区, 任何动作都不得产出的片段)
type Forbidden = (&'static str, &'static str, &'static str, bool, &'static str);

/// 逐例收集违例后一次性报告，便于看到同一缺陷的全部入口。
fn assert_never_rewritten(cases: &[Forbidden]) {
    let mut session = Session::start();
    let mut failures = Vec::new();
    for &(name, source, needle, select, forbidden) in cases {
        assert!(!source.contains(forbidden), "{name}: vacuous case");
        for (title, updated) in session.rewrites(source, needle, select).1 {
            if updated.contains(forbidden) {
                failures.push(format!("{name}: {title:?} produced {forbidden:?}"));
            }
        }
    }
    session.shutdown();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// (用例, 源码, 光标或选区文本, 是否选区, 标题, 期望片段)；应用后必须零诊断。
type Expected = (
    &'static str,
    &'static str,
    &'static str,
    bool,
    &'static str,
    &'static str,
);

fn assert_rewritten(cases: &[Expected]) {
    let mut session = Session::start();
    let mut failures = Vec::new();
    for &(name, source, needle, select, title, expected) in cases {
        let (uri, rewrites) = session.rewrites(source, needle, select);
        let Some((_, updated)) = rewrites.iter().find(|(found, _)| found == title) else {
            let titles: Vec<_> = rewrites.iter().map(|(found, _)| found).collect();
            failures.push(format!("{name}: missing {title:?}, got {titles:?}"));
            continue;
        };
        if !updated.contains(expected) {
            failures.push(format!("{name}: expected {expected:?} in:\n{updated}"));
        }
        let checked = change_doc(&session.client, &uri, 2, updated);
        if !checked.diagnostics.is_empty() {
            failures.push(format!("{name}: {:?}\n{updated}", checked.diagnostics));
        }
    }
    session.shutdown();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// 浮点有序比较在 NaN 上不能反转运算符。
#[test]
fn spec1330_negation_keeps_nan_ordering() {
    assert_never_rewritten(&[
        (
            "invert if",
            "fun f(x: Double): Int = if (x < 1.0) 1 else 2\n",
            "if (",
            false,
            "x >= 1.0",
        ),
        (
            "de morgan",
            "fun f(x: Double): Boolean = !(x < 1.0 && x > 0.0)\n",
            "&&",
            false,
            "x >= 1.0",
        ),
    ]);
}

/// `when` 转 `if`：分支体不能吞掉后续 `else`，落空路径与分支 join 规则也不能改变。
#[test]
fn spec1330_when_to_if_preserves_structure_and_typing() {
    assert_never_rewritten(&[
        (
            "dangling else",
            "fun f(a: Int, b: Boolean) {\n    when (a) {\n        1 -> if (b) println(\"inner\")\n        2 -> println(\"two\")\n        else -> println(\"else\")\n    }\n}\n",
            "when (a)",
            false,
            "if (b) println(\"inner\") else",
        ),
        (
            "exhaustive return",
            "enum class Color { Red, Green }\nfun f(c: Color): Int {\n    when (c) {\n        Color.Red -> return 1\n        Color.Green -> return 2\n    }\n}\n",
            "when (c)",
            false,
            "if (c == Color.Red)",
        ),
        (
            "mixed statement arms",
            "fun one(): Int = 1\nfun f(a: Int) {\n    when (a) {\n        1 -> one()\n        else -> println(\"x\")\n    }\n}\n",
            "when (a)",
            false,
            "if (a == 1)",
        ),
        (
            "value arms without else",
            "enum class Color { Red, Green }\nfun f(c: Color): Int = when (c) {\n    Color.Red -> 1\n    Color.Green -> 2\n}\n",
            "when (c)",
            false,
            "if (c == Color.Red)",
        ),
        (
            "non associative condition",
            "fun f(z: Boolean, a: Int, b: Int): Int = when (z) {\n    a == b -> 1\n    else -> 2\n}\n",
            "when (z)",
            false,
            "z == a == b",
        ),
    ]);
}

/// SPEC-1331：无 `else` 的 `when` 转成 `if` 后，不能取走外层 `if` 的 `else`。
#[test]
fn spec1331_when_to_if_never_takes_an_outer_else() {
    assert_never_rewritten(&[
        (
            "then branch",
            "fun f(p: Boolean, a: Int) {\n    if (p) when (a) {\n        1 -> println(\"one\")\n    } else println(\"outer\")\n}\n",
            "when (a)",
            false,
            "if (a == 1)",
        ),
        (
            "tail of an else-if chain in a then branch",
            "fun f(p: Boolean, q: Boolean, a: Int) {\n    if (p) if (q) println(\"q\") else when (a) {\n        1 -> println(\"one\")\n    } else println(\"outer\")\n}\n",
            "when (a)",
            false,
            "if (a == 1)",
        ),
    ]);
}

/// SPEC-1331：`else ->` 归外层 `when`，因此缺 `else` 的 `if` 可直接作为前一分支体。
#[test]
fn spec1331_when_if_conversions_keep_else_ownership() {
    assert_rewritten(&[
        (
            "arm if without else becomes a block",
            "fun f(a: Int, b: Boolean) {\n    when (a) {\n        1 -> if (b) println(\"inner\")\n        else -> println(\"else\")\n    }\n}\n",
            "when (a)",
            false,
            "Convert 'when' to 'if'",
            "if (a == 1) {\n        if (b) println(\"inner\")\n    } else {",
        ),
        (
            "nested when in front of the outer fallback",
            "fun f(a: Int, b: Int) {\n    when (a) {\n        1 -> when (b) {\n            2 -> println(\"inner\")\n        }\n        else -> println(\"else\")\n    }\n}\n",
            "when (b)",
            false,
            "Convert 'when' to 'if'",
            "}\n        else -> println(\"else\")",
        ),
        (
            "braced inner if becomes an arm body",
            "fun f(a: Boolean, b: Boolean) {\n    if (a) { if (b) println(\"inner\") } else println(\"else\")\n}\n",
            "if (a)",
            false,
            "Replace 'if' with 'when'",
            "a -> if (b) println(\"inner\")\n        else -> println(\"else\")",
        ),
    ]);
}

/// 无主体 `when` 不传播前驱条件的否定事实。
#[test]
fn spec1330_if_to_when_keeps_null_narrowing() {
    assert_never_rewritten(&[(
        "two way null check",
        "fun f(x: Int?): Int = if (x == null) 0 else x + 1\n",
        "if (x",
        false,
        "x == null -> 0",
    )]);
}

/// SPEC-1335 F4：提前退出的分支会收窄其后代码，`when` 不保证传播，有后续引用时不得转换。
#[test]
fn spec1335_if_to_when_keeps_early_exit_narrowing() {
    assert_never_rewritten(&[
        (
            "null guard",
            "fun f(s: String?): Unit {\n    if (s == null) return\n    println(s)\n}\n",
            "if (",
            false,
            "s == null -> return",
        ),
        (
            "negated type guard",
            "enum class S { A(n: Int), B }\nfun f(s: S): Int {\n    if (!(s is S.A)) { return 0 }\n    return s.n\n}\n",
            "if (",
            false,
            "!(s is S.A) ->",
        ),
        (
            "exiting else",
            "fun f(s: String?): Unit {\n    if (s != null) { println(\"x\") } else { return }\n    println(s)\n}\n",
            "if (",
            false,
            "s != null ->",
        ),
        (
            "else-if chain",
            "fun f(s: String?, n: Int): Unit {\n    if (s == null) { return } else if (n > 3) { println(\"b\") } else { println(\"c\") }\n    println(s)\n}\n",
            "if (",
            false,
            "s == null -> return",
        ),
        (
            "loop exit inside nested block",
            "fun f(s: String?): Unit {\n    while (true) {\n        if (s == null) { println(\"x\"); break }\n        println(s)\n        break\n    }\n}\n",
            "if (",
            false,
            "s == null ->",
        ),
        (
            "nested when statement",
            "fun f(s: String?, n: Int): Unit {\n    if (s == null) {\n        when {\n            n > 1 -> return\n            else -> return\n        }\n    }\n    println(s)\n}\n",
            "if (",
            false,
            "s == null ->",
        ),
        (
            "else holding an exiting when",
            "fun f(s: String?, n: Int): Unit {\n    if (s != null) { println(\"a\") } else { when (n) { 1 -> return\n else -> return } }\n    println(s)\n}\n",
            "if (",
            false,
            "s != null ->",
        ),
        (
            "initializer return",
            "fun f(s: String?, n: Int): Unit {\n    if (s == null) { val q: Int = return }\n    println(s)\n}\n",
            "if (",
            false,
            "s == null ->",
        ),
        (
            "argument return",
            "fun f(s: String?, n: Int): Unit {\n    if (s == null) { println(return) }\n    println(s)\n}\n",
            "if (",
            false,
            "s == null ->",
        ),
        (
            "initializer abort",
            "fun f(s: String?): Unit {\n    if (s == null) { val q: Int = error(\"x\") }\n    println(s)\n}\n",
            "if (",
            false,
            "s == null ->",
        ),
        (
            "argument abort",
            "fun f(s: String?): Unit {\n    if (s == null) { println(error(\"x\")) }\n    println(s)\n}\n",
            "if (",
            false,
            "s == null ->",
        ),
        (
            "endless loop",
            "fun f(s: String?): Unit {\n    if (s == null) { loop { } }\n    println(s)\n}\n",
            "if (",
            false,
            "s == null ->",
        ),
    ]);
}

/// 无主语 `when` 不在分支体内收窄条件测试过的名字；分支体依赖该收窄时不得转换。
#[test]
fn spec1335_if_to_when_keeps_own_branch_narrowing() {
    assert_never_rewritten(&[
        (
            "return value",
            "fun f(s: Int?): Int {\n    if (s != null) return s\n    return 0\n}\n",
            "if (",
            false,
            "s != null ->",
        ),
        (
            "conjunction",
            "fun f(s: Int?, n: Int): Int {\n    if (s != null && n > 1) return s\n    return 0\n}\n",
            "if (",
            false,
            "s != null && n > 1 ->",
        ),
        (
            "later conjunct",
            "fun f(s: Int?, n: Int): Int = if (n > 1 && s != null) s else 0\n",
            "if (",
            false,
            "n > 1 && s != null ->",
        ),
        (
            "interpolated",
            "fun f(s: Int?, n: Int): Unit {\n    if (s != null && n > 1) { println(\"${s + 1}\") }\n}\n",
            "if (",
            false,
            "s != null && n > 1 ->",
        ),
        (
            "grouped",
            "fun f(s: Int?): Int = if ((s != null)) s else 0\n",
            "if (",
            false,
            "(s != null) ->",
        ),
        (
            "negated",
            "fun f(s: Int?): Int = if (!(s == null)) s else 0\n",
            "if (",
            false,
            "!(s == null) ->",
        ),
        (
            "negated disjunction",
            "fun f(s: Int?, n: Int): Int = if (!(s == null || n > 1)) s else 0\n",
            "if (",
            false,
            "!(s == null || n > 1) ->",
        ),
        (
            "two names",
            "fun f(s: Int?, t: Int?): Int = if (s != null && t != null) s + t else 0\n",
            "if (",
            false,
            "s != null && t != null ->",
        ),
        (
            "type test",
            "enum class S { A(n: Int), B }\nclass P(val x: Int, val y: Int?)\nfun f(s: S): Int {\n    if (s is S.A) { return s.n }\n    return 0\n}\n",
            "if (",
            false,
            "s is S.A ->",
        ),
        (
            "member in body",
            "enum class S { A(n: Int), B }\nclass P(val x: Int, val y: Int?)\nfun f(p: P?): Int {\n    if (p != null && p.x > 1) { return p.x }\n    return 0\n}\n",
            "if (",
            false,
            "p != null && p.x > 1 ->",
        ),
        (
            "middle of a chain",
            "fun f(s: Int?, n: Int): Int {\n    return if (n > 3) 1 else if (s != null && n > 1) s else 0\n}\n",
            "if (",
            false,
            "s != null && n > 1 ->",
        ),
        (
            "this member",
            "enum class S {\n    A(n: Int), B;\n    fun g(): Unit {\n        if (this is A) { println(\"${this.n}\") }\n    }\n}\n",
            "if (",
            false,
            "this is A ->",
        ),
        (
            "bare payload under this",
            "enum class S {\n    A(n: Int), B;\n    fun g(): Unit {\n        if (this is S.A) { println(\"${n}\") }\n    }\n}\n",
            "if (",
            false,
            "this is S.A ->",
        ),
        (
            "grouped this",
            "enum class S {\n    A(n: Int), B;\n    fun g(): Unit {\n        if ((this) is A) { println(\"${this.n}\") }\n    }\n}\n",
            "if (",
            false,
            "(this) is A ->",
        ),
    ]);
    assert_rewritten(&[
        (
            "body does not use the name",
            "fun f(s: Int?): Int = if (s != null) 1 else 0\n",
            "if (",
            false,
            "Replace 'if' with 'when'",
            "s != null -> 1",
        ),
        (
            "conjunct inside the condition",
            "enum class S { A(n: Int), B }\nclass P(val x: Int, val y: Int?)\nfun f(p: P?): Unit {\n    if (p != null && p.x > 1) println(\"a\")\n}\n",
            "if (",
            false,
            "Replace 'if' with 'when'",
            "p != null && p.x > 1 -> println(\"a\")",
        ),
        (
            "call operand",
            "fun nx(): Int? = 1\nfun f(s: Int): Unit {\n    if (nx() == null) println(\"${s}\")\n}\n",
            "if (",
            false,
            "Replace 'if' with 'when'",
            "nx() == null -> println(\"${s}\")",
        ),
        (
            "field operand never narrows",
            "enum class S { A(n: Int), B }\nclass P(val x: Int, val y: Int?)\nfun f(p: P): Unit {\n    if (p.y == null) println(\"${p.x}\")\n}\n",
            "if (",
            false,
            "Replace 'if' with 'when'",
            "p.y == null -> println(\"${p.x}\")",
        ),
        (
            "shared subject keeps narrowing",
            "fun f(s: Int?): Int = if (s == null) 0 else if (s == 1) 5 else s + 1\n",
            "if (",
            false,
            "Convert 'if' to 'when'",
            "when (s) {",
        ),
        (
            "field of this never narrows",
            "class P(val x: Int, val y: Int?) {\n    fun g(): Unit {\n        if (this.y == null) println(\"${this.x}\")\n    }\n}\n",
            "if (",
            false,
            "Replace 'if' with 'when'",
            "this.y == null -> println(\"${this.x}\")",
        ),
    ]);
}

/// 没有提前退出，或其后不再引用被收窄的名字时，转换仍然可用。
#[test]
fn spec1335_if_to_when_stays_available_without_flow_narrowing() {
    let title = "Replace 'if' with 'when'";
    assert_rewritten(&[
        (
            "guarded name unused afterwards",
            "fun f(s: String?, n: Int): Unit {\n    if (s == null) return\n    println(\"${n}\")\n}\n",
            "if (",
            false,
            title,
            "s == null -> return",
        ),
        (
            "every branch completes",
            "fun f(s: String?): Boolean {\n    if (s == null) println(\"none\")\n    return s == null\n}\n",
            "if (",
            false,
            title,
            "s == null -> println(\"none\")",
        ),
        (
            "name reused in another function",
            "fun f(s: String?): Unit {\n    if (s == null) return\n}\nfun g(s: String): Unit {\n    println(s)\n}\n",
            "if (",
            false,
            title,
            "s == null -> return",
        ),
        (
            "return belongs to a nested lambda",
            "fun use(f: () -> Int): Unit { println(\"${f()}\") }\nfun f(s: String?): Boolean {\n    if (s == null) use({ return 1 })\n    return s == null\n}\n",
            "if (",
            false,
            title,
            "s == null -> use({ return 1 })",
        ),
    ]);
}

/// 内联不能改变求值次数、次序、析构时机或 abort 可达性。
#[test]
fn spec1330_inline_preserves_evaluation() {
    assert_never_rewritten(&[
        (
            "conditional branch",
            "fun next(): Int = 1\nfun use(x: Int) {}\nfun f(c: Boolean) {\n    val x = next()\n    if (c) {\n        use(x)\n    }\n}\n",
            "val x",
            false,
            "use(next())",
        ),
        (
            "short circuit",
            "fun next(): Int = 1\nfun f(c: Boolean): Boolean {\n    val x = next()\n    return c && x == 1\n}\n",
            "val x",
            false,
            "c && next() == 1",
        ),
        (
            "argument order",
            "fun next(): Int = 1\nfun other(): Int = 2\nfun two(a: Int, b: Int): Int = a\nfun f(): Int {\n    val x = next()\n    return two(other(), x)\n}\n",
            "val x",
            false,
            "two(other(), next())",
        ),
        (
            "deinit timing",
            "class Res {\n    deinit() {\n        println(\"drop\")\n    }\n}\nfun use(r: Res): Int = 1\nfun f(): Int {\n    val r = Res()\n    val x = use(r)\n    println(\"mid\")\n    return x\n}\n",
            "val r",
            false,
            "use(Res())",
        ),
        (
            "mutated receiver",
            "class Box(var v: Int) {\n    inout fun bump() { v = v + 1 }\n}\nfun f(inout b: Box): Int {\n    val o = b.v\n    b.bump()\n    return o\n}\n",
            "val o",
            false,
            "return b.v",
        ),
        (
            "division trap",
            "fun use(x: Int) {}\nfun f(a: Int, c: Boolean) {\n    val q = 1 / a\n    if (c) {\n        use(q)\n    }\n}\n",
            "val q",
            false,
            "use(1 / a)",
        ),
        (
            "overflow trap",
            "fun use(x: Int) {}\nfun f(a: Int, c: Boolean) {\n    val s = a + 1\n    if (c) {\n        use(s)\n    }\n}\n",
            "val s",
            false,
            "use(a + 1)",
        ),
        (
            "negation trap",
            "fun use(x: Int) {}\nfun f(a: Int, c: Boolean) {\n    val s = -a\n    if (c) {\n        use(s)\n    }\n}\n",
            "val s",
            false,
            "use(-a)",
        ),
        (
            "call past trap",
            "fun next(): Int = 1\nfun two(a: Int, b: Int): Int = a\nfun f(a: Int): Int {\n    val x = next()\n    return two(a + 1, x)\n}\n",
            "val x",
            false,
            "two(a + 1, next())",
        ),
        (
            "contextual long literal",
            "fun f(): Long {\n    val big: Long = 2000000000\n    return big * 2\n}\n",
            "val big",
            false,
            "2000000000 * 2",
        ),
        (
            "contextual nullable",
            "fun f(): Int {\n    val x: Int? = 5\n    return x ?: 1\n}\n",
            "val x",
            false,
            "5 ?: 1",
        ),
    ]);
}

/// 整数 `+ - *` 是 checked 算术：重排、重结合或提前求值都可能新增或消除 abort。
#[test]
fn spec1330_checked_arithmetic_is_not_reordered() {
    assert_never_rewritten(&[
        (
            "flip guarded multiplication",
            "fun f(d: Int): Boolean = d < 40000 && d * d < 100\n",
            "&&",
            false,
            "d * d < 100 && d < 40000",
        ),
        (
            "reassociate add",
            "fun f(a: Int, b: Int, c: Int): Int = a + (b + c)\n",
            "(b",
            false,
            "a + b + c",
        ),
        (
            "reassociate multiply",
            "fun f(a: Int, b: Int, c: Int): Int = a * (b * c)\n",
            "(b",
            false,
            "a * b * c",
        ),
        (
            "extract past call",
            "fun next(): Int = 1\nfun two(a: Int, b: Int): Int = a\nfun f(a: Int): Int {\n    return two(next(), a + 1)\n}\n",
            "a + 1",
            true,
            "val value = a + 1",
        ),
    ]);
}

/// 依赖上下文类型的初始化式不能脱离标注重新推断。
#[test]
fn spec1330_contextual_types_are_not_dropped() {
    assert_never_rewritten(&[
        (
            "if literal",
            "fun f(c: Boolean): Long {\n    val x: Long = if (c) 2000000000 else 1\n    return x + x\n}\n",
            "x: Long",
            false,
            "val x = ",
        ),
        (
            "when literal",
            "fun f(c: Boolean): Long {\n    val x: Long = when { c -> 2; else -> 1 }\n    return x\n}\n",
            "x: Long",
            false,
            "val x = ",
        ),
        (
            "list elements",
            "fun f(): Long {\n    val x: List<Long> = listOf(1, 2)\n    return x[0]\n}\n",
            "x: List",
            false,
            "val x = ",
        ),
        (
            "generic construction",
            "class Box<T>(val v: T)\nfun f(): Long {\n    val x: Box<Long> = Box(1)\n    return x.v\n}\n",
            "x: Box",
            false,
            "val x = ",
        ),
        (
            "nullable widening",
            "fun f(n: Int): Int {\n    val y: Int? = n\n    return y ?: 1\n}\n",
            "y: Int?",
            false,
            "val y = ",
        ),
        (
            "extract negative literal",
            "fun take(x: Long) {}\nfun f() {\n    take(-1)\n}\n",
            "-1",
            true,
            "val value = ",
        ),
        (
            "extract list",
            "fun take(own x: List<Long>) {}\nfun f() {\n    take(listOf(1, 2))\n}\n",
            "listOf(1, 2)",
            true,
            "val value = ",
        ),
    ]);
}

/// 尾 lambda 不能具名，它前面的实参因此也不能具名。
#[test]
fn spec1330_trailing_lambda_call_is_not_named() {
    assert_never_rewritten(&[(
        "trailing lambda",
        "fun ap(n: Int, block: (Int) -> Int): Int = block(n)\nfun f(): Int = ap(1) { x -> x + 1 }\n",
        "ap(1)",
        false,
        "n = 1",
    )]);
}

/// 改写后的 `a < b, c > (d)` 会被解析为带类型实参的泛型调用。
#[test]
fn spec1330_rewrites_do_not_form_generic_calls() {
    const PRELUDE_CALL: &str = "a < b, c > (d)";
    assert_never_rewritten(&[
        (
            "remove parentheses",
            "fun g(x: Boolean, y: Boolean): Boolean = x\nfun f(a: Int, b: Int, c: Int, d: Int): Boolean = g((a < b), c > (d))\n",
            "(a < b)",
            false,
            PRELUDE_CALL,
        ),
        (
            "flip",
            "fun g(x: Boolean, y: Boolean): Boolean = x\nfun f(a: Int, b: Int, c: Int, d: Int): Boolean = g(b > a, c > (d))\n",
            "> a",
            false,
            PRELUDE_CALL,
        ),
        (
            "de morgan",
            "fun g(x: Boolean, y: Boolean): Boolean = x\nfun f(p: Boolean, a: Int, b: Int, c: Int, d: Int): Boolean = g(!(p || a >= b), c > (d))\n",
            "||",
            false,
            PRELUDE_CALL,
        ),
        (
            "inline",
            "fun g(x: Boolean, y: Boolean): Boolean = x\nfun f(a: Int, b: Int, c: Int, d: Int): Boolean {\n    val lt = a < b\n    return g(lt, c > (d))\n}\n",
            "val lt",
            false,
            PRELUDE_CALL,
        ),
    ]);
}

/// 相邻片段拼接后不能凭空形成 `${` 插值起点。
#[test]
fn spec1330_interpolation_conversion_keeps_literal_dollar() {
    assert_never_rewritten(&[(
        "literal dollar brace",
        "fun f(s: String): String = \"$\" + \"{s}\" + s\n",
        "+ s",
        false,
        "\"${s}",
    )]);
}

/// 改写整段源码的动作要么保留用户注释，要么不提供。
#[test]
fn spec1330_restructuring_never_drops_comments() {
    let mut session = Session::start();
    let mut failures = Vec::new();
    for (name, source, needle) in [
        (
            "if chain between arms",
            "fun f(x: Int): Int {\n    return if (x > 1) {\n        1\n    }\n    // keep\n    else if (x > 0) {\n        2\n    } else {\n        3\n    }\n}\n",
            "if (x > 1)",
        ),
        (
            "if arm body",
            "fun f(x: Int): Int = if (x > 1) { 1 /* keep */ } else if (x > 0) { 2 } else { 3 }\n",
            "if (x > 1)",
        ),
        (
            "if shared subject",
            "fun f(x: Int): Int = if (x == /* keep */ 1) 1 else if (x == 2) 2 else 3\n",
            "if (x ==",
        ),
        (
            "when entries",
            "fun f(x: Int): Int = when (x) {\n    // keep\n    1 -> 1\n    else -> 2\n}\n",
            "when (x)",
        ),
        (
            "merge nested if",
            "fun f(a: Boolean, b: Boolean) {\n    if (a) {\n        // keep\n        if (b) {\n            println(\"x\")\n        }\n    }\n}\n",
            "if (a)",
        ),
        (
            "string concatenation",
            "fun f(s: String): String = \"a\" + /* keep */ s\n",
            "+ /*",
        ),
        (
            "de morgan",
            "fun f(a: Boolean, b: Boolean): Boolean = !(a /* keep */ && b)\n",
            "&& b",
        ),
    ] {
        for (title, updated) in session.rewrites(source, needle, false).1 {
            if !updated.contains("keep") {
                failures.push(format!("{name}: {title:?} dropped the comment"));
            }
        }
    }
    session.shutdown();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// 块注释里的裸 CR 合法，选区换算必须与服务端发布 position 的分行规则一致。
#[test]
fn spec1330_extract_uses_lsp_line_rules_after_bare_cr() {
    assert_rewritten(&[(
        "bare CR comment",
        "/* one\rtwo */\nfun use(x: Int) {}\nfun f(a: Int, b: Int) {\n    use(a * b)\n}\n",
        "a * b",
        true,
        "Extract local variable",
        "    val value = a * b\n    use(value)\n",
    )]);
}

/// 后缀补全把接收者原文放进 snippet 时，`$`、`}` 与 `\\` 不能被客户端当成占位符语法。
#[test]
fn spec1330_postfix_snippet_escapes_receiver_text() {
    let (client, server) = Connection::memory();
    let handle = thread::spawn(move || run(server).expect("server exit"));
    let request = |id: i32, method: &str, params: serde_json::Value| {
        client
            .sender
            .send(Message::Request(Request {
                id: RequestId::from(id),
                method: method.to_owned(),
                params,
            }))
            .expect("send request");
        match client.receiver.recv_timeout(TIMEOUT).expect("response") {
            Message::Response(response) => response.response_result.expect("result"),
            other => panic!("expected response, got {other:?}"),
        }
    };
    request(
        1,
        Initialize::METHOD,
        serde_json::json!({"capabilities": {"textDocument": {"completion": {
            "completionItem": {"snippetSupport": true}
        }}}}),
    );
    send_notification(&client, Initialized::METHOD, serde_json::json!({}));
    let source =
        "fun len(s: String): Int = 1\nfun f(s: String) {\n    len(\"$1 \\n ${s}\").val\n}\n";
    let uri = test_uri("spec1330_snippet.ko");
    open_doc(&client, &uri, source);
    let cursor = position_at(source, source.find(".val").expect("cursor") + 4);
    let items = request(
        2,
        "textDocument/completion",
        serde_json::json!({"textDocument": {"uri": uri.as_str()}, "position": cursor}),
    );
    let items = items
        .get("items")
        .unwrap_or(&items)
        .as_array()
        .expect("items");
    let postfix = items
        .iter()
        .find(|item| item["label"] == "val" && item["insertTextFormat"] == 2)
        .unwrap_or_else(|| panic!("missing postfix val: {items:?}"));
    assert_eq!(
        postfix["textEdit"]["newText"],
        "val ${1:value} = len(\"\\$1 \\\\n \\${s\\}\")"
    );
    shutdown_server(&client, handle);
}

/// 收紧守卫后，可证明等价的合法用例仍须提供。
#[test]
fn spec1330_provably_equivalent_rewrites_stay_available() {
    assert_rewritten(&[
        (
            "remove annotation of concrete call",
            "fun big(): Long = 1\nfun f(): Long {\n    val x: Long = big()\n    return x\n}\n",
            "x: Long",
            false,
            "Remove explicit type annotation",
            "val x = big()",
        ),
        (
            "remove annotation of typed arithmetic",
            "fun f(a: Long): Long {\n    val x: Long = a + 1\n    return x\n}\n",
            "x: Long",
            false,
            "Remove explicit type annotation",
            "val x = a + 1",
        ),
        (
            "remove annotation of default typed if",
            "fun f(c: Boolean): Int {\n    val x: Int = if (c) 2 else 1\n    return x\n}\n",
            "x: Int",
            false,
            "Remove explicit type annotation",
            "val x = if (c) 2 else 1",
        ),
        (
            "extract typed arithmetic",
            "fun take(x: Long) {}\nfun f(a: Long) {\n    take(a + 1)\n}\n",
            "a + 1",
            true,
            "Extract local variable",
            "val value = a + 1",
        ),
        (
            "name parenthesized lambda",
            "fun ap(n: Int, block: (Int) -> Int): Int = block(n)\nfun f(): Int = ap(1, { x -> x + 1 })\n",
            "ap(1,",
            false,
            "Add argument names to call",
            "ap(n = 1, block = { x -> x + 1 })",
        ),
        (
            "float operands may be flipped",
            "fun f(a: Double, b: Double): Boolean = a < 1.0 && b * b < 2.0\n",
            "&&",
            false,
            "Flip '&&'",
            "b * b < 2.0 && a < 1.0",
        ),
        (
            "statement when without else",
            "fun f(a: Int) {\n    when (a) {\n        1 -> println(\"one\")\n        2 -> println(\"two\")\n    }\n}\n",
            "when (a)",
            false,
            "Convert 'when' to 'if'",
            "else if (a == 2)",
        ),
        (
            "plain dollar text",
            "fun f(s: String): String = \"$\" + s\n",
            "+ s",
            false,
            "Convert string concatenation to interpolation",
            "\"$${s}\"",
        ),
    ]);
}
