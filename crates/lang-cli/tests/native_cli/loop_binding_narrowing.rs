//! SPEC-1395：`for` 循环绑定与解构绑定是稳定 place，判空与 `is` 之后按收窄类型只读使用。
use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};

const HELPERS: &str = r#"import koven.algorithms.*
class Res(val n: Int, val s: String) { deinit() { println("~${this.n}") } }
class Cell(var n: Int)
enum class Ev { Num(n: Int), Txt(s: String), Obj(r: Res), None }
value class Pt(val x: Int?, val s: String?)
value class Pe(val a: Ev, val b: Result<Int, String>)
fun len(s: String): Int { return s.length }
"#;

fn check(body: &str, expected: &[u8]) {
    assert_both_native_entries(&format!("{HELPERS}{body}"), expected);
}

/// 可空标量元素：三种顺序容器与视图，正反两种判空、早退与短路。
#[test]
fn nullable_scalar_elements_narrow_in_loops() {
    check(
        r#"fun first(xs: List<Int?>): Int {
    for (x in xs) { if (x != null) { return x } }
    return -1
}
fun view(v: View<Int?>): Unit {
    for (x in v) { if (x != null) { println("v${x}") } }
}
fun main(): Unit {
    val xs: List<Int?> = listOf(1, null, 3)
    var t = 0
    for (x in xs) { if (x != null) { t = t + x } }
    println("${t}")
    for (x in xs) {
        if (x == null) { println("nil"); continue }
        println("${x + 1}")
    }
    val ys: Array<Int?> = arrayOf(4, null)
    for (y in ys) { if (y != null && y > 3) { println("${y * 2}") } }
    val zs: MutableList<Int?> = mutableListOf(null, 6)
    for (z in zs) {
        when (z) {
            null -> println("none")
            else -> println("${z - 1}")
        }
    }
    view(xs.drop(1))
    println("${first(listOf(null, 9))} ${first(listOf())}")
}
"#,
        b"4\n2\nnil\n4\n8\nnone\n5\nv3\n9 -1\n",
    );
}

/// 自有元素只在循环体内借用：反复读取后容器仍完整，每个元素恰好析构一次。
#[test]
fn owned_nullable_elements_stay_in_the_container() {
    check(
        r#"fun main(): Unit {
    val names: List<String?> = listOf("ab", null, "c")
    for (s in names) { if (s != null) { println("${s} ${s.length} ${len(s)}") } }
    val xs: List<Res?> = listOf(Res(1, "a"), null, Res(2, "b"))
    for (x in xs) { if (x != null) { println("${x.n} ${x.s}") } }
    for (x in xs) {
        if (x == null) { println("nil"); continue }
        println(x.s)
    }
    for (x in xs) {
        when (x) {
            null -> println("none")
            else -> println("w${x.s}")
        }
    }
    println("end")
}
"#,
        b"ab 2 2\nc 1 1\n1 a\n2 b\na\nnil\nb\nwa\nnone\nwb\nend\n~2\n~1\n",
    );
}

/// 收窄视图仍活动时离开本轮或整个循环：`continue`、`break`、`return` 与 `?` 都先归还再析构。
#[test]
fn early_exits_release_the_narrowed_view() {
    check(
        r#"fun pick(xs: List<String?>): String {
    for (x in xs) {
        if (x == null) { continue }
        if (x == "b") { return x.clone() }
        println(x)
    }
    return "none"
}
fun check(n: Int): Result<Int, String> {
    if (n > 2) { return Err("big") }
    return Ok(n)
}
fun total(es: List<Ev>): Result<Int, String> {
    var t = 0
    for (e in es) {
        if (e !is Ev.Obj) { continue }
        t += check(e.r.n)?
        println(e.r.s)
    }
    return Ok(t)
}
fun show(r: Result<Int, String>): Unit {
    when (r) {
        is Ok -> println("${r.success}")
        is Err -> println(r.error)
    }
}
fun main(): Unit {
    println(pick(listOf("a", null, "b", "c")))
    val xs: List<Res?> = listOf(Res(1, "a"), null, Res(2, "b"), Res(3, "c"))
    for (x in xs) {
        if (x == null) { continue }
        if (x.n == 2) { println("stop"); break }
        println(x.s)
    }
    show(total(listOf(Ev.Obj(Res(2, "d")), Ev.None)))
    show(total(listOf(Ev.Obj(Res(1, "e")), Ev.Obj(Res(9, "z")))))
    println("end")
}
"#,
        b"a\nb\na\nstop\nd\n~2\n2\ne\n~9\n~1\nbig\nend\n~3\n~2\n~1\n",
    );
}

