//! SPEC-1394：可空的 MoveOnly 值类判空后等同非空——读字段、调方法、借用、移走与 Elvis。
use super::assert_both_native_entries;

const RECORD: &str = r#"class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
value class Inner(val tag: String, val n: Int)
value class Rec(val name: String, val res: Res, val inner: Inner) {
    fun title(): String { return "<${this.name}>" }
    fun big(): Boolean = this.inner.n > 10
}
fun find(k: Int): Rec? {
    if (k == 0) { return null }
    return Rec("r${k}", Res(k), Inner("t${k}", k * 10))
}
fun show(r: Rec): Unit { println("${r.name}/${r.res.id}/${r.inner.tag}/${r.inner.n}") }
fun eat(own r: Rec): Unit { println("eat ${r.name}") }
fun size(s: String): Int = s.length
"#;

fn assert_record_program(body: &str, stdout: &[u8]) {
    assert_both_native_entries(&format!("{RECORD}{body}"), stdout);
}

/// `if`、早退与 `when` 的非空分支都只借用载荷：读完仍归原绑定，作用域结束时析构一次。
#[test]
fn a_narrowed_local_reads_fields_and_calls_methods() {
    assert_record_program(
        r#"fun inside(k: Int): Unit {
    val u = find(k)
    if (u != null) {
        println(u.name)
        println("${u.res.id} ${u.inner.n} ${size(u.name)} ${size(u.inner.tag)}")
        println(u.inner.tag)
        println(u.title())
        println("${u.big()}")
    } else { println("none") }
    println("end")
}
fun early(k: Int): Int {
    val u = find(k)
    if (u == null) { return -1 }
    println(u.name)
    show(u)
    show(u)
    return u.inner.n + u.name.length
}
fun arms(k: Int): Unit {
    val u = find(k)
    when (u) {
        null -> println("none")
        else -> { println(u.name)
            println("${u.inner.n}")
            show(u) }
    }
    println("end")
}
fun main(): Unit {
    inside(0)
    inside(2)
    println("${early(0)}")
    println("${early(3)}")
    arms(0)
    arms(4)
}
"#,
        b"none\nend\nr2\n2 20 2 2\nt2\n<r2>\ntrue\nend\ndrop 2\n-1\nr3\nr3/3/t3/30\nr3/3/t3/30\ndrop 3\n32\nnone\nend\nr4\n40\nr4/4/t4/40\nend\ndrop 4\n",
    );
}

/// 左侧调用交出整个可空值：非空边把载荷移入绑定，空边右侧求值或离开；载荷里的资源各析构一次。
#[test]
fn a_nullable_result_joins_or_exits_through_elvis() {
    assert_record_program(
        r#"fun note(s: String): Int { println("note ${s}")
    return 9 }
fun exit(k: Int): Int {
    val r = find(k) ?: return note("exit")
    println(r.name)
    return r.inner.n
}
fun named(k: Int): Unit {
    val a = find(k)
    val b = a ?: return
    println(b.name)
}
fun main(): Unit {
    println("${exit(0)} ${exit(1)}")
    named(0)
    named(2)
    val kept = find(3) ?: Rec("no", Res(note("skipped")), Inner("n", 0))
    val made = find(0) ?: Rec("made", Res(note("made")), Inner("m", 1))
    println("${kept.name} ${made.name}")
    show(find(0) ?: Rec("arg", Res(8), Inner("a", 1)))
    for (i in 0..1) {
        val w = find(i) ?: continue
        println("loop ${w.name}")
    }
    println("end")
}
"#,
        b"note exit\nr1\ndrop 1\n9 10\nr2\ndrop 2\nnote made\nr3 made\narg/8/a/1\ndrop 8\nloop r1\ndrop 1\nend\ndrop 9\ndrop 3\n",
    );
}

/// 判空后整体移走（移入绑定、`own` 实参、`return`）之后，原绑定不再析构载荷。
#[test]
fn a_narrowed_value_moves_out_whole() {
    assert_record_program(
        r#"fun back(k: Int): Rec {
    val u = find(k)
    if (u != null) { return u }
    return Rec("new", Res(70), Inner("i", 0))
}
fun taken(own u: Rec?): Unit {
    if (u != null) { println(u.name)
        eat(u)
    } else { println("none") }
    println("taken")
}
fun main(): Unit {
    val a = back(1)
    val b = back(0)
    println("${a.name} ${b.name}")
    taken(find(2))
    taken(null)
    val whole = find(3)
    if (whole != null) { val d = whole
        println(d.name) }
    var c = find(4)
    if (c != null) { println(c.name) }
    c = null
    println("end")
}
"#,
        b"r1 new\nr2\neat r2\ndrop 2\ntaken\nnone\ntaken\nr3\ndrop 3\nr4\ndrop 4\nend\ndrop 70\ndrop 1\n",
    );
}

