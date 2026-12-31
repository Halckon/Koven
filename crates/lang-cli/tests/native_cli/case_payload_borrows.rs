//! 已判型枚举载荷的借用、捕获与遍历，临时来源的 `for`，以及嵌套的数组初始化（SPEC-1564）。
use super::*;

const TYPES: &str = r#"import koven.text.*
class Item(val name: String) { deinit() { println("~" + this.name) } }
enum class E { A(xs: List<String>, item: Item), B }
fun mk(n: Int): Result<List<String>, String> = if (n > 0) Ok(listOf("a", "b")) else Err("bad")
fun make(n: Int): E = if (n > 0) E.A(listOf("a", "b"), Item("it")) else E.B
"#;

fn both(body: &str, stdout: &[u8]) {
    assert_both_native_entries(&format!("{TYPES}{body}"), stdout);
}

/// `borrow val` 借出自有、形参与捕获枚举的载荷，也可以借到载荷对象的字段；枚举仍由原绑定析构。
#[test]
fn a_borrow_val_names_a_case_payload() {
    both(
        r#"fun owned(n: Int): Unit {
    val p = make(n)
    if (p is E.A) {
        borrow val xs = p.xs
        for (x in xs) { println(x) }
        borrow val item = p.item
        borrow val name = p.item.name
        println(item.name + name)
    }
    println("after")
}
fun lent(p: E): Unit {
    when (p) {
        is E.A -> { borrow val xs = p.xs
            for (x in xs) { if (x == "b") return
                println(x) } }
        else -> println("else")
    }
}
fun result(n: Int): Unit {
    val p = mk(n)
    if (p is Err) { println(p.error)
        return }
    borrow val q = p.success
    println(q[1])
}
fun captured(n: Int): String {
    val p = make(n)
    return buildString { b ->
        if (p is E.A) { borrow val xs = p.xs
            for (x in xs) { b.append(x) }
            b.append(p.item.name) }
        b.append(".")
    }
}
fun main() {
    owned(1)
    owned(0)
    lent(make(1))
    lent(make(0))
    result(1)
    result(0)
    println(captured(1))
    println(captured(0))
}
"#,
        b"a\nb\nitit\nafter\n~it\nafter\na\n~it\nelse\nb\nbad\n~it\nabit.\n.\n",
    );
}

/// 闭包捕获已判型的枚举后，可遍历、取下标、嵌套遍历并提前结束。
#[test]
fn a_closure_reads_the_payload_of_a_captured_case() {
    both(
        r#"fun joined(n: Int): String {
    val p = mk(n)
    if (p is Err) return "e"
    return buildString { b ->
        for (x in p.success) { for (y in p.success) { if (y == "b") break
            b.append(x + y) } }
        b.append(p.success[1])
    }
}
fun failed(n: Int): String {
    val p = mk(n)
    if (p is Ok) return "k"
    return buildString { b -> b.append(p.error) }
}
fun main() {
    println(joined(1) + joined(0))
    println(failed(1) + failed(0))
}
"#,
        b"aababe\nkbad\n",
    );
}

/// `while` 的每一轮都重新读取并判型，再遍历它的载荷；内层 `for` 可以提前结束。
#[test]
fn a_loop_walks_the_payload_of_each_result() {
    both(
        r#"fun scan(limit: Int): Int {
    var total = 0
    var i = 0
    while (i < limit) {
        val r = mk(1 - i / 2)
        i = i + 1
        if (r is Err) { println(r.error)
            return total }
        for (x in r.success) { if (x == "b") break
            total = total + 1 }
    }
    return total
}
fun cases(): Unit {
    var i = 1
    while (i >= 0) {
        val e = make(i)
        if (e is E.A) { for (x in e.xs) { println(x + e.item.name) } }
        i = i - 1
    }
}
fun main() {
    println(scan(2).toString())
    println(scan(5).toString())
    cases()
}
"#,
        b"2\nbad\n2\nait\nbit\n~it\n",
    );
}

/// 临时对象的列表作 `for` 来源时，元素的 `String` 字段可直接拼接、比较或调用方法；来源在循环后析构。
#[test]
fn a_temporary_source_lends_text_fields_of_its_elements() {
    both(
        r#"class Line(val text: String) { deinit() { println("~" + this.text) } }
fun lines(): List<Line> { println("lines")
    return listOf(Line("c"), Line("d")) }
fun main() {
    for (line in lines()) { println(line.text + "!") }
    for (line in lines()) { println(line.text.length.toString()) }
    for (line in lines()) { if (line.text == "d") break
        println("${line.text.length}" + line.text) }
    println("end")
}
"#,
        b"lines\nc!\nd!\n~d\n~c\nlines\n1\n1\n~d\n~c\nlines\n1c\n~d\n~c\nend\n",
    );
}

/// 运行期长度的数组在闭包内初始化：初始化闭包读取外层闭包的参数、局部与外层捕获。
#[test]
fn an_array_initializer_nests_in_a_closure() {
    both(
        r#"fun build(n: Int): String {
    val outer = Item("o")
    return buildString { b ->
        val inner = Item("i")
        val items = Array<Item>(n) { i -> Item(outer.name + inner.name + i.toString()) }
        for (item in items) { b.append(item.name) }
    }
}
fun main() {
    println(build(2))
    val f: (Int) -> Int = { k -> val a = Array<Int>(2) { i -> k + i }
        a[1] }
    println(f(5).toString())
}
"#,
        b"~oi1\n~oi0\n~i\n~o\noi0oi1\n6\n",
    );
}

/// 用 Map 里借出的行替换查询它的变量：`if` 与 `while` 两种写法都先算好新值，再析构旧值。
/// Map 条目之间不承诺析构次序，因此条目自身不输出。
#[test]
fn a_borrowed_row_replaces_the_value_that_found_it() {
    for (control, stdout) in [("if", "~h\nm3\n"), ("while", "~h\nz21\n~z\n")] {
        assert_both_native_entries(
            &format!(
                r#"class Value(val next: String, val n: Long) {{ deinit() {{ if (this.n % 10L == 1L) println("~" + this.next) }} }}
fun reduce(input: String, table: MutableMap<String, Value>): Value {{
    var a = Value(input.clone(), 1L)
    {control} (table.contains(a.next)) {{
        borrow val row = table.requireValue(a.next)
        a = Value(row.next.clone(), a.n * row.n)
    }}
    return a
}}
fun main() {{
    var table: MutableMap<String, Value> = mutableMapOf()
    table["h"] = Value("m", 3L)
    table["m"] = Value("z", 7L)
    val result = reduce("h", table)
    println(result.next + result.n.toString())
}}
"#
            ),
            stdout.as_bytes(),
        );
    }
}
