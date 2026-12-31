//! 汇合之后调用不返回的函数，以及分支内借用后提前退出（SPEC-1564）。
use super::element_place_internal_errors::run_single_and_project;
use super::*;

/// 两种入口都以约定状态退出；`exitProcess` 直接结束进程，不析构仍存活的对象。
fn assert_exits(program: &str, status: i32, stdout: &[u8], stderr: &str) {
    for output in run_single_and_project("run", program) {
        assert_eq!(output.status.code(), Some(status), "{output:?}");
        assert_eq!(output.stdout, stdout, "{output:?}");
        assert_eq!(String::from_utf8_lossy(&output.stderr), stderr);
    }
}

/// 真实程序的五种原样写法：分支选出文字后拼接、写标准错误、算出退出码，再调用不返回的函数。
#[test]
fn a_joined_value_reaches_a_call_that_never_returns() {
    const FAIL: &str = "import koven.io.*\nimport koven.system.exitProcess\nfun fail(message: String): Nothing { println(message)\n    exitProcess(2) }\n";
    assert_exits(
        &format!(
            r#"{FAIL}fun report(kind: IoErrorKind, plain: Boolean): Nothing {{
    val detail = when (kind) {{
        IoErrorKind.NotFound -> "missing"
        IoErrorKind.PermissionDenied -> "denied"
        else -> "other"
    }}
    if (plain) fail("plain")
    fail("open: " + detail)
}}
fun main(args: Array<String>) {{ report(IoErrorKind.NotFound, args.size > 0) }}
"#
        ),
        2,
        b"open: missing\n",
        "",
    );
    assert_exits(
        r#"import koven.io.*
import koven.system.exitProcess
fun usage(message: String): Nothing {
    val prefix = if (message == "") "" else message + "\n"
    val written = stderr.write(prefix + "usage\n")
    if (written is Err || message != "") exitProcess(2)
    exitProcess(0)
}
fun main(args: Array<String>) {
    if (args.size > 0) usage("")
    usage("bad")
}
"#,
        2,
        b"",
        "bad\nusage\n",
    );
    assert_exits(
        r#"import koven.io.stderr
import koven.system.exitProcess
fun fail(message: String, flag: Boolean): Nothing {
    val detail = if (flag) "error: " + message else ""
    val result = stderr.write(detail + message)
    if (result is Err) exitProcess(2)
    exitProcess(1)
}
fun main(args: Array<String>) { fail("invalid\n", args.size == 0) }
"#,
        1,
        b"",
        "error: invalid\ninvalid\n",
    );
    assert_exits(
        r#"import koven.system.exitProcess
fun main(args: Array<String>) {
    var count = ""
    var unit = ""
    if (args.size > 0) {
        count = if (args.size == 1) "one" else "many"
        unit = if (args.size == 1) "argument" else "arguments"
    } else {
        count = "no"
        unit = "arguments"
    }
    println(count)
    println(unit)
    exitProcess(1)
}
"#,
        1,
        b"no\narguments\n",
        "",
    );
    assert_exits(
        r#"import koven.system.exitProcess
fun fail(s: String, n: Int): Nothing { println(s)
    exitProcess(n) }
fun main() { fail("x", 1 + 1) }
"#,
        2,
        b"x\n",
        "",
    );
}

const VALUES: &str = r#"import koven.system.exitProcess
class V(val text: String) { deinit() { println("~" + this.text) } }
fun fail(a: String, b: String): Nothing { println(a + b)
    exitProcess(2) }
fun hold(a: V, n: Int): Nothing { println(a.text)
    exitProcess(n) }
fun first(a: List<String>, n: Int): Nothing { println(a[0])
    exitProcess(n) }
fun shared(a: Rc<V>, n: Int): Nothing { println(a.value.text)
    exitProcess(n) }
fun make(s: String): V { println("make")
    return V(s.clone()) }