/// L20：从容器取出的可空元素；以及 `List<T>?`、`MutableList<T>?` 判空后在插值里读元素。
#[test]
fn removed_elements_and_nullable_lists_are_readable() {
    assert_record_program(
        r#"fun names(k: Int): List<String>? {
    if (k == 0) { return null }
    return listOf("a${k}", "b")
}
fun records(k: Int): MutableList<Rec>? {
    val r = find(k) ?: return null
    return mutableListOf(r)
}
fun main(): Unit {
    var xs = mutableListOf(Rec("a", Res(1), Inner("p", 1)), Rec("b", Res(2), Inner("q", 2)))
    val y = xs.removeAtOrNull(0)
    if (y != null) { println("${y.name} ${y.res.id}")
        eat(y) }
    val z = xs.removeLastOrNull() ?: return
    show(z)
    val w = xs.removeLastOrNull()
    println("${w == null} ${xs.size}")
    val n = names(2)
    if (n != null) { println("${n[0]} ${n[1]} ${n.size}") }
    if (names(0) == null) { println("no names") }
    val r = records(5)
    if (r != null) { println("${r[0].name} ${r[0].res.id}")
        show(r[0]) }
    println("end")
}
"#,
        b"a 1\neat a\ndrop 1\nb/2/q/2\ntrue 0\na2 b 2\nno names\nr5 5\nr5/5/t5/50\nend\ndrop 5\ndrop 2\n",
    );
}

/// 判空后的读取与非空自有局部走同一借用路径：`r.name.length`、字段作借用实参。
#[test]
fn owned_value_class_locals_lend_their_fields() {
    assert_record_program(
        r#"fun id(r: Res): Int = r.id
fun deep(i: Inner): Int = i.n
fun len(k: Int): Int {
    val r = find(k) ?: return 0
    val n = r.name.length
    return n + r.name.length
}
fun main(): Unit {
    val r = Rec("abc", Res(1), Inner("t", 2))
    println("${r.name.length} ${r.name.isEmpty()} ${id(r.res)} ${deep(r.inner)}")
    val u = find(4)
    if (u != null) { println("${u.name.length} ${id(u.res)} ${deep(u.inner)}") }
    println("${len(0)} ${len(3)}")
    println("end")
}
"#,
        b"3 false 1 2\n2 4 40\ndrop 3\n0 4\nend\ndrop 4\ndrop 1\n",
    );
}

/// 途经值类的多层 `String` 字段作接收者或借用实参：形参、判空后、局部、`this`、元素与循环绑定。
#[test]
fn nested_value_class_strings_lend_in_place() {
    assert_record_program(
        r#"value class Wrap(val v: Inner, val k: Int) {
    fun len(): Int = this.v.tag.length + size(this.v.tag)
    fun room(): Int { if (this.v.tag.isEmpty()) { return -1 }
        return this.k - this.v.tag.length }
}
value class Name(val s: String) { fun len(): Int = this.s.length }
class Host(val w: Wrap)
fun lent(w: Wrap): Int = w.v.tag.length + size(w.v.tag)
fun taken(own w: Wrap): Int = w.v.tag.length
fun maybe(w: Wrap?): Int { if (w == null || w.v.tag.isEmpty()) { return 0 }
    return w.v.tag.length }
fun host(h: Host): Int = h.w.v.tag.length + h.w.len()
fun main(): Unit {
    val w = Wrap(Inner("abc", 1), 9)
    println("${w.v.tag.length} ${lent(w)} ${w.len()} ${w.room()} ${maybe(Wrap(Inner("xyz", 1), 1))} ${maybe(null)} ${maybe(Wrap(Inner("", 1), 1))}")
    println("${host(Host(Wrap(Inner("ab", 1), 1)))} ${Name("four").len()}")
    val xs = listOf(Wrap(Inner("x", 1), 1), Wrap(Inner("yy", 1), 1))
    println("${xs[1].v.tag.length}")
    for (x in xs) { println("${x.v.tag.length}") }
    println(w.v.tag)
    println("${taken(w)}")
}
"#,
        b"3 6 6 6 3 0 0\n6 4\n2\n1\n2\nabc\n3\n",
    );
}
