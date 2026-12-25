//! SPEC-1333：MoveOnly 容器元素作比较、`+` 与插值的操作数时按共享借用读取。
//!
//! 每个程序走单文件与 `package app` 两个入口；期望输出同时约束求值顺序、求值次数与析构次数。
use super::*;

/// 四种容器、六个比较、`+` 与插值的左右两侧及分组括号；反复读取证明容器未被移走。
const KINDS: (&str, &str, &[u8]) = (
    "kinds",
    r##"import koven.algorithms.*
fun viewed(view: View<String>, s: String) {
    println("${view[0]}")
    println("${view[0] == s}")
    println("${s != view[1]}")
    println(view[1] + "!")
}
// 含 `borrow val` 视图的函数体尚不支持其他二元运算，故单独成函数。
fun borrowed() {
    val list = listOf("a", "b")
    borrow val part = take(list, 2)
    viewed(part, "a")
}
fun main() {
    val s = "a"
    val arr = arrayOf("a", "b")
    val list = listOf("a", "b")
    val m = mutableListOf("a", "b")
    println("${arr[0] == s}")
    println("${s == list[1]}")
    println("${m[0] != m[1]}")
    println("${arr[0] < arr[1]}")
    println("${list[1] <= "a"}")
    println("${"c" > m[1]}")
    println("${m[1] >= list[1]}")
    println(arr[0] + list[1] + (m[0]))
    println("<" + (m[1]))
    println("${arr[0]}-${(list[1])}-${m[0]}")
    println(arr[1] + list[0] + m[1])
    borrowed()
}
"##,
    b"true\nfalse\ntrue\ntrue\nfalse\ntrue\ntrue\naba\n<b\na-b-a\nbab\na\ntrue\ntrue\nb!\n",
);
/// `String?` 元素与 `String`、另一元素及 `null` 比较。
const NULLABLE: (&str, &str, &[u8]) = (
    "nullable",
    r##"fun make(): String? = "a"
fun main() {
    val xs: List<String?> = listOf(make(), null)
    val s = "a"
    println("${xs[0] == s}")
    println("${s == xs[1]}")
    println("${xs[0] == xs[1]}")
    println("${xs[1] == null}")
    println("${null != xs[0]}")
    println("${(xs[0]) != null}")
    println("${xs.size}")
}
"##,
    b"true\nfalse\nfalse\ntrue\ntrue\ntrue\n2\n",
);
/// 嵌套下标与 class 字段容器。
const NESTED: (&str, &str, &[u8]) = (
    "nested",
    r##"class Holder(val xs: List<String>)
fun main() {
    val xss = listOf(listOf("a", "b"), listOf("c"))
    val h = Holder(listOf("p", "q"))
    println("${xss[0][1] == "b"}")
    println(xss[1][0] + xss[0][0])
    println("${xss[0][1]}${h.xs[1]}")
    println("${h.xs[0] == "p"}")
    println(h.xs[0] + h.xs[1])
    println("${xss.size}")
}
"##,
    b"true\nca\nbq\ntrue\npq\n2\n",
);
/// value class 相等与资源元素的 `Display`；资源只在容器析构时各释放一次。
const NOMINAL: (&str, &str, &[u8]) = (
    "nominal",
    r##"value class Tag(val text: String)
class Item(val name: String) : Display {
    override fun toString(): String = "I" + this.name
    deinit() { println("drop " + this.name) }
}
fun main() {
    val tags = listOf(Tag("a"), Tag("b"))
    val t = Tag("a")
    println("${tags[0] == t}")
    println("${t != tags[1]}")
    println("${tags[0] == tags[1]}")
    val items = listOf(Item("1"), Item("2"))
    println("${items[0]}/${items[1]}")
    println("end")
}
"##,
    b"true\ntrue\nfalse\nI1/I2\nend\ndrop 2\ndrop 1\n",
);
/// 临时容器：receiver、index、另一侧各求值一次且先左后右；提前返回时恰好析构一次。
const TEMPORARY: (&str, &str, &[u8]) = (
    "temp",
    r##"class Item(val name: String) : Display {
    override fun toString(): String = "I" + this.name
    deinit() { println("drop " + this.name) }
}
fun make(): List<String> { println("make"); return listOf("a", "b") }
fun items(): List<Item> = listOf(Item("1"), Item("2"))
fun at(i: Int): Int { println("at ${i}"); return i }
fun text(own s: String): String { println("text " + s); return s }
fun early(b: Boolean): String {
    val r = make()[at(0)] + (if (b) { return "out" } else { "z" })
    return r
}
fun earlyEq(b: Boolean): Boolean {
    return make()[1] == (if (b) { return true } else { "z" })
}
fun earlyInterp(b: Boolean): String = "${items()[at(1)]}${if (b) { return "gone" } else { "k" }}"
fun main() {
    println("${make()[at(1)] == text("b")}")
    println(text("x") + make()[at(0)])
    println("${items()[at(0)]} ${make()[at(1)]}")
    println(early(true)); println(early(false))
    println("${earlyEq(true)}"); println("${earlyEq(false)}")
    println(earlyInterp(true)); println(earlyInterp(false))
}
"##,
    b"make\nat 1\ntext b\ntrue\ntext x\nmake\nat 0\nxa\nat 0\nmake\nat 1\ndrop 2\ndrop 1\nI1 b\nmake\nat 0\nout\nmake\nat 0\naz\nmake\ntrue\nmake\nfalse\nat 1\ndrop 2\ndrop 1\ngone\nat 1\ndrop 2\ndrop 1\nI2k\n",
);
/// 同一泛型函数对 Copyable 与 MoveOnly 实例均成立。
const GENERIC: (&str, &str, &[u8]) = (
    "generic",
    r##"fun <T: Equatable> has(xs: List<T>, y: T): Boolean = xs[0] == y
fun <T: Display> show(xs: List<T>): String = "[${xs[0]}]"
fun main() {
    println("${has(listOf(1, 2), 1)}")
    println("${has(listOf("a"), "b")}")
    println(show(listOf(7)))
    println(show(listOf("s")))
}
"##,
    b"true\nfalse\n[7]\n[s]\n",
);
/// value class 相等：右侧提前返回先结束左侧借用，分组的临时操作数只析构一次。
const NOMINAL_RETURN: (&str, &str, &[u8]) = (
    "vcret",
    r##"value class V(val s: String)
fun f(xs: List<V>, b: Boolean): Boolean { return xs[0] == (if (b) { return false } else { V("a") }) }
fun g(xs: List<V>): Boolean { return (V("a")) == (xs[0]) }
fun main() {
    val xs = listOf(V("a"))
    println("${f(xs, true)}")
    println("${f(xs, false)}")
    println("${g(xs)}")
}
"##,
    b"false\ntrue\ntrue\n",
);
/// 循环内反复读取元素，容器在循环后仍可用。
const LOOP: (&str, &str, &[u8]) = (
    "loop",
    r##"enum class Color { Red(s: String), Blue }
fun count(xs: List<String>, s: String): Int {
    var n = 0
    var i = 0
    while (i < xs.size) {
        if (xs[i] == s) { n = n + 1 }
        if (xs[i] == "stop") { break }
        i = i + 1
    }
    return n
}
fun main() {
    val xs = listOf("a", "b", "a", "stop", "a")
    println("${count(xs, "a")}")
    val cs = listOf(Color.Red("x"), Color.Blue)
    println("${cs[0] == cs[1]}")
    println("${cs[1] == Color.Blue}")
    println("${xs[0] + xs[1] + xs[2] == "aba"}")
}
"##,
    b"2\nfalse\ntrue\ntrue\n",
);

