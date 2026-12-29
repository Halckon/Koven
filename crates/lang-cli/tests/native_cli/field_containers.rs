//! SPEC-1392：class 字段里的容器作接收者——方法内读写 Map、可空变异 API、`&` 实参与对象字段键。
use super::{TestDirectory, assert_both_native_entries, run};
use std::{ffi::OsStr, fs};

/// 键、旧值、被替换与被移除的值各析构一次；值求值中途 `return` 时不写入，已求值的键随之析构。
#[test]
fn a_map_field_is_written_through_this() {
    assert_both_native_entries(
        r#"class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
class Table(var m: MutableMap<String, Res>) {
    inout fun put(k: String, id: Int): Unit { this.m.put(k.clone(), Res(id))
        println("put ${id}") }
    inout fun set(k: String, id: Int): Unit { this.m[k.clone()] = Res(id)
        println("set ${id}") }
    inout fun early(k: String, stop: Boolean): Int {
        this.m[k.clone()] = if (stop) { return 7 } else { Res(30) }
        return 8 }
    inout fun earlyPut(k: String, stop: Boolean): Int {
        this.m.put(k.clone(), if (stop) { return 7 } else { Res(40) })
        return 8 }
}
fun main(): Unit {
    val t = Table(mutableMapOf<String, Res>())
    t.put("a", 1)
    t.put("a", 2)
    t.set("a", 3)
    t.set("b", 4)
    println("${t.early("a", true)}")
    println("${t.early("a", false)}")
    println("${t.earlyPut("b", true)}")
    println("${t.earlyPut("b", false)}")
    println("size ${t.m.size}")
}
"#,
        b"put 1\ndrop 1\nput 2\ndrop 2\nset 3\nset 4\n7\ndrop 3\n8\n7\ndrop 4\n8\nsize 2\ndrop 40\ndrop 30\n",
    );
}

/// 方法内按键计数、缓存与移除：读取、写入可以出现在同一条语句里，循环内反复借用同一字段。
#[test]
fn a_method_counts_caches_and_removes_through_its_map_field() {
    assert_both_native_entries(
        r#"class Counter(var m: MutableMap<String, Int>, var last: String) {
    inout fun hit(k: String): Unit { this.m[k.clone()] = (this.m[k] ?: 0) + 1 }
    inout fun drop(k: String): Int { return this.m.remove(k) ?: -1 }
    inout fun dropLast(): Unit { this.m.remove(this.last) }
    fun get(k: String): Int { return this.m[k] ?: 0 }
    fun either(a: String, b: String): Int { return this.m[a] ?: this.m[b] ?: -5 }
    fun has(k: String): Boolean { if (k in this.m) { return true }
        return this.m.contains(k) }
    fun early(stop: Boolean): Int { return this.m[if (stop) { return 9 } else { "a" }] ?: 0 }
}
class Cache(var m: MutableMap<Int, Int>) {
    inout fun fib(n: Int): Int { if (n < 2) { return n }
        val hit = this.m[n]
        if (hit != null) { return hit }
        val r = this.fib(n - 1) + this.fib(n - 2)
        this.m[n] = r
        return r }
}
fun main(): Unit {
    val c = Counter(mutableMapOf<String, Int>(), "b")
    for (i in 0..<5) { c.hit("a") }
    c.hit("b")
    println("${c.get("a")} ${c.get("b")} ${c.get("z")} ${c.either("z", "b")} ${c.either("y", "z")}")
    println("${c.has("a")} ${c.has("z")} ${c.early(true)} ${c.early(false)}")
    c.dropLast()
    println("${c.drop("a")} ${c.drop("a")} ${c.m.size} ${c.last}")
    val f = Cache(mutableMapOf<Int, Int>())
    println("${f.fib(40)} ${f.m.size}")
}
"#,
        b"5 1 0 1 -5\ntrue false 9 5\n5 -1 0 b\n102334155 39\n",
    );
}

