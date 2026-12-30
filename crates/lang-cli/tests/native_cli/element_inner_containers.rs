//! SPEC-1574：容器元素的字段本身是容器或对象时的改写、借出、遍历与下标读写。
//! 借用按整个最外层元素登记，字段与内层下标由后端从表达式重新投影。每例都跑单文件与项目两个入口。
use super::element_place_internal_errors::run_single_and_project;
use super::*;

const RECORDS: &str = r#"class R(var n: Int, var name: String) { deinit() { println("dR${n}") }
 inout fun hit(x: Int): Unit { n += x }
 inout fun get(x: Int): Int { n += x; return n }
 fun show(): Int = n }
class P(var xs: MutableList<Int>, var r: R, var rs: MutableList<R>, var n: Int, var xss: MutableList<MutableList<Int>>, var m: MutableMap<String, Int>) { deinit() { println("dP${n}") } }
class H(var ps: MutableList<P>, var k: Int)
class O(var h: H)
fun r(n: Int): R = R(n, "s${n}")
fun p(n: Int): P = P(mutableListOf(n, n + 1), r(n * 10), mutableListOf(r(n * 100), r(n * 100 + 1)), n, mutableListOf(mutableListOf(n), mutableListOf(n + 5)), mutableMapOf("a" to n))
fun ps(): MutableList<P> = mutableListOf(p(1), p(2))
fun inc(inout x: Int): Unit { x += 1 }
fun incR(inout x: R): Unit { x.n += 1 }
fun push(inout x: MutableList<Int>, v: Int): Unit { x.add(v) }
fun wipe(inout ps: MutableList<P>): Int { ps.clear(); return 0 }
fun idx(i: Int): Int { println("i${i}"); return i }
fun arg(i: Int): Int { println("a${i}"); return i }
fun sum(xs: MutableList<Int>): Int { var s = 0; for (x in xs) { s += x }; return s }
fun peek(r: R): Int = r.n
"#;

/// `ps()` 没有被改写时的析构次序：元素逆序，元素之内也逆序。
const FIRST: &str = "dP1\ndR101\ndR100\ndR10\n";
const BOTH: &str = "dP2\ndR201\ndR200\ndR20\ndP1\ndR101\ndR100\ndR10\n";

fn both(cases: &[(&str, String)]) {
    for (body, expected) in cases {
        assert_both_native_entries(&format!("{RECORDS}{body}"), expected.as_bytes());
    }
}

/// 两个入口都以 `message` 拒绝，且没有用户输出。
fn rejected(cases: &[(&str, &str)]) {
    for (body, message) in cases {
        let source = format!("{RECORDS}{body}");
        for output in run_single_and_project("run", &source) {
            assert_ne!(output.status.code(), Some(0), "{source}");
            assert!(output.stdout.is_empty(), "{source}");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains(message), "{stderr}\n{source}");
        }
    }
}

/// 一段依次用到全部写法的程序；`ps` 处换成容器所在的位置。
const TOUR: &str = r#"ps[idx(1)].xs.add(arg(4)); ps[1].xs.add(ps[1].n); println("${ps[1].xs.removeAt(0)}")
 ps[idx(1)].r.hit(arg(3)); println("${ps[1].r.get(ps[0].n)}")
 ps[idx(1)].xs[idx(0)] = arg(7); ps[idx(1)].xs[idx(0)] += arg(1); ps[1].xss[0][0] = 9
 ps[idx(1)].rs[idx(0)].n = arg(5); ps[1].rs[0].hit(1); ps[1].m["b"] = 3
 inc(&ps[idx(1)].n); incR(&ps[1].r); push(&ps[idx(1)].xs, arg(6)); inc(&ps[1].xs[1]); incR(&ps[1].rs[1])
 for (x in ps[0].xss[idx(1)]) { ps[1].xs.add(x); ps[1].r.hit(x); inc(&ps[1].n) }
 println("${sum(ps[1].xs)} ${ps[1].r.n} ${ps[1].rs[0].n} ${peek(ps[1].rs[1])} ${ps[1].rs[0].show()} ${sum(ps[1].xss[0])} ${ps[1].m.size} ${ps[1].n} ${ps[1].rs[1].name}")"#;