/// 枚举与 `Result` 元素：带 String 或资源载荷时，`when` 与 `if` 的 `is` 都能读到载荷。
#[test]
fn enum_and_result_elements_narrow_by_case() {
    check(
        r#"fun find(es: List<Ev>): Int {
    for (e in es) { if (e is Ev.Num && e.n > 1) { return e.n } }
    return -1
}
fun events(): List<Ev> { return listOf(Ev.Obj(Res(8, "x")), Ev.Num(2)) }
fun main(): Unit {
    val es = listOf(Ev.Num(1), Ev.Txt("ab"), Ev.Obj(Res(7, "r")), Ev.None)
    for (e in es) {
        when (e) {
            is Ev.Num -> println("${e.n}")
            is Ev.Txt -> println("${e.s} ${e.s.length}")
            is Ev.Obj -> println("${e.r.n} ${e.r.s}")
            is Ev.None -> println("none")
        }
    }
    println("${find(es)}")
    val rs: List<Result<Res, String>> = listOf(Ok(Res(3, "ok")), Err("bad"))
    for (r in rs) {
        when (r) {
            is Ok -> println(r.success.s)
            is Err -> println(r.error)
        }
    }
    for (e in events()) { if (e is Ev.Obj) { println(e.r.s) } else { println("-") } }
    println("end")
}
"#,
        b"1\nab 2\n7 r\nnone\n-1\nok\nbad\nx\n-\n~8\nend\n~3\n~7\n",
    );
}

/// 循环解构、Map 分量与局部解构引入的绑定同样收窄。
#[test]
fn destructured_bindings_narrow() {
    check(
        r#"fun main(): Unit {
    val ps = listOf(Pt(1, "a"), Pt(null, "bb"), Pt(3, null))
    var t = 0
    for ((x, s) in ps) {
        if (x != null) { t = t + x }
        if (s != null) { println(s) }
    }
    println("${t}")
    val m: Map<String, Int?> = mapOf("k" to 5, "z" to null)
    for ((k, v) in m) { if (v != null) { println("${k}${v}") } }
    val (x, s) = Pt(4, "q")
    if (x != null) { println("${x + 1}") }
    if (s != null) { println("${s} ${s.length}") }
    val (a, b) = Pe(Ev.Obj(Res(6, "p")), Ok(9))
    if (a is Ev.Obj) { println(a.r.s) }
    if (b is Ok) { println("${b.success}") }
    println("end")
}
"#,
        b"a\nbb\n4\nk5\n5\nq 1\np\n9\nend\n~6\n",
    );
}

/// 收窄不给出移动、写入的权利，事实也不越过建立它的分支或进入下一轮。
#[test]
fn narrowed_loop_bindings_stay_readonly_and_per_iteration() {
    let directory = TestDirectory::create();
    let source = directory.join("boundary.ko");
    for (body, expected) in [
        (
            "val xs: List<String?> = listOf(\"a\"); for (x in xs) { if (x != null) { eat(x) } }",
            "L0133",
        ),
        (
            "val es = listOf(Ev.Obj(Res(1, \"r\"))); for (e in es) { if (e is Ev.Obj) { keep(e.r) } }",
            "L0133",
        ),
        (
            "val es = listOf(Ev.Obj(Res(1, \"r\"))); for (e in es) { if (e is Ev.Obj) { val q = e.r } }",
            "L0133",
        ),
        (
            "val xs: MutableList<Cell?> = mutableListOf(Cell(1)); for (x in xs) { if (x != null) { x.n = 3 } }",
            "L0134",
        ),
        (
            "val xs: List<Int?> = listOf(1); for (x in xs) { if (x != null) { println(\"${x + 1}\") }; println(\"${x + 1}\") }",
            "L0085",
        ),
        (
            "val xs: List<Int?> = listOf(1); for (x in xs) { println(\"${x + 1}\"); if (x == null) { break } }",
            "L0085",
        ),
    ] {
        fs::write(
            &source,
            format!(
                "{HELPERS}fun eat(own s: String): Unit {{ println(s) }}\nfun keep(own r: Res): Unit {{ println(r.s) }}\nfun main(): Unit {{ {body} }}\n"
            ),
        )
        .unwrap();
        let output = run([OsStr::new("check"), source.as_os_str()]);
        assert_eq!(output.status.code(), Some(1), "{body}\n{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(expected),
            "{body}\n{output:?}"
        );
    }
}

