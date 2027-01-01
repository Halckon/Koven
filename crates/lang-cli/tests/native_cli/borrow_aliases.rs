//! 块内借用别名、借用后判型、`inout` 枚举判型，以及借用名称作 `when` 候选（SPEC-1566）。
use super::*;

const TYPES: &str = r#"import koven.text.*
class Item(val name: String) { deinit() { println("~" + this.name) }
    fun show(): String = "<" + this.name + ">" }
class H(val item: Item, val e: E, var n: Int) {
    fun own(c: Boolean): Unit { if (c) { borrow val i = this.item
        borrow val s = i.name
        println(s) } } }
class T(val text: String)
enum class E { A(xs: List<String>, item: Item, k: Int), B, C(s: String) }
fun make(n: Int): E = if (n > 0) E.A(listOf("a", "b"), Item("it${n}"), n) else if (n == 0) E.B else E.C("c")
fun mh(n: Int): H { println("mh")
    return H(Item("h${n}"), make(n), n) }
fun big(n: Int): Result<Int, String> = if (n > 1) Ok(n) else Err("small")
"#;

fn both(body: &str, stdout: &[u8]) {
    assert_both_native_entries(&format!("{TYPES}{body}"), stdout);
}

/// 块内的别名与载荷字段只在该块再借出：各出口先归还借用，再析构自有来源。
#[test]
fn a_block_renames_and_projects_its_borrow() {
    both(
        r#"fun alias(c: Boolean, own h: H): Result<Int, String> {
    if (c) { borrow val i = h.item
        borrow val j = i
        val v = big(h.n)?
        println(j.name + i.show())
        return Ok(v) }
    println("else")
    return Ok(0)
}
fun outer(c: Boolean): Unit {
    val h = mh(3)
    borrow val i = h.item
    if (c) { borrow val j = i
        borrow val s = j.name
        println(s) }
    println(i.name)
}
fun turns(h: H): Unit {
    for (k in 0..<4) { borrow val i = h
        borrow val j = i.item
        if (k == 0) continue
        if (k == 2) break
        println(j.name + k.toString()) }
}
fun sibling(inout h: H): Unit {
    if (h.n > 0) { borrow val i = h.item
        borrow val j = i
        h.n = h.n + 1
        println(j.name) }
    println(h.n.toString())
}
fun found(c: Boolean, m: Map<String, H>): Unit {
    if (c) { borrow val i = m
        borrow val j = i
        println(j.size.toString())
        borrow val h = m.requireValue("a")
        borrow val s = h.item.name
        println(s) }
}
fun main() {
    val a = alias(true, mh(1))
    val b = alias(true, mh(2))
    val c = alias(false, mh(0))
    println((a is Ok).toString() + (b is Ok).toString() + (c is Ok).toString())
    outer(true)
    var h = mh(0)
    turns(h)
    h.n = 7
    sibling(&h)
    h.own(true)
    found(true, mapOf("a" to mh(0)))
    println("end")
}
"#,
        b"mh\n~it1\n~h1\nmh\nh2<h2>\n~it2\n~h2\nmh\nelse\n~h0\nfalsetruetrue\n\
          mh\nh3\nh3\n~it3\n~h3\nmh\nh01\nh0\n8\nh0\nmh\n1\nh0\n~h0\nend\n~h0\n",
    );
}

/// 先借出枚举字段再判型：载荷从该借用再借出，枚举仍由原对象析构。
#[test]
fn a_borrowed_enum_field_is_tested_then_lent() {
    both(
        r#"fun one(h: H): Unit {
    borrow val e = h.e
    if (e is E.A) { borrow val i = e.item
        borrow val j = i
        println(j.name) }
    when (e) {
        is E.A -> { borrow val xs = e.xs
            for (x in xs) { if (x == "b") return
                println(x) } }
        is E.C -> println(e.s)
        else -> println("B")
    }
}
fun main() {
    one(mh(1))
    one(mh(0))
    one(mh(-1))
}
"#,
        b"mh\nit1\na\n~it1\n~h1\nmh\nB\n~h0\nmh\nc\n~h-1\n",
    );
}

/// `inout` 枚举逐次再借出共享借用来判型与读取载荷，因此读完后仍可在同一分支替换整个枚举。
#[test]
fn an_inout_enum_is_tested_read_and_replaced() {
    both(
        r#"fun step(inout e: E): Int {
    when (e) {
        is E.A -> { if (e.k == 9) return 5
            println(e.item.name + e.k.toString())
            e = E.B }
        is E.B -> { println("b")
            e = make(9) }
        is E.C -> println(e.s)
    }
    return 1
}
fun turns(inout e: E): Unit {
    var i = 0
    while (i < 4) {
        i = i + 1
        if (e is E.A) { borrow val it = e.item
            borrow val name = it.name
            println(name + e.item.show())
            for (x in e.xs) { println(x) }
            if (i == 1) continue
        } else { break }
        e = if (i == 2) make(7) else E.B
    }
    println("out${i}")
}
fun tried(inout e: E): Result<Int, String> {
    if (e is E.A) { borrow val i = e.item
        val v = big(e.k)?
        println(i.name)
        return Ok(v) }
    return Ok(0)
}
fun main() {
    var e = make(1)
    println((tried(&e) is Ok).toString())
    turns(&e)
    e = make(3)
    println((tried(&e) is Ok).toString())
    println(step(&e).toString() + step(&e).toString() + step(&e).toString())
    e = E.C("c")
    println(step(&e).toString())
}
"#,
        b"false\nit1<it1>\na\nb\nit1<it1>\na\nb\n~it1\nit7<it7>\na\nb\n~it7\nout4\nit3\ntrue\n\
          it33\n~it3\nb\n115\n~it9\nc\n1\n",
    );
}