fn tour_output() -> String {
    let calls = "i1\na4\n2\ni1\na3\n24\ni1\ni0\na7\ni1\ni0\na1\ni1\ni0\na5\ni1\ni1\na6\ni1\n";
    // xs：[3, 4, 2] → [8, 5, 2, 6, 6]；r：20 + 3 + 1 + 1 + 6；n：2 + 1 + 1。
    format!("{calls}27 31 6 202 6 9 2 4 s201\ndP4\ndR202\ndR6\ndR31\n{FIRST}")
}

/// 容器是局部、字段、两层字段、`inout`、当前接收者的字段或判空后的绑定时结果相同。
#[test]
fn inner_places_work_from_every_container_origin() {
    let at = |place: &str| TOUR.replace("ps[", &format!("{place}["));
    for program in [
        format!("fun main() {{ val ps = ps(); {} }}", at("ps")),
        format!("fun main() {{ val h = H(ps(), 1); {} }}", at("h.ps")),
        format!("fun main() {{ val o = O(H(ps(), 1)); {} }}", at("o.h.ps")),
        format!(
            "fun f(inout ps: MutableList<P>): Unit {{ {} }}\nfun main() {{ var q = ps(); f(&q) }}",
            at("ps")
        ),
        format!(
            "fun f(inout h: H): Unit {{ {}; h.k += 1 }}\nfun main() {{ var h = H(ps(), 1); f(&h) }}",
            at("h.ps")
        ),
        format!(
            "class T(var ps: MutableList<P>) {{ inout fun f(): Unit {{ {} }} }}\nfun main() {{ var t = T(ps()); t.f() }}",
            at("this.ps")
        ),
        format!(
            "class T(var ps: MutableList<P>) {{ inout fun f(): Unit {{ {} }} }}\nfun main() {{ var t = T(ps()); t.f() }}",
            at("ps")
        ),
        format!(
            "fun mk(c: Boolean): MutableList<P>? = if (c) {{ ps() }} else {{ null }}\nfun main() {{ var g = mk(true); if (g != null) {{ {} }} }}",
            at("g")
        ),
    ] {
        assert_both_native_entries(&format!("{RECORDS}{program}"), tour_output().as_bytes());
    }
}

/// 元素之内再嵌套元素：替换与移出内层元素时，旧值恰好析构一次。
#[test]
fn inner_elements_are_replaced_removed_and_dropped_once() {
    both(&[
        (
            "fun main() { val ps = ps(); ps[1].rs[0] = r(5); println(\"-\"); val q = ps[1].rs.removeAt(1); println(\"${q.n}\"); ps[0].rs.clear(); println(\"=\") }",
            "dR200\n-\n201\ndR101\ndR100\n=\ndR201\ndP2\ndR5\ndR20\ndP1\ndR10\n".into(),
        ),
        (
            "fun main() { val ps = ps(); ps[1].rs.swap(0, 1); ps[1].rs.insertAt(0, r(7)); println(\"${ps[1].rs[0].n} ${ps[1].rs[1].n}\") }",
            format!("7 201\ndP2\ndR200\ndR201\ndR7\ndR20\n{FIRST}"),
        ),
        // 右值可以改写或整体替换所写容器所在的元素；写入落在改写后的位置。
        (
            "fun main() { val ps = ps(); ps[1].xs[0] = if (ps.size == 2) { ps[1].xs.add(8); 1 } else { 0 }; println(\"${sum(ps[1].xs)}\") }",
            format!("12\n{BOTH}"),
        ),
        (
            "fun main() { val ps = ps(); ps[1].xs[0] = if (ps.size == 2) { ps[1] = p(7); 1 } else { 0 }; println(\"${ps[1].xs[0]} ${ps[1].n}\") }",
            format!(
                "{}1 7\ndP7\ndR701\ndR700\ndR70\n{FIRST}",
                &BOTH[..BOTH.len() - FIRST.len()]
            ),
        ),
        // 三层元素。
        (
            "fun main() { val hs = mutableListOf(H(ps(), 1), H(mutableListOf(), 2)); hs[0].ps[1].rs[0].hit(hs[1].k); push(&hs[0].ps[1].xs, 3); hs[0].ps[0].xs[1] += 4; hs[1].ps.add(p(3)); println(\"${hs[0].ps[1].rs[0].n} ${sum(hs[0].ps[1].xs)} ${hs[0].ps[0].xs[1]}\") }",
            format!(
                "202 8 6\ndP3\ndR301\ndR300\ndR30\n{}",
                BOTH.replace("dR200", "dR202")
            ),
        ),
        // 两个常量下标不同的元素可以同时独占。
        (
            "fun two(inout a: MutableList<Int>, inout b: R): Unit { a.add(b.n); b.n = 0 }\nfun main() { val ps = ps(); two(&ps[0].xs, &ps[1].r); println(\"${sum(ps[0].xs)}\") }",
            format!("23\n{}", BOTH.replace("dR20\n", "dR0\n")),
        ),
    ]);
}

