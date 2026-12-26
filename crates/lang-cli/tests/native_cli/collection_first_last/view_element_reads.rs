//! SPEC-1336：`View` 的 Copyable 元素下标与 `List` 一致，在任何值语境取得副本。
//!
//! 同一段函数体依次以 `List`、`borrow val` 视图和 Borrow 形参视图执行，期望输出只有一份，
//! 因此三者之一偏离即失败。每个程序走单文件与 `package app` 两个入口。
use super::*;

/// 一段以 `w` 读取元素的函数体：元素类型、源元素、辅助声明、函数体与共同的期望输出。
struct Contexts {
    element: &'static str,
    elements: &'static str,
    declarations: &'static str,
    body: &'static str,
    expected: &'static [u8],
}

/// 绑定、插值、比较、算术、实参、返回、构造、赋值与集合字面量。
const VALUES: Contexts = Contexts {
    element: "Int",
    elements: "4, 7",
    declarations: r##"class P(var n: Int)
value class V(val n: Int)
fun id(x: Int): Int = x
fun own1(own x: Int): Int = x
fun lent(borrow x: Int): String = "${x}"
fun absent(x: Int?): Boolean = x == null
fun <T : Copyable> same(x: T): T = x
"##,
    body: r##"    val x = w[0]
    val y: Int = (w)[(1)]
    println("${x} ${y} ${w[0]}${(w[1])}")
    println("${w[0] == 4} ${7 != w[1]} ${w[0] < w[1]} ${w[0] in w}")
    println("${w[0] + 2 * w[1]} ${-w[0]} ${w[1] / w[0]} ${w[0] shl 1}")
    println("${id(w[0])} ${own1(w[1])} ${lent(w[0])} ${same(w[1])} ${absent(w[0])}")
    println("${P(w[0]).n} ${V(w[1]).n} ${Pair(w[0], w[1]).second} ${Rc(w[0]).value}")
    var z = w[1]
    z = w[0]
    z += w[1]
    val p = P(0)
    p.n = w[1]
    println("${z} ${p.n}")
    val copied = listOf(w[1], w[0])
    val table = mapOf(w[0] to w[1])
    println("${copied[0]} ${copied[1]} ${table.size}")
    println("${w[w.size - 1]} ${w[w[0] - 4]} ${w[0].toString()} ${w[0].toLong()}")
    w[0]
    println("a" + "${w[1]}")
"##,
    expected: b"4 7 47\ntrue false true true\n18 -4 1 8\n4 7 4 7 false\n4 7 7 4\n11 7\n7 4 1\n7 4 4 4\na7\n",
};

/// `if`、`when`、区间与循环；循环内反复读取并以元素决定跳转。
const CONTROL: Contexts = Contexts {
    element: "Int",
    elements: "1, 3, 2",
    declarations: "",
    body: r##"    if (w[0] < w[1]) { println("less") } else { println("more") }
    println("${if (w[0] > w[1]) w[0] else w[1]}")
    when (w[0]) { 1 -> println("one"); else -> println("other") }
    println("${when (3) { w[0] -> "first"; w[1] -> "second"; else -> "none" }}")
    println("${when { w[1] < w[2] -> w[1]; else -> w[2] }}")
    for (i in 0..<w.size) {
        if (w[i] == 3) { continue }
        println("i${w[i]}")
    }
    var sum = 0
    var i = 0
    while (i < w.size) {
        sum += w[i]
        if (w[i] == 3) { break }
        i += 1
    }
    println("${sum}")
    for (k in w[0]..w[2]) { println("k${k}") }
    for (e in w) { println("e${e + w[0]}") }
    println("${w[0] in 0..5} ${w[0] == 1 && w[1] == 3} ${w[0] == 3 || w[2] == 2}")
"##,
    expected: b"less\n3\none\nsecond\n2\ni1\ni2\n4\nk1\nk2\ne2\ne4\ne3\ntrue true true\n",
};