/// 从外部经具名对象、`inout` 形参、多层字段与判空后的对象读写同一个 Map 字段。
#[test]
fn a_map_field_is_reached_through_named_owners() {
    assert_both_native_entries(
        r#"class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
class Box2(var m: MutableMap<String, Res>, var n: MutableMap<String, Int>) {}
class Outer(var b: Box2) {
    inout fun fill(): Unit { this.b.n.put("o", 9)
        this.b.n["p"] = 10 }
}
fun open(ok: Boolean): Box2? { if (ok) { return Box2(mutableMapOf<String, Res>("a" to Res(1)), mutableMapOf<String, Int>()) }
    return null }
fun read(b: Box2): Int { return b.n["a"] ?: -1 }
fun write(inout b: Box2): Int { b.n["w"] = 5
    b.n.remove("a")
    return b.n["w"] ?: -1 }
fun main(): Unit {
    var b = Box2(mutableMapOf<String, Res>(), mutableMapOf<String, Int>("a" to 1))
    val k = "a"
    println("${b.n[k] ?: 0} ${"a" in b.n} ${"z" !in b.n} ${b.n.contains(k)}")
    println("${read(b)} ${write(&b)} ${b.n.size}")
    var o = Outer(Box2(mutableMapOf<String, Res>(), mutableMapOf<String, Int>()))
    o.fill()
    println("${o.b.n["o"] ?: 0} ${o.b.n["p"] ?: 0}")
    var x = open(true)
    if (x != null) {
        x.m.put("a", Res(2))
        println("${"a" in x.m} ${x.m.size} ${x.m.withValue("a", { r -> println("see ${r.id}") })}")
    }
    println("end")
}
"#,
        b"1 true true true\n1 5 1\n9 10\ndrop 1\nsee 2\ntrue 1 true\nend\ndrop 2\n",
    );
}

/// `&` 实参可以是 `this`、`inout` 形参与具名对象的字段，含多层字段；兄弟字段互不影响。
#[test]
fn container_fields_are_lent_as_inout_arguments() {
    assert_both_native_entries(
        r#"class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
fun push(inout xs: MutableList<Int>, n: Int): Unit { xs.add(n) }
fun bump(inout n: Int): Unit { n += 1 }
fun two(inout a: MutableList<Int>, inout b: MutableList<Int>): Unit { a.add(1)
    b.add(2) }
fun rename(inout s: String, t: String): Unit { s = t.clone() }
fun mark(inout m: MutableMap<String, Int>, k: String): Unit { m[k.clone()] = 1 }
fun replace(inout rs: MutableList<Res>, id: Int): Unit { rs = mutableListOf(Res(id)) }
class Inner(var xs: MutableList<Int>, var n: Int) {}
class Host(var xs: MutableList<Int>, var ys: MutableList<Int>, var n: Int, var s: String,
           var m: MutableMap<String, Int>, var i: Inner, var rs: MutableList<Res>) {
    inout fun all(): Unit {
        push(&this.xs, 3)
        bump(&this.n)
        two(&this.xs, &this.ys)
        rename(&this.s, "zz")
        mark(&this.m, this.s)
        push(&this.xs, this.n)
        push(&this.i.xs, this.i.n)
        bump(&this.i.n)
        replace(&this.rs, 2)
    }
    fun show(): Unit { println("${this.xs.size} ${this.ys.size} ${this.n} ${this.s} ${this.m.size} ${this.i.xs.size} ${this.i.n}") }
}
fun through(inout h: Host): Unit {
    push(&h.xs, 4)
    bump(&h.n)
    two(&h.ys, &h.xs)
    push(&h.i.xs, h.n)
    rename(&h.s, "yy")
    mark(&h.m, h.s)
    replace(&h.rs, 3)
}
fun main(): Unit {
    var h = Host(mutableListOf(1), mutableListOf<Int>(), 0, "s", mutableMapOf<String, Int>(),
                 Inner(mutableListOf<Int>(), 5), mutableListOf(Res(1)))
    h.all()
    h.show()
    through(&h)
    h.show()
    push(&h.i.xs, 1)
    bump(&h.i.n)
    println("${h.i.xs.size} ${h.i.n} ${h.xs[4]}")
}
"#,
        b"drop 1\n4 1 1 zz 1 1 6\ndrop 2\n6 2 2 yy 2 2 6\n3 7 4\ndrop 3\n",
    );
}