/// SPEC-1522：排除一个 case 后离开，形参、`for` 与解构绑定可读另一个 case 的载荷。
/// 载荷只借用：资源随原所有者析构一次，早退不影响次序；`own` 形参可以交出载荷。
#[test]
fn excluding_a_case_reads_the_remaining_payload() {
    check(
        r#"enum class Step { Skip, Run(r: Res) }
enum class Word { Mark(z: Int), Text(s: String) }
value class Pair(val w: Word, val k: Int)
fun show(s: Step): Unit {
    if (s is Step.Skip) { println("skip"); return }
    println("${s.r.n}${s.r.s}")
    when (s) { is Step.Skip -> println("never")
        is Step.Run -> println("again ${s.r.n}") }
}
fun text(own w: Word): String {
    if (w is Word.Mark) { return "mark" }
    return w.s
}
fun checked(r: Result<Int, String>): Int {
    if (r is Err) { println("err ${r.error}"); return -1 }
    return r.success
}
fun main(): Unit {
    val steps = listOf(Step.Run(Res(1, "a")), Step.Skip, Step.Run(Res(2, "b")))
    for (s in steps) { if (s is Step.Skip) { continue }
        println("r${s.r.n}") }
    for (s in steps) { if (s is Step.Skip) { break }
        println("b${s.r.n}") }
    show(Step.Run(Res(3, "c")))
    show(Step.Skip)
    println(text(Word.Text("moved")))
    println(text(Word.Mark(1)))
    val m = mapOf("x" to Word.Text("in"), "y" to Word.Mark(2))
    for ((k, w) in m) { if (w is Word.Mark) { continue }
        println("${k}=${w.s}") }
    println("${checked(Ok(5))} ${checked(Err("no"))}")
    val (w, k) = Pair(Word.Text("d"), 9)
    if (w is Word.Mark) { return }
    println("${w.s}${k}")
}
"#,
        b"r1\nr2\nb1\n3c\nagain 3\n~3\nskip\nmoved\nmark\nx=in\nerr no\n5 -1\nd9\n~2\n~1\n",
    );
}

/// 局部解构得到的可空绑定可作 Elvis 左侧：载荷移出一次，另一个分量仍按逆序析构。
#[test]
fn destructured_bindings_fall_back_through_elvis() {
    check(
        r#"value class Pair(val a: Res?, val b: Res?)
fun res(k: Int): Res? = if (k == 0) null else Res(k, "s")
fun show(own p: Pt): Unit { val (x, s) = p
    println(s ?: "z")
    println("${x ?: 7}") }
fun pick(k: Int): Int { val (a, b) = Pair(res(k), res(2))
    val c = a ?: return -1
    println("${c.n} ${b == null}")
    return c.n }
fun join(k: Int): Unit { val (a, b) = Pair(res(4), res(k))
    val c = b ?: Res(9, "d")
    println("got ${c.n}") }
fun main(): Unit {
    show(Pt(1, "x"))
    show(Pt(null, null))
    println("${pick(0)}")
    println("${pick(1)}")
    join(0)
    join(5)
    for (i in 0..2) {
        val (a, b) = Pair(res(i), res(8))
        val d = a ?: continue
        println("turn ${d.n}")
    }
}
"#,
        b"x\n1\nz\n7\n~2\n-1\n1 false\n~1\n~2\n1\ngot 9\n~9\n~4\ngot 5\n~5\n~4\n~8\nturn 1\n~1\n~8\nturn 2\n~2\n~8\n",
    );
}
