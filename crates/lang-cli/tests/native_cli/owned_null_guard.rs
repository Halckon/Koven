//! SPEC-1364：自有局部与 `own` 形参判空后的读取，与借用形参一致。
use super::assert_both_native_entries;

const HELPERS: &str = r#"class Res(val id: Int) {
    deinit() { println("drop ${this.id}") }
    fun big(): Boolean = this.id > 3
}
fun text(present: Boolean): String? { if (present) { return "a" + "b" }
    return null }
fun res(id: Int): Res? { if (id > 0) { return Res(id) }
    return null }
fun list(first: Int): MutableList<Int>? { if (first > 0) { return mutableListOf(first) }
    return null }
fun trace(value: Boolean): Boolean { println("eval ${value}")
    return value }
"#;

fn check(body: &str, expected: &[u8]) {
    assert_both_native_entries(&format!("{HELPERS}{body}"), expected);
}

/// `s == null || …` 的右侧、`else` 分支与早退之后都能读取，且右侧只在非空时求值。
#[test]
fn null_or_condition_narrows_the_right_side_and_the_false_edge() {
    check(
        r#"fun size(own s: String?): Int {
    if (s == null || s.isEmpty()) { return 0 }
    return s.length
}
fun main(): Unit {
    val s = text(true)
    if (s == null || s.isEmpty()) { println("empty") } else { println("text ${s.length}") }
    val n = text(false)
    if (n == null || trace(n.isEmpty())) { println("empty") } else { println("text") }
    println("${size(text(true))} ${size(null)} ${size("")}")
    var i = 0
    while (i < 3) {
        val each = text(i != 1)
        i += 1
        if (each == null || each.isEmpty()) { continue }
        println("item ${i} ${each.length}")
    }
}
"#,
        b"text 2\nempty\n2 0 0\nitem 1 2\nitem 3 2\n",
    );
}

/// 多个可空值串联、外层再接 `&&`，以及不作控制条件的布尔值：证明只在成立的范围内有效。
#[test]
fn proofs_end_where_the_surrounding_condition_stops_guaranteeing_them() {
    check(
        r#"fun main(): Unit {
    val a = text(true)
    val b = text(true)
    if (a == null || b == null || a.length > b.length) { println("no") } else { println("${a.length + b.length}") }
    if ((a == null || a.isEmpty()) && trace(true)) { println("no") } else { println("outer ${a == null}") }
    if (a != null && (b == null || b.length < a.length)) { println("no") } else { println("inner") }
    val both = a != null && !a.isEmpty()
    val either = b == null || b.isEmpty()
    println("${both} ${either}")
    println(if (!(a == null || a.isEmpty())) "text" else "empty")
}
"#,
        b"4\nouter false\ninner\ntrue false\ntext\n",
    );
}

/// 资源类在三条路径上都只析构一次，早退之后仍可读取。
#[test]
fn guarded_resources_are_dropped_once_on_every_path() {
    check(
        r#"fun visit(id: Int): Unit {
    val r = res(id)
    if (r == null || r.big()) {
        println("skip")
        return
    }
    println("use ${r.id}")
}
fun direct(): Unit {
    val r = res(3)
    if (r == null) { return }
    println("direct ${r.id} ${r.big()}")
}
fun main(): Unit {
    visit(0)
    visit(2)
    visit(5)
    direct()
}
"#,
        b"skip\nuse 2\ndrop 2\nskip\ndrop 5\ndirect 3 false\ndrop 3\n",
    );
}

/// 右侧移走或改写所有者后，原来的证明不再可用。
#[test]
fn moving_or_replacing_the_owner_ends_the_proof() {
    check(
        r#"fun eat(own s: String): Boolean { println("eat ${s}")
    return s.isEmpty() }
fun main(): Unit {
    val s = text(true)
    if (s == null || eat(s)) { println("no") } else { println("eaten") }
    var t = text(true)
    if (t == null || t.length > 1) { t = "x" + "yz" }
    println(t ?: "none")
}
"#,
        b"eat ab\neaten\nxyz\n",
    );
}