fun main(args: Array<String>) {
    val c = args.size == 0
"#;

/// 前一个实参是临时值，后一个实参要经过分支、除法检查或空值选择；临时值只求值一次。
#[test]
fn a_temporary_argument_waits_for_a_later_joined_argument() {
    for (body, status, stdout) in [
        ("fail(\"x\" + \"y\", if (c) \"a\" else \"b\")", 2, "xya\n"),
        (
            "fail(\"x${args.size}\", if (c) \"a\" else \"b\")",
            2,
            "x0a\n",
        ),
        (
            "fail(\"x\" + \"y\", (7 / (args.size + 1)).toString())",
            2,
            "xy7\n",
        ),
        (
            "val s: String? = if (c) null else \"s\"\n    fail(\"x\" + \"y\", s ?: \"d\")",
            2,
            "xyd\n",
        ),
        (
            "fail(\"x\" + \"y\", when (args.size) { 0 -> \"z\"; else -> \"m\" })",
            2,
            "xyz\n",
        ),
        (
            "fail(\"a\" + \"b\", if (c) \"1\" else fail(\"c\" + \"d\", if (args.size > 3) \"x\" else \"y\"))",
            2,
            "ab1\n",
        ),
        ("hold(make(\"v\"), if (c) 3 else 4)", 3, "make\nv\n"),
        ("hold(make(\"v\"), args.size + 3)", 3, "make\nv\n"),
        ("first(listOf(\"x\" + \"y\"), if (c) 3 else 4)", 3, "xy\n"),
        ("shared(Rc(make(\"r\")), if (c) 3 else 4)", 3, "make\nr\n"),
        (
            "fail(make(\"m\").text, if (c) \"a\" else \"b\")",
            2,
            "make\nma\n",
        ),
        ("fail(make(\"m\").text, \"a\")", 2, "make\nma\n"),
        (
            "val v = V(\"n\")\n    fail(v.text, if (c) \"a\" else \"b\")",
            2,
            "na\n",
        ),
    ] {
        assert_exits(
            &format!("{VALUES}    {body}\n}}\n"),
            status,
            stdout.as_bytes(),
            "",
        );
    }
}

/// 循环中途退出：先前各轮的对象照常析构，退出那一轮和外层的对象不析构。
#[test]
fn leaving_the_process_inside_a_loop_keeps_earlier_cleanup() {
    assert_exits(
        &format!(
            r#"{VALUES}    val v = V("lp")
    for (i in 0..3) {{
        val w = V("w" + i.toString())
        if (i == 2) {{ hold(w, if (c) 3 else 4) }}
        println(v.text + w.text)
    }}
    println("end")
}}
"#
        ),
        3,
        b"lpw0\n~w0\nlpw1\n~w1\nw2\n",
        "",
    );
}

/// 分支里 `borrow val` 后返回，别的路径继续用 `?`：借用只属于那条分支，对象只析构一次。
#[test]
fn a_branch_borrow_ends_before_a_later_propagation() {
    for branch in [
        "if (node.items.size > 0) { borrow val items = node.items\n        return Ok(items.size) }",
        "if (node.items.size > 0) { borrow val items = node.items\n        val s = items.size\n        println(\"s\")\n        return Ok(s) }",
        "if (node.items.size == 0) { println(\"0\") } else { borrow val items = node.items\n        return Ok(items.size) }",
        "if (node.items.size > 0) { borrow val m = node\n        return Ok(m.items.size) }",
        "if (node.items.size > 0) { borrow val items = node.items\n        val q = read(items.size)?\n        return Ok(q) }",
        "for (i in 0..0) { if (node.items.size > 0) { borrow val items = node.items\n        return Ok(items.size) } }",
        "when (node.items.size) { 0 -> println(\"0\"); else -> { borrow val items = node.items\n        return Ok(items.size) } }",
    ] {
        let extra = if branch.contains("println(\"s\")") {
            "s\n"
        } else {
            ""
        };
        let zero = if branch.contains("println(\"0\")") {
            "0\n"
        } else {
            ""
        };
        assert_both_native_entries(
            &format!(
                r#"class Node(val items: MutableList<Int>, val name: String) {{ deinit() {{ println("~" + this.name) }} }}
fun read(n: Int): Result<Int, Int> = if (n < 9) Ok(n) else Err(n)
fun collect(node: Node, k: Int): Result<Int, Int> {{
    val kept = Node(mutableListOf(k), "kept")
    {branch}
    val n = read(k)?
    println("kept ${{kept.items[0]}}")
    return Ok(n)
}}
fun show(node: Node, k: Int): Unit {{
    val r = collect(node, k)
    if (r is Ok) println("ok ${{r.success}}") else println("err")
}}
fun main() {{
    show(Node(mutableListOf(1, 2, 3), "a"), 4)
    show(Node(mutableListOf<Int>(), "b"), 4)
    show(Node(mutableListOf<Int>(), "c"), 9)
}}
"#
            ),
            format!(
                "{extra}~kept\nok 3\n~a\n{zero}kept 4\n~kept\nok 4\n~b\n{zero}~kept\nerr\n~c\n"
            )
            .as_bytes(),
        );
    }
}