/// 字段顺序容器的可空变异、`getOrNull` 绑定与排序；移除的资源恰好析构一次。
#[test]
fn sequence_fields_support_nullable_mutation_reads_and_sorting() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
class Host(var xs: MutableList<Int>, var rs: MutableList<Res>) {
    inout fun last(): Int = this.xs.removeLastOrNull() ?: -1
    inout fun first(): Int { val a = this.xs.removeFirstOrNull()
        return a ?: -1 }
    inout fun at(i: Int): Int = this.xs.removeAtOrNull(i) ?: -1
    inout fun discard(): Unit { this.rs.removeLastOrNull() }
    inout fun taken(): Int { val r = this.rs.removeLastOrNull()
        if (r != null) { return r.id }
        return -1 }
    inout fun order(): Unit { this.xs.sort() }
    fun get(i: Int): Int = this.xs.getOrNull(i) ?: -1
    fun bound(i: Int): Int { val v = this.xs.getOrNull(i)
        if (v != null) { return v }
        return -9 }
}
class Stack<T>(var xs: MutableList<T>) {
    inout fun push(own v: T): Unit { this.xs.add(v) }
    inout fun pop(): T? = this.xs.removeLastOrNull()
}
fun main(): Unit {
    val h = Host(mutableListOf(5, 3, 9, 1), mutableListOf(Res(1), Res(2), Res(3)))
    h.order()
    println("${h.get(0)} ${h.get(3)} ${h.get(4)} ${h.bound(1)} ${h.bound(-1)}")
    println("${h.last()} ${h.first()} ${h.at(5)} ${h.at(0)} ${h.last()} ${h.last()}")
    h.discard()
    println("${h.taken()}")
    println("end")
    val s = Stack<Int>(mutableListOf<Int>())
    s.push(4)
    println("${s.pop() ?: -1} ${s.pop() ?: -1}")
}
"#,
        b"1 9 -1 3 -9\n9 1 -1 3 5 -1\ndrop 3\ndrop 2\n2\nend\n4 -1\ndrop 1\n",
    );
}

/// 键可以直接取自另一个对象的字段：只借用，不移走。
#[test]
fn a_map_is_queried_by_an_object_field_key() {
    assert_both_native_entries(
        r#"class Card(val name: String, val id: Int) {}
class Pile(val c: Card) {}
class Store(var m: MutableMap<String, Int>, var ids: MutableMap<Int, Int>) {
    fun of(c: Card): Int = this.m[c.name] ?: -1
    fun ofId(c: Card): Int = this.ids[c.id] ?: -1
    fun has(c: Card): Boolean = c.name in this.m
    inout fun del(c: Card): Int = this.m.remove(c.name) ?: -1
}
fun read(c: Card, m: Map<String, Int>): Int = m[c.name] ?: -5
fun main(): Unit {
    var m = mutableMapOf<String, Int>("a" to 1)
    val c = Card("a", 3)
    val p = Pile(Card("a", 4))
    println("${m[c.name] ?: 0} ${m.contains(c.name)} ${c.name in m} ${m[p.c.name] ?: 0}")
    val r = m.remove(c.name)
    println("${r ?: 0} ${c.name}")
    val s = Store(mutableMapOf<String, Int>("a" to 7), mutableMapOf<Int, Int>(3 to 8))
    println("${s.of(c)} ${s.ofId(c)} ${s.has(c)} ${s.del(c)} ${s.has(c)}")
    println("${read(c, mapOf<String, Int>("a" to 6))}")
}
"#,
        b"1 true true 1\n1 a\n7 8 true 7 false\n6\n",
    );
}