/// 可空、`String`、值类、数组、枚举与 `val` 字段。
#[test]
fn inner_fields_of_other_types_are_lent_and_written() {
    let types = r#"value class V(val a: Int, val b: Int)
enum class E { A, B }
class Q(var o: Int?, var s: String, var v: V, var e: E, var w: R?, var xs: Array<Int>, val l: List<R>, var vs: MutableList<V>, var ss: MutableList<String>)
fun q(n: Int): Q = Q(n, "q", V(n, n), E.A, r(n), arrayOf(n, n + 1), listOf(r(n + 2)), mutableListOf(V(n, n)), mutableListOf("z"))
fun clear(inout o: Int?): Unit { o = null }
fun mark(inout s: String): Unit { s = s + "!" }
fun flip(inout e: E): Unit { e = E.B }
fun set(inout v: V): Unit { v = V(9, 8) }
fun drop(inout w: R?): Unit { w = null }
"#;
    both(&[
        (
            &format!(
                "{types}fun main() {{ val qs = mutableListOf(q(1), q(2)); clear(&qs[1].o); mark(&qs[1].s); flip(&qs[1].e); set(&qs[1].v); drop(&qs[1].w); println(\"${{qs[1].o ?: -1}} ${{qs[1].s}} ${{qs[1].e == E.B}} ${{qs[1].v.b}}\") }}"
            ),
            "dR2\n-1 q! true 8\ndR4\ndR3\ndR1\n".into(),
        ),
        (
            &format!(
                "{types}fun main() {{ val qs = mutableListOf(q(1), q(2)); qs[1].xs[0] = 6; qs[1].xs.swap(0, 1); set(&qs[1].vs[0]); qs[1].ss[0] = \"y\"; mark(&qs[1].ss[0]); qs[1].ss.add(\"k\"); println(qs[1].ss[0] + qs[1].ss[1]); println(\"${{qs[1].xs[1]}} ${{qs[1].vs[0].a}} ${{peek(qs[1].l[0])}} ${{qs[1].l[0].show()}}\"); for (x in qs[1].l) {{ println(x.name) }} }}"
            ),
            "y!k\n6 9 4 4\ns4\ndR4\ndR2\ndR3\ndR1\n".into(),
        ),
    ]);
}

/// 循环内 `break`、`continue`，以及 `return` 从下标、实参或右值离开：之前的写入保留，之后的不发生。
#[test]
fn exits_skip_the_write_and_release_every_loan() {
    both(&[(
        "fun main() { val ps = ps(); for (i in 0..<ps.size) { for (x in ps[i].xss[0]) { if (x == 1) { continue }; println(\"x${x}\"); break }; ps[i].xs.add(i); ps[i].r.hit(i); ps[i].rs[i].n += 1; push(&ps[i].xs, 1) }; println(\"${sum(ps[1].xs)} ${ps[1].r.n} ${ps[1].rs[1].n}\") }",
        "x2\n7 21 202\ndP2\ndR202\ndR200\ndR21\ndP1\ndR101\ndR101\ndR10\n".into(),
    )]);
    for (step, seen, drops) in [
        ("ps[1].xs.add(q ?: return)", "6 20 200", BOTH.to_owned()),
        ("ps[1].xs[0] = q ?: return", "4 20 200", BOTH.to_owned()),
        ("ps[1].xs[q ?: return] = 4", "6 20 200", BOTH.to_owned()),
        ("ps[q ?: return].xs[0] += 4", "9 20 200", BOTH.to_owned()),
        ("push(&ps[q ?: return].xs, 3)", "8 20 200", BOTH.to_owned()),
        (
            "ps[q ?: return].r.hit(3)",
            "5 23 200",
            BOTH.replace("dR20\n", "dR23\n"),
        ),
        (
            "ps[1].rs[q ?: return].hit(2)",
            "5 20 200",
            BOTH.replace("dR201", "dR203"),
        ),
        (
            "println(\"${peek(ps[q ?: return].rs[0])}\")",
            "200\n5 20 200",
            BOTH.to_owned(),
        ),
        (
            "for (x in ps[1].xss[q ?: return]) { ps[0].xs.add(x) }",
            "5 20 200",
            BOTH.to_owned(),
        ),
    ] {
        both(&[(
            &format!(
                "fun f(q: Int?): Unit {{ val ps = ps(); {step}; println(\"${{sum(ps[1].xs)}} ${{ps[1].r.n}} ${{ps[1].rs[0].n}}\") }}\nfun main() {{ f(null); f(1) }}"
            ),
            format!("{BOTH}{seen}\n{drops}"),
        )]);
    }
}