/// 判空后的容器：自有局部与借用形参都能读长度和元素。
#[test]
fn narrowed_containers_expose_size_and_elements() {
    check(
        r#"fun total(xs: MutableList<Int>?): Int {
    if (xs == null || xs.size == 0) { return 0 }
    return xs[0] + xs.size
}
fun main(): Unit {
    val xs = list(4)
    if (xs != null && xs.size > 0) { println("${xs[0]}") }
    val ys = list(6)
    if (ys == null) { return }
    println("${ys[0]} ${ys.size}")
    println("${total(list(3))} ${total(null)}")
}
"#,
        b"4\n6 1\n4 0\n",
    );
}

/// 同一控制的每条出边都析构同一个已证明非空的所有者：视图在分叉前归还，各边一致。
#[test]
fn every_edge_of_a_split_ends_the_inherited_proof() {
    check(
        r#"fun again(own xs: List<Int>?): Int {
    if (xs == null) { return 0 }
    if (xs == null) { return 9 }
    return 1
}
fun chained(p: Boolean, q: Boolean): Unit {
    val a = text(p)
    val b = text(q)
    if (a == null || b == null) { println("no") } else if (a == null) { println("odd") } else { println("yes") }
}
fun shorted(own a: String?, b: Boolean, c: Boolean): Unit {
    if (a == null || b) { println(a ?: "nil") } else if (b || c) { println("other") }
}
fun safe(own a: String?, c: Boolean, n: Int): Unit {
    if (a == null || c) { println(a ?: "nil") } else { println("${res(n)?.id ?: 0}") }
}
fun main(): Unit {
    println("${again(null)} ${again(listOf(1))}")
    chained(true, true)
    chained(false, true)
    chained(true, false)
    shorted(null, true, true)
    shorted(text(true), false, true)
    safe(text(true), false, 2)
    safe(text(true), false, 0)
    safe(text(true), true, 2)
}
"#,
        b"0 1\nyes\nno\nno\nnil\nother\ndrop 2\n2\n0\nab\n",
    );
}

/// 循环体内的 `return`、`break` 只结束自己路径上的视图；其余路径和循环之后仍可读取。
#[test]
fn leaving_a_loop_keeps_the_proof_on_the_other_paths() {
    check(
        r#"fun once(own a: String?, b: Boolean): Unit {
    if (a == null || b) { println(a ?: "nil") } else { while (true) { println("loop")
        return } }
}
fun main(): Unit {
    once(null, true)
    once(text(true), false)
    val r = res(9)
    if (r == null) { return }
    var i = 0
    while (i < 3) {
        i += 1
        if (r.id == 9) {
            println("read ${r.id}")
            if (i == 2) { break }
            continue
        }
        return
    }
    for (j in 0..<3) {
        if (r.id == 1) { return }
        if (j == 1) { break }
        println("for ${r.id}")
    }
    loop {
        i += 1
        if (i == 4) { break }
        if (i > 9) { return }
    }
    println("after ${r.id} ${i}")
}
"#,
        b"nil\nloop\nread 9\nread 9\nfor 9\nafter 9 4\ndrop 9\n",
    );
}

/// `rc.value` 作方法接收者时借用载荷：不移出、不重复析构，嵌套实参与判空后的 `Rc` 同样可用。
#[test]
fn rc_payload_methods_borrow_the_shared_payload() {
    check(
        r#"class Counter(val n: Int) {
    fun add(k: Int): Int = this.n + k
    fun label(own s: String): String = s + "!"
}
fun shared(id: Int): Rc<Res>? { if (id > 0) { return Rc(Res(id)) }
    return null }
fun show(r: Rc<Res>?): Unit { if (r != null) { println("${r.value.big()}") } else { println("none") } }
fun main(): Unit {
    val c = Rc(Counter(5))
    println("${c.value.add(c.value.add(1))} ${c.value.label("x")}")
    show(shared(2))
    show(shared(0))
    val r = shared(3)
    if (r == null || r.value.big()) { return }
    val other = r.share()
    println("${(other.value).big()} ${r.value.id}")
}
"#,
        b"11 x!\nfalse\ndrop 2\nnone\nfalse 3\ndrop 3\n",
    );
}