/// 键与 Map 取自同一个对象：两个字段互不重叠，移除期间键只借用，旧值只析构一次。
/// 多层字段按公共父对象分开借用，与所有者是局部、`this` 还是 `inout` 形参无关。
#[test]
fn a_map_field_is_changed_by_a_sibling_field_key() {
    assert_both_native_entries(
        r#"class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
value class Tag(val text: String, val n: Int)
class Inner(var m: MutableMap<String, Res>, var s: String, val t: Tag) {}
class Host(var m: MutableMap<String, Res>, val s: String, var i: Inner, var j: Inner) {
    inout fun all(): Unit {
        this.m.remove(this.s)
        this.i.m.remove(this.s)
        this.j.m.remove(this.i.s)
        println("this ${this.m.size} ${this.i.m.size} ${this.j.m.size}")
    }
}
fun through(inout h: Host): Unit {
    h.m.remove(h.i.s)
    h.i.m.remove(h.i.s)
    h.j.m.remove(h.j.t.text)
    println("inout ${h.m.size} ${h.i.m.size} ${h.j.m.size}")
}
fun host(n: Int): Host { return Host(mutableMapOf("k" to Res(n)), "k",
    Inner(mutableMapOf("k" to Res(n + 1)), "k", Tag("k", 1)),
    Inner(mutableMapOf("k" to Res(n + 2)), "k", Tag("k", 2))) }
fun main(): Unit {
    val h = host(1)
    h.m.remove(h.s)
    val taken = h.i.m.remove(h.i.s)
    if (taken != null) { println("taken ${taken.id}") }
    h.j.m.remove(h.i.t.text)
    println("local ${h.m.size} ${h.i.m.size} ${h.j.m.size} ${h.s} ${h.i.s}")
    h.m.put(h.i.s.clone(), Res(4))
    h.m[h.s.clone()] = Res(5)
    println("${h.s in h.m} ${h.m.contains(h.i.s)} ${h.i.t.text !in h.i.m}")
    h.m.remove(h.s)
    val a = host(10)
    a.all()
    var b = host(20)
    through(&b)
    println("end")
}
"#,
        b"drop 1\ntaken 2\ndrop 3\nlocal 0 0 0 k k\ndrop 4\ntrue true true\ndrop 5\ndrop 10\ndrop 11\ndrop 12\nthis 0 0 0\ndrop 20\ndrop 21\ndrop 22\ninout 0 0 0\nend\ndrop 2\n",
    );
}

/// 只读方法、借用形参与 `val` 字段没有独占权；同一字段不能在一次访问里既借出又读取。
#[test]
fn shared_receivers_and_overlapping_loans_stay_refused() {
    const HELPERS: &str = "fun push(inout xs: MutableList<Int>, n: Int): Unit { xs.add(n) }\nfun two(inout a: MutableList<Int>, inout b: MutableList<Int>): Unit { a.add(1)\n b.add(2) }\nfun text(inout xs: MutableList<Int>, s: String): Unit { xs.add(s.length) }\n";
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    let fields =
        "var m: MutableMap<String, Int>, var xs: MutableList<Int>, var s: String, var i: Inner";
    for (method, expected) in [
        ("fun f(): Unit { this.m[\"a\"] = 1 }", "L0134"),
        ("fun f(): Unit { this.m.put(\"a\", 1) }", "L0134"),
        ("fun f(): Unit { this.m.remove(\"a\") }", "L0134"),
        ("fun f(): Unit { this.xs.removeLastOrNull() }", "L0134"),
        ("fun f(): Unit { push(&this.xs, 1) }", "L0134"),
        ("inout fun f(): Unit { two(&this.xs, &this.xs) }", "L0135"),
        (
            "inout fun f(): Unit { push(&this.xs, this.xs.size) }",
            "L0135",
        ),
        ("inout fun f(): Unit { this.i.v.add(1) }", "L0134"),
        // 多层字段须独占整个父对象，暂不与同一根的其他借用同时存在。
        (
            "inout fun f(): Unit { two(&this.i.xs, &this.i.ys) }",
            "UnsupportedNode",
        ),
        (
            "inout fun f(): Unit { text(&this.i.xs, this.s) }",
            "UnsupportedNode",
        ),
    ] {
        fs::write(
            &source,
            format!(
                "{HELPERS}class Inner(var xs: MutableList<Int>, var ys: MutableList<Int>, val v: MutableList<Int>) {{}}\nclass Host({fields}) {{ {method} }}\nfun main(): Unit {{ val h = Host(mutableMapOf<String, Int>(), mutableListOf(1), \"s\", Inner(mutableListOf(1), mutableListOf(1), mutableListOf(1)))\n h.f() }}\n"
            ),
        )
        .expect("source write");
        let output = run([OsStr::new("run"), source.as_os_str()]);
        assert!(!output.status.success(), "{method}: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(expected),
            "{method}: {output:?}"
        );
    }
}