const BOOLEANS: Contexts = Contexts {
    element: "Boolean",
    elements: "true, false",
    declarations: "",
    body: r##"    println("${w[0]} ${!w[0]} ${w[0] == true} ${w[0] != w[1]}")
    println("${w[0] && w[1]} ${w[1] || w[0]}")
    if (w[0]) { println("on") }
    var i = 0
    while (w[i]) { i += 1 }
    println("${i}")
    val n: Boolean? = w[1]
    println("${n == null} ${n ?: true}")
"##,
    expected: b"true false true true\nfalse true\non\n1\nfalse false\n",
};

/// Copyable value class 与 enum 元素：绑定后读字段、作实参、相等与 `when`。
const NOMINALS: Contexts = Contexts {
    element: "Cell",
    elements: "Cell(3, Color.Red), Cell(5, Color.Blue)",
    declarations: r##"enum class Color { Red, Blue }
value class Cell(val n: Int, val color: Color) {
    borrow fun twice(): Int = this.n * 2
}
fun number(c: Cell): Int = c.n
"##,
    body: r##"    val c = w[1]
    println("${c.n} ${number(w[0])}")
    println("${w[0] == w[0]} ${w[0] == w[1]}")
    val color = c.color
    when (color) { Color.Red -> println("red"); Color.Blue -> println("blue") }
    val copy = listOf(w[1], w[0])
    println("${copy.size}")
"##,
    expected: b"5 3\ntrue false\nblue\n2\n",
};

/// 直接读取元素的字段，不先绑定；元素沿借用读取，下标与控制流规则不变。
const FIELDS: Contexts = Contexts {
    element: "V",
    elements: "V(1, 2), V(3, 4)",
    declarations: "value class V(val a: Int, val b: Int)\nvalue class N(val v: V, val k: Int)\n",
    body: r##"    println("${w[0].a} ${(w[1]).b} ${w[0].b * w[1].a}")
    println("${w[w[0].a].b} ${w[if (w.size == 2) 1 else 0].a}")
    if (w[1].a > w[0].a) { println("less") }
    println("${when (w[0].a) { 1 -> w[1].b; else -> 0 }}")
    for (i in 0..<w.size) { if (w[i].a == 3) { println("at ${i}") } }
    val ns = listOf(N(w[1], w[0].b))
    println("${ns[0].v.b} ${ns[0].k}")
"##,
    expected: b"1 4 6\n4 3\nless\n4\nat 1\n4 2\n",
};

/// 可空标量元素：`!!` 按容器元素取副本，不当作临时值接管。
const NULLABLES: Contexts = Contexts {
    element: "Int?",
    elements: "null, 5",
    declarations: r##"fun absent(x: Int?): Boolean = x == null
"##,
    body: r##"    println("${w[0] == null} ${w[1] == 5} ${w[1]!!} ${absent(w[0])}")
    val n = w[1]
    println("${n ?: 0}")
    if (w[0] != null) { println("some") } else { println("none") }
"##,
    expected: b"true true 5 true\n5\nnone\n",
};

fn sources(contexts: &Contexts) -> [String; 3] {
    let Contexts {
        element,
        elements,
        declarations,
        body,
        ..
    } = contexts;
    let head = format!("import koven.algorithms.*\n{declarations}");
    [
        format!("{head}fun main() {{\n    val w = listOf<{element}>({elements})\n{body}}}\n"),
        format!(
            "{head}fun main() {{\n    val xs = listOf<{element}>({elements})\n    borrow val w = xs.take(xs.size)\n{body}}}\n"
        ),
        format!(
            "{head}fun read(w: View<{element}>) {{\n{body}}}\nfun main() {{\n    val xs = listOf<{element}>({elements})\n    borrow val v = xs.drop(0)\n    read(v)\n}}\n"
        ),
    ]
}