/// 自有枚举与 `Result` 的可复制载荷也可由 `borrow val` 命名，读取时按值复制。
#[test]
fn a_borrow_val_names_a_copyable_payload() {
    both(
        r#"fun sum(own r: Result<Int, String>): Int {
    if (r is Err) return -1
    borrow val k = r.success
    var t = 0
    while (t < 5) { if (k == 2) break
        t = t + k }
    return t + k
}
fun both(n: Int): Int {
    val e = make(n)
    when (e) {
        is E.A -> { borrow val k = e.k
            borrow val i = e.item
            return k + i.name.length }
        else -> return 0
    }
}
fun next(n: Int): Result<Int, String> {
    val r = big(n)
    if (r is Ok) { borrow val k = r.success
        val z = big(k - 1)?
        return Ok(z + k) }
    return Err("x")
}
fun main() {
    println(sum(big(3)).toString() + sum(big(0)).toString() + sum(big(2)).toString())
    println(both(5).toString() + both(0).toString())
    println((next(3) is Ok).toString() + (next(2) is Ok).toString())
}
"#,
        b"9-12\n~it5\n80\ntruefalse\n",
    );
}

/// 循环变量、解构分量、`borrow val`、lambda 与 `own` 形参都可作 `String` 的 `when` 候选；
/// 只在比较期间借用，选中分支可以提前离开循环或函数。
#[test]
fn a_when_selector_is_any_readable_name() {
    both(
        r#"fun find(p: T, xs: List<String>): Result<Int, String> {
    var i = 0
    for (line in xs) { when (p.text) { line -> return Ok(big(i)?)
        else -> i = i + 1 } }
    return Err("none")
}
fun count(xs: List<String>, p: String?): Int {
    var n = 0
    for (line in xs) { when (p) { null -> n = n + 100
        line -> { n = n + 1
            break }
        else -> println(line) } }
    return n
}
fun pairs(m: Map<String, Int>, p: T): Int {
    var n = 0
    for ((k, v) in m) { when (p.text) { k, "zz" -> n = n + v
        else -> println(k) } }
    return n
}
fun owned(own a: String, own b: String, p: T): Int = when (p.text) { b -> 3
    a -> 1
    else -> 2 }
fun lent(f: (String) -> Int): Int = f("q")
fun named(q: String, p: T): Int { borrow val s = q
    return when (p.text) { s -> 1
        else -> 0 } }
fun main() {
    println((find(T("c"), listOf("a", "b", "c")) is Ok).toString())
    println((find(T("a"), listOf("a", "b", "c")) is Ok).toString())
    println(count(listOf("x", "l", "z"), "l").toString() + " " + count(listOf("x"), null).toString())
    println(pairs(mapOf("a" to 1, "b" to 2), T("b")).toString())
    println(owned("a" + "b", "c", T("ab")).toString() + named("q" + "", T("q")).toString())
    val t = "q" + ""
    println(lent({ x -> when (t) { x -> 1
        else -> 2 } }).toString())
}
"#,
        b"true\nfalse\nx\n1 100\na\n2\n11\n1\n",
    );
}

/// 别名存续期间，来源仍不可移动或替换。
#[test]
fn an_alias_keeps_its_source_borrowed() {
    for body in [
        "fun eat(own h: H): Unit { println(\"e\") }\nfun f(c: Boolean, own h: H): Unit { if (c) { borrow val i = h.item\n borrow val j = i\n eat(h)\n println(j.name) } }\nfun main() {}\n",
        "fun f(inout e: E): Unit { if (e is E.A) { borrow val i = e.item\n e = E.B\n println(i.name) } }\nfun main() {}\n",
    ] {
        let outputs = super::element_place_internal_errors::run_single_and_project(
            "check",
            &format!("{TYPES}{body}"),
        );
        for output in outputs {
            assert!(!output.status.success());
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains("L0135"), "{stderr}");
        }
    }
}

/// Exact TM-X03 source; only entry spelling changes for the existing CLI harness.
#[test]
fn unrelated_inout_handoff_keeps_borrow_result_and_allows_replacement() {
    const RAW: &str =
        include_str!("../../../lang-codegen/tests/fixtures/mixed_borrow/non_source_inout.ko");
    assert_eq!(RAW.matches("fun entry()").count(), 1);
    let source = RAW.replacen("fun entry()", "fun main()", 1);
    assert_eq!(source.replacen("fun main()", "fun entry()", 1), RAW);
    assert_both_native_entries(&source, b"kept\nchanged\nkept\n");
}