/// 外层下标先检查边界，再求值内层下标；`container[i] = v` 的末个下标在右值之后检查（Guide 12）。
#[test]
fn each_index_is_checked_in_evaluation_order() {
    for (step, seen, index) in [
        ("ps[idx(9)].xs[idx(0)] = arg(1)", "i9\n", 9),
        ("ps[idx(1)].xs[idx(7)] = arg(1)", "i1\ni7\na1\n", 7),
        ("ps[idx(1)].xs[idx(7)] += arg(1)", "i1\ni7\n", 7),
        ("ps[idx(1)].rs[idx(7)].n = arg(1)", "i1\ni7\n", 7),
        ("ps[9].xss[7][idx(3)] = arg(1)", "", 9),
        ("ps[idx(9)].xs.add(arg(1))", "i9\n", 9),
        ("ps[idx(9)].r.hit(arg(1))", "i9\n", 9),
        ("ps[idx(1)].rs[idx(7)].hit(arg(1))", "i1\ni7\n", 7),
        ("push(&ps[idx(9)].xs, arg(1))", "i9\n", 9),
        (
            "for (x in ps[idx(1)].xss[idx(7)]) { arg(x) }",
            "i1\ni7\n",
            7,
        ),
        ("println(\"${peek(ps[idx(1)].rs[idx(7)])}\")", "i1\ni7\n", 7),
        ("ps[idx(9)].m[\"a\"] = arg(1)", "i9\n", 9),
        // 右值清空所写的容器之后才检查边界。
        (
            "ps[1].xs[1] = if (ps.size == 2) { ps[1].xs.clear(); 1 } else { 0 }",
            "",
            1,
        ),
    ] {
        let source = format!("{RECORDS}fun main() {{ val ps = ps(); {step} }}");
        for output in run_single_and_project("run", &source) {
            assert_eq!(output.status.code(), Some(134), "{output:?}\n{source}");
            assert_eq!(output.stdout, seen.as_bytes(), "{source}");
            let size = if step.contains("clear") { 0 } else { 2 };
            assert!(
                output.stderr.starts_with(
                    format!("abort: index {index} out of bounds for size {size}\n").as_bytes()
                ),
                "{output:?}\n{source}"
            );
        }
    }
}

/// 求值下标、实参或右值期间改写外层容器会使元素失效；同一元素的其他字段也算重叠。
#[test]
fn outer_mutation_and_overlap_are_rejected() {
    rejected(&[
        (
            "fun main() { var ps = ps(); ps[1].xs.add(if (ps.size == 2) { ps.add(p(3)); 1 } else { 0 }) }",
            "L0135",
        ),
        (
            "fun main() { var ps = ps(); ps[1].r.hit(wipe(&ps)) }",
            "L0135",
        ),
        (
            "fun main() { var ps = ps(); ps[1].xs[0] = wipe(&ps) }",
            "L0135",
        ),
        (
            "fun main() { var ps = ps(); ps[1].xs[wipe(&ps)] = 1 }",
            "L0135",
        ),
        (
            "fun main() { var ps = ps(); ps[1].xs[0] += wipe(&ps) }",
            "L0135",
        ),
        (
            "fun main() { var ps = ps(); ps[1].rs[wipe(&ps)].n = 1 }",
            "L0135",
        ),
        (
            "fun main() { var ps = ps(); ps[1].m[\"a\"] = wipe(&ps) }",
            "L0135",
        ),
        (
            "fun main() { var ps = ps(); push(&ps[1].xs, wipe(&ps)) }",
            "L0135",
        ),
        (
            "fun main() { var ps = ps(); for (x in ps[0].xss[0]) { ps.add(p(3)) } }",
            "L0135",
        ),
        (
            "fun main() { var h = H(ps(), 1); h.ps[1].xs[0] = if (h.k == 1) { h = H(ps(), 2); 1 } else { 0 } }",
            "L0135",
        ),
        (
            "class T(var ps: MutableList<P>) { inout fun g(): Int { ps.clear(); return 1 }\n inout fun f(): Unit { ps[1].xs[0] = g() } }\nfun main() { var t = T(ps()); t.f() }",
            "L0135",
        ),
        // 与 `g[1].hit(g[1].n)` 相同：借用实参保持到调用返回。
        (
            "fun main() { val ps = ps(); ps[1].r.hit(ps[1].n) }",
            "L0135",
        ),
        (
            "fun main() { val ps = ps(); push(&ps[1].xs, ps[1].n) }",
            "L0135",
        ),
        (
            "fun main() { val ps = ps(); for (x in ps[0].xss[0]) { ps[0].xs.add(x) } }",
            "L0135",
        ),
        (
            "fun main() { val ps = ps(); var i = 1; for (x in ps[0].xss[0]) { ps[i].r.hit(x) } }",
            "L0135",
        ),
    ]);
}