/// 临时容器中的可空与枚举元素：判空只读标记，两侧提前返回都释放容器。
const TEMPORARY_NOMINAL: (&str, &str, &[u8]) = (
    "temporary-nominal",
    r##"enum class C { Red(s: String), Blue }
fun mk(): List<C> { println("mk"); return listOf(C.Red("a"), C.Blue) }
fun texts(): List<String?> = listOf("a", null)
fun maybe(): List<C?> = listOf(C.Red("a"), null)
fun f(b: Boolean): Boolean { return mk()[0] == (if (b) { return true } else { C.Blue }) }
fun g(b: Boolean): String { return "${listOf("a")[0]}${listOf("b")[if (b) { return "out" } else { 0 }]}" }
fun main() {
    println("${f(true)}")
    println("${f(false)}")
    println("${mk()[1] == C.Blue}")
    println("${texts()[1] == null}${null != texts()[0]}${texts()[0] == "a"}")
    println("${maybe()[1] == null}${maybe()[0] != null}")
    println(g(true))
    println(g(false))
}
"##,
    b"mk\ntrue\nmk\nfalse\nmk\ntrue\ntruetruetrue\ntruetrue\nout\nab\n",
);

const PROGRAMS: [(&str, &str, &[u8]); 9] = [
    TEMPORARY_NOMINAL,
    KINDS,
    NULLABLE,
    NESTED,
    NOMINAL,
    TEMPORARY,
    GENERIC,
    NOMINAL_RETURN,
    LOOP,
];

#[test]
fn move_only_elements_are_read_in_place_by_read_only_operators() {
    for (_, source, expected) in PROGRAMS {
        assert_both_native_entries(source, expected);
    }
}

#[test]
fn out_of_bounds_element_reads_abort_before_the_operator() {
    let directory = TestDirectory::create();
    for (name, read) in [
        ("equal", "\"${xs[3] == \"a\"}\""),
        ("concat", "\"a\" + xs[3]"),
        ("interpolation", "\"${xs[3]}\""),
    ] {
        let source = directory.join(&format!("{name}.ko"));
        fs::write(
            &source,
            format!("fun main() {{\n    val xs = listOf(\"a\")\n    println(\"go\")\n    println({read})\n}}\n"),
        )
        .expect("source write");
        let output = run([OsStr::new("run"), source.as_os_str()]);
        assert_eq!(output.status.code(), Some(134), "{name}: {output:?}");
        assert_eq!(output.stdout, b"go\n", "{name}: {output:?}");
        assert!(
            output
                .stderr
                .starts_with(b"abort: index 3 out of bounds for size 1\n"),
            "{name}: {output:?}"
        );
    }
}

/// MoveOnly 元素的 `View` 下标只用于只读运算，取出值仍被拒绝；Copyable 元素见 `view_element_reads`（SPEC-1336）。
#[test]
fn view_subscripts_outside_read_only_operators_stay_rejected() {
    let directory = TestDirectory::create();
    for (name, body) in [
        ("binding", "val s = view[0]"),
        ("argument", "println(view[0])"),
    ] {
        let source = directory.join(&format!("{name}.ko"));
        fs::write(
            &source,
            format!("fun read(view: View<String>) {{ {body} }}\nfun main() {{}}\n"),
        )
        .expect("source write");
        let output = run([OsStr::new("check"), source.as_os_str()]);
        assert_eq!(output.status.code(), Some(1), "{name}: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("error[L0165]"),
            "{name}: {output:?}"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn element_reads_report_zero_leaks_under_macos_leaks_on_both_entries() {
    let failures = macos_leaks::check_programs("", &PROGRAMS, &[]);
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