#[test]
fn copyable_view_elements_match_list_in_value_contexts() {
    for contexts in [&VALUES, &BOOLEANS, &NOMINALS, &FIELDS, &NULLABLES] {
        for source in sources(contexts) {
            assert_both_native_entries(&source, contexts.expected);
        }
    }
}

#[test]
fn copyable_view_elements_match_list_in_control_flow() {
    for source in sources(&CONTROL) {
        assert_both_native_entries(&source, CONTROL.expected);
    }
}

/// `for` 遍历局部视图时从循环体返回：先归还元素与来源借用，再结束视图及其父视图，最后析构 owner。
const RETURNS: &str = r##"import koven.algorithms.*
value class V(val a: Int, val b: Int)
fun find(xs: List<Int>): Int {
    borrow val v = xs.drop(1)
    for (x in v) { if (x == v[1]) { return x } }
    return 0
}
fun derived(xs: List<Int>): Int {
    borrow val v = xs.drop(1)
    borrow val w = v.drop(1)
    for (x in w) { for (y in v) { if (x == y && x == v[1]) { return x } } }
    return 0
}
fun alias(xs: List<Int>): Int {
    borrow val v = xs.drop(1)
    borrow val w = v
    for (x in w) { if (x == w[1]) { return x } }
    return 0
}
fun inner(xs: List<Int>): Int {
    for (y in xs) {
        val ys = listOf(5, y, 6)
        borrow val w = ys.drop(1)
        for (x in w) { if (x == w[1]) { return x } }
    }
    return 0
}
fun owned(): String {
    val xs = listOf("p" + "1", "q" + "1")
    borrow val v = xs.drop(1)
    val tail = "y" + "y"
    for (x in v) { if (x == v[0]) { return "f" + x } }
    return tail
}
fun stop(xs: List<Int>) {
    borrow val v = xs.drop(1)
    for (x in v) { if (x == v[1]) { return }; println("seen ${x}") }
    println("end")
}
fun field(xs: List<V>): Int {
    borrow val v = xs.drop(0)
    for (x in v) { if (x.a == v[1].a) { return x.b } }
    return 0
}
fun main() {
    val xs = listOf(1, 2, 3)
    println("${find(xs)} ${find(listOf(1, 2, 2))} ${derived(xs)} ${alias(xs)} ${inner(xs)}")
    println(owned())
    stop(xs)
    println("${field(listOf(V(1, 2), V(3, 4)))}")
}
"##;
const RETURNS_EXPECTED: &[u8] = b"3 2 3 3 6\nfq1\nseen 2\n4\n";

#[test]
fn returning_from_a_loop_over_a_local_view_ends_its_loans_in_order() {
    assert_both_native_entries(RETURNS, RETURNS_EXPECTED);
}

/// 派生范围的索引相对自身起点；返回值、泛型与提前退出的索引只求值一次。
const DERIVED: &str = r##"import koven.algorithms.*
fun first(w: View<Int>): Int = w[0]
fun <T : Copyable> pick(w: View<T>, i: Int): T = w[i]
fun <T : Display> show(w: View<T>): String = "<${w[0]}>"
fun at(i: Int): Int { println("at ${i}"); return i }
fun early(w: View<Int>, exit: Boolean): Int {
    return w[if (exit) { return -1 } else { at(1) }]
}
fun unit(w: View<Unit>): Unit = w[0]
fun main() {
    val xs = listOf(10, 20, 30, 40)
    borrow val tail = xs.drop(1)
    borrow val mid = tail.take(2)
    borrow val alias = mid
    if (alias[0] == 20) { println("alias ${alias[1]}") }
    println("${tail[0]} ${tail[2]} ${mid[1]} ${xs[0]}")
    println("${first(tail)} ${pick(mid, 1)} ${early(mid, true)} ${early(mid, false)}")
    println(show(tail))
    val names = listOf("a", "b")
    borrow val last = names.drop(1)
    println("${last[0]}" + show(last))
    val units = listOf(println("made"), println("two"))
    borrow val done = units.take(1)
    unit(done)
    done[0]
    println("${done.size}")
}
"##;