/// 只读的容器、字段与根不能独占；元素之内的值不能移出；临时容器仍不支持。
#[test]
fn read_only_moved_and_unnamed_places_are_rejected() {
    let read_only = "class Q(var xs: MutableList<Int>, var r: R, var l: List<R>, var g: List<MutableList<Int>>, val f: MutableList<Int>)\nfun q(): Q = Q(mutableListOf(1), r(1), listOf(r(2)), listOf(mutableListOf(3)), mutableListOf(4))\n";
    for (list, step) in [
        ("listOf", "l[0].xs.add(1)"),
        ("listOf", "l[0].xs[0] = 1"),
        ("listOf", "l[0].r.hit(1)"),
        ("listOf", "push(&l[0].xs, 1)"),
        ("mutableListOf", "l[0].l[0].n = 1"),
        ("mutableListOf", "l[0].l[0].hit(1)"),
        ("mutableListOf", "l[0].g[0].add(1)"),
        ("mutableListOf", "l[0].g[0][0] = 1"),
        ("mutableListOf", "l[0].f.add(1)"),
        ("mutableListOf", "push(&l[0].f, 1)"),
    ] {
        rejected(&[(
            &format!("{read_only}fun main() {{ val l = {list}(q()); {step} }}"),
            "L0134",
        )]);
    }
    rejected(&[
        (
            "fun f(ps: MutableList<P>): Unit { ps[1].xs[0] = 1 }\nfun main() { f(ps()) }",
            "L0134",
        ),
        (
            "fun main() { val g = listOf(mutableListOf(1)); g[0][0] = 3 }",
            "L0134",
        ),
        ("fun main() { val ps = ps(); val q = ps[1].rs[0] }", "L0136"),
        ("fun main() { val ps = ps(); val q = ps[1].r }", "L0136"),
        ("fun main() { ps()[1].xs.add(3) }", "L0164"),
        ("fun main() { println(\"${ps()[1].rs[0].n}\") }", "L0164"),
    ]);
}

/// 十六层元素字段与十六层下标的编译时间不随层数翻倍。
#[test]
fn sixteen_nested_elements_compile_without_blowup() {
    let path = format!("r{}", "[0].kids".repeat(16));
    let index = format!("{}0{}", "s[0].xs[".repeat(16), "]".repeat(16));
    let source = format!(
        r#"class N(var kids: MutableList<N>, var v: Int) {{ inout fun hit(x: Int): Unit {{ v += x }}
 fun show(): Int = v }}
class S(var xs: MutableList<Int>)
fun mk(d: Int): N = if (d == 0) N(mutableListOf(), d) else N(mutableListOf(mk(d - 1)), d)
fun inc(inout x: Int): Unit {{ x += 1 }}
fun see(n: N): Int = n.v
fun main() {{ val r = mutableListOf(mk(17)); val s = mutableListOf(S(mutableListOf(0, 1)))
 {path}[0].v = 5; {path}[0].hit(3); inc(&{path}[0].v); {path}.add(mk(0))
 for (k in {path}) {{ println("${{k.v}}") }}
 println("${{see({path}[0])}} ${{{path}[0].show()}}")
 {index} = 1; s[0].xs.add({index}); println("${{s[0].xs[0]}} ${{s[0].xs.size}}") }}
"#
    );
    let started = std::time::Instant::now();
    assert_both_native_entries(&source, b"9\n0\n9 9\n1 3\n");
    // 每层翻倍的编译远超此限；余量留给与其他测试争用 CPU 的机器。
    assert!(started.elapsed().as_secs() < 300, "{:?}", started.elapsed());
}