#[test]
fn derived_view_elements_use_view_relative_indices() {
    assert_both_native_entries(
        DERIVED,
        b"alias 30\n20 40 30 10\nat 1\n20 30 -1 30\n<20>\nb<b>\nmade\ntwo\n1\n",
    );
}

/// 越界按 `view.size` 判断：下标 2 在源列表内、在视图外。
#[test]
fn out_of_bounds_view_elements_abort_like_list() {
    let directory = TestDirectory::create();
    for (name, index) in [("above", "2"), ("negative", "-1")] {
        for (kind, main) in [
            (
                "list",
                format!("val w = listOf(1, 2); println(\"go\"); val x = w[{index}]"),
            ),
            (
                "local",
                format!(
                    "val xs = listOf(0, 1, 2); borrow val w = xs.take(2); println(\"go\"); val x = w[{index}]"
                ),
            ),
            (
                "parameter",
                "val xs = listOf(0, 1, 2); borrow val v = xs.drop(1); println(\"go\"); val x = at(v)"
                    .to_owned(),
            ),
        ] {
            let source = directory.join(&format!("{name}-{kind}.ko"));
            fs::write(
                &source,
                format!(
                    "import koven.algorithms.*\nfun at(w: View<Int>): Int = w[{index}]\nfun main() {{ {main}; println(\"${{x}}\") }}\n"
                ),
            )
            .expect("source write");
            let output = run([OsStr::new("run"), source.as_os_str()]);
            assert_eq!(output.status.code(), Some(134), "{name} {kind}: {output:?}");
            assert_eq!(output.stdout, b"go\n", "{name} {kind}: {output:?}");
            assert!(
                output.stderr.starts_with(
                    format!("abort: index {index} out of bounds for size 2\n").as_bytes()
                ),
                "{name} {kind}: {output:?}"
            );
        }
    }
}

/// 写入与独占借用仍被拒绝；原生环境不能保存的视图捕获在检查阶段报告，不留到构建。
#[test]
fn view_element_writes_and_captures_are_diagnosed_by_check() {
    let directory = TestDirectory::create();
    for (name, body, code) in [
        ("write", "w[0] = 1", "L0165"),
        ("exclusive", "bump(&w[0])", "L0134"),
        (
            "capture",
            "val f = { -> w[0] + 1 }; println(\"${f()}\")",
            "L0164",
        ),
        (
            "initializer",
            "val xs = List<Int>(2) { i -> w[i] }; println(\"${xs[0]}\")",
            "L0164",
        ),
    ] {
        let source = directory.join(&format!("{name}.ko"));
        fs::write(
            &source,
            format!(
                "fun bump(inout x: Int) {{ x += 1 }}\nfun read(w: View<Int>) {{ {body} }}\nfun main() {{}}\n"
            ),
        )
        .expect("source write");
        let output = run([OsStr::new("check"), source.as_os_str()]);
        assert_eq!(output.status.code(), Some(1), "{name}: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(&format!("error[{code}]")),
            "{name}: {output:?}"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn view_element_reads_report_zero_leaks_under_macos_leaks_on_both_entries() {
    let [_, local, parameter] = sources(&CONTROL);
    let programs = [
        ("local", local.as_str(), CONTROL.expected),
        ("parameter", parameter.as_str(), CONTROL.expected),
        (
            "derived",
            DERIVED,
            b"alias 30\n20 40 30 10\nat 1\n20 30 -1 30\n<20>\nb<b>\nmade\ntwo\n1\n".as_slice(),
        ),
        ("returns", RETURNS, RETURNS_EXPECTED),
    ];
    let failures = macos_leaks::check_programs("", &programs, &[]);
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
