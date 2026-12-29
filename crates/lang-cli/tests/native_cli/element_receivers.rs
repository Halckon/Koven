//! SPEC-1572：容器元素作 `inout` 接收者、同一字段容器的两个元素同时作实参、`String?` 主体收窄后的任意读取、
//! Elvis 结果的字段参与运算、可空与枚举的 `when` 候选、改写可空变量的闭包，以及遍历判空容器的元素时改写兄弟元素。
//! 每例都跑单文件与项目两个入口。
use super::element_place_internal_errors::run_single_and_project;
use super::*;

/// 把公共声明与每例的正文拼成一个程序，核对两个入口的输出。
fn both(prelude: &str, cases: &[(&str, &str)]) {
    for (body, expected) in cases {
        assert_both_native_entries(&format!("{prelude}{body}"), expected.as_bytes());
    }
}

/// 两个入口都以 `message` 拒绝，且没有用户输出。
fn rejected(prelude: &str, cases: &[(&str, &str)]) {
    for (body, message) in cases {
        let source = format!("{prelude}{body}");
        for output in run_single_and_project("run", &source) {
            assert_ne!(output.status.code(), Some(0), "{source}");
            assert!(output.stdout.is_empty(), "{source}");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains(message), "{stderr}\n{source}");
        }
    }
}

const RECORDS: &str = r#"class R(var xs: MutableList<Int>, var n: Int, val name: String) { deinit() { println("d${name}${n}") }
 inout fun hit(x: Int): Unit { n += x }
 inout fun get(x: Int): Int { n += x; return n }
 inout fun take(r: R): Unit { n += r.n }
 inout fun label(s: String): Unit { n += 1; println(s) } }
class K(val g: MutableList<R>, var m: Int, val name: String)
class O(val k: K)
fun r(n: Int): R = R(mutableListOf(n, n + 1), n, "r")
fun k(): K = K(mutableListOf(r(1), r(2), r(3)), 7, "kk")
fun two(inout a: R, inout c: R): Unit { a.n += c.n; c.n = 0 }
fun mix(inout a: R, c: R): Unit { a.n += c.n }
fun b(inout r: R, x: Int): Unit { r.n += x }
fun idx(i: Int): Int { println("i${i}"); return i }
fun arg(i: Int): Int { println("a${i}"); return i }
"#;

/// 局部、字段、`inout`、`this` 与两层字段的容器元素作接收者；下标先于实参求值一次，其后才独占元素。
#[test]
fn an_element_is_an_inout_receiver() {
    both(
        RECORDS,
        &[
            (
                r#"fun main() { val g = mutableListOf(r(1), r(2)); println("${g[idx(1)].get(arg(3))}") }"#,
                "i1\na3\n5\ndr5\ndr1\n",
            ),
            (
                r#"fun main() { val a = k(); println("${a.g[idx(1)].get(arg(3))}"); a.g[1].hit(a.g[0].n); println("${a.g[1].n}") }"#,
                "i1\na3\n5\n6\ndr3\ndr6\ndr1\n",
            ),
            (
                r#"fun f(inout g: MutableList<R>): Unit { g[1].hit(3) }
fun main() { var g = mutableListOf(r(1), r(2)); f(&g); println("${g[1].n}") }"#,
                "5\ndr5\ndr1\n",
            ),
            (
                r#"class T(val g: MutableList<R>) { inout fun f(): Unit { g[1].hit(3); this.g[1].hit(3) } }
fun main() { var t = T(mutableListOf(r(1), r(2))); t.f(); println("${t.g[1].n}") }"#,
                "8\ndr8\ndr1\n",
            ),
            // 遍历兄弟元素期间。
            (
                r#"fun main() { val a = k(); for (x in a.g[0].xs) { a.g[1].hit(x) }; println("${a.g[1].n}") }"#,
                "5\ndr3\ndr5\ndr1\n",
            ),
            (
                r#"fun main() { val o = O(k()); for (x in o.k.g[0].xs) { o.k.g[1].hit(x) }; println("${o.k.g[1].n}") }"#,
                "5\ndr3\ndr5\ndr1\n",
            ),
            // 实参离开函数时接收者不被改写。
            (
                r#"fun f(q: Int?): Unit { val a = k(); a.g[1].hit(q ?: return); println("${a.g[1].n}") }
fun main() { f(null); f(1) }"#,
                "dr3\ndr2\ndr1\n3\ndr3\ndr3\ndr1\n",
            ),
        ],
    );
}

/// 同一字段容器的两个元素同时借出，容器只独占一次；自有局部的其他字段可以同时借用。
#[test]
fn two_elements_of_one_field_container_are_lent_together() {
    both(
        RECORDS,
        &[
            (
                r#"fun f(inout k: K): Unit { two(&k.g[0], &k.g[1]); mix(&k.g[0], k.g[2]) }
fun main() { var k = k(); f(&k); println("${k.g[0].n} ${k.g[1].n}") }"#,
                "6 0\ndr3\ndr0\ndr6\n",
            ),
            (
                r#"fun main() { val o = O(k()); two(&o.k.g[0], &o.k.g[1]); o.k.g[0].take(o.k.g[2]); println("${o.k.g[0].n}") }"#,
                "6\ndr3\ndr0\ndr6\n",
            ),
            (
                r#"fun main() { val k = k(); for (x in k.g[2].xs) { two(&k.g[0], &k.g[1]); mix(&k.g[1], k.g[0]) }; println("${k.g[0].n} ${k.g[1].n}") }"#,
                "6 6\ndr3\ndr6\ndr6\n",
            ),
            (
                r#"fun main() { val k = k(); k.g[0].label(k.name); println("${k.g[0].n}") }"#,
                "kk\n2\ndr3\ndr2\ndr2\n",
            ),
        ],
    );
}

/// 重叠、下标未知、只读容器与正被遍历的元素仍由所有权检查拒绝。
#[test]
fn overlapping_or_read_only_elements_are_rejected() {
    rejected(
        RECORDS,
        &[
            ("fun main() { val k = k(); two(&k.g[0], &k.g[0]) }", "L0135"),
            (
                "fun main() { val k = k(); var i = 1; two(&k.g[0], &k.g[i]) }",
                "L0135",
            ),
            (
                "fun main() { val g = mutableListOf(r(1), r(2)); for (x in g[0].xs) { g[0].hit(x) } }",
                "L0135",
            ),
            (
                "fun main() { val g = listOf(r(1), r(2)); g[1].hit(3) }",
                "L0134",
            ),
            (
                r#"class L(val g: List<R>)
fun main() { val l = L(listOf(r(1))); l.g[0].hit(3) }"#,
                "L0134",
            ),
        ],
    );
}

/// 多分支 `when` 收窄 `String?` 后，可作扩展接收者、块内读取、拼接与嵌套 `when` 的主体。
#[test]
fn a_narrowed_string_subject_is_read_anywhere() {
    both(
        r#"import koven.text.byteLength
fun len(s: String): Int = s.byteLength()
"#,
        &[
            (
                r#"fun f(s: String?): Int = when (s) { null -> 0; "a", "b" -> s.byteLength() + 10; else -> { val n = len(s); n * 2 } }
fun main() { println("${f("abc")} ${f("a")} ${f(null)}") }"#,
                "6 11 0\n",
            ),
            (
                r#"fun f(s: String?, t: String?): Int = when (s) { null -> 0; else -> when (t) { null -> s.byteLength(); else -> s.byteLength() + t.byteLength() } }
fun main() { println("${f("abc", "d")} ${f("ab", null)} ${f(null, "x")}") }"#,
                "4 2 0\n",
            ),
            (
                r#"fun f(s: String?): String = when (s) { null -> "z"; else -> s + "!" }
fun g(s: String?): Int { when (s) { null -> { return 0 }; else -> { for (i in 0..<2) { println("${s.byteLength() + i}") } } }; return 1 }
fun main() { println("${f("abc")} ${f(null)}"); println("${g("abc")} ${g(null)}") }"#,
                "abc! z\n3\n4\n1 0\n",
            ),
            (
                r#"fun f(inout s: String?): Int = when (s) { null -> 0; else -> s.byteLength() }
fun main() { var s: String? = "abc"; println("${f(&s)}"); s = null; println("${f(&s)}") }"#,
                "3\n0\n",
            ),
        ],
    );
}

/// `(o ?: V(4)).a` 及其参与的算术、比较与循环条件；临时值在读完字段后析构一次。
#[test]
fn a_field_of_an_elvis_value_joins_larger_expressions() {
    both(
        r#"class D(var a: Int) { deinit() { println("d${a}") } }
value class W(val a: Int, val b: Int)
fun md(b: Boolean): D? = if (b) D(1) else null
fun s(i: Int): Int { println("s${i}"); return i }
fun mo(b: Boolean): Int? { println("m"); return if (b) 1 else null }
"#,
        &[
            (
                r#"fun main() { println("${(md(false) ?: D(6)).a}"); if ((md(false) ?: D(6)).a > 5 && (md(true) ?: D(6)).a == 1) { println("y") } }"#,
                "d6\n6\nd6\nd1\ny\n",
            ),
            (
                r#"fun f(o: W?): Int = (o ?: W(1, 5)).b + (o ?: W(1, 6)).b * 2
fun main() { println("${f(null)} ${f(W(0, 1))} ${-(md(true) ?: D(2)).a}") }"#,
                "d1\n17 3 -1\n",
            ),
            (
                r#"fun main() { println("${s(1) + (mo(false) ?: s(2)) * s(3)}"); println("${(mo(false) ?: s(2)) + s(3) * (mo(true) ?: s(9))}") }"#,
                "s1\nm\ns2\ns3\n7\nm\ns2\ns3\nm\n5\n",
            ),
            (
                r#"fun nx(inout i: Int): D? { i -= 1; return if (i > 0) D(i) else null }
fun main() { var i = 3; while ((nx(&i) ?: D(9)).a < 9) { println("b") }; println("e") }"#,
                "d2\nb\nd1\nb\nd9\ne\n",
            ),
            (
                r#"fun f(o: Int?): Int { var t = 0; for (i in 0..<3) { t += 1 + (o ?: break) }; return t }
fun main() { println("${f(null)} ${f(2)}"); val x = 1 + (md(false) ?: return).a; println("${x}") }"#,
                "0 9\n",
            ),
        ],
    );
}

/// 可空候选与主体按 `==` 比较：同为 `null` 或载荷相等；枚举候选可以是变量、可空值或带载荷的构造。
#[test]
fn when_candidates_may_be_nullable_or_enum_values() {
    both(
        r#"enum class E { A(n: Int), B }
enum class M { A(s: String), B }
value class W(val a: Int)
"#,
        &[
            (
                r#"fun c(i: Int?): Int? { println("a${i ?: 0}"); return i }
fun f(i: Int?): String = when (i) { c(1), c(null) -> "eq"; else -> "o" }
fun main() { println(f(null)); println(f(1)); println(f(3)) }"#,
                "a1\na0\neq\na1\neq\na1\na0\no\n",
            ),
            (
                r#"fun f(i: Int?, c: Int?): String = when (i) { null -> "n"; c -> "eq"; else -> "${i + 1}" }
fun main() { println("${f(null, null)} ${f(1, 1)} ${f(1, null)}") }"#,
                "n eq 2\n",
            ),
            (
                r#"fun f(i: E, c: E?): String = when (i) { E.B -> "b"; c -> "eq"; is E.A -> "${i.n}" }
fun g(i: E?, c: E): String = when (i) { E.A(1) -> "one"; c -> "eq"; null -> "n"; else -> "o" }
fun main() { println("${f(E.A(5), null)} ${f(E.A(5), E.A(5))} ${f(E.B, E.B)}")
 println("${g(E.A(1), E.B)} ${g(E.B, E.B)} ${g(null, E.B)} ${g(E.A(2), E.B)}") }"#,
                "5 eq b\none eq n o\n",
            ),
            (
                r#"fun f(i: W?, c: W?, d: W): String = when (i) { c -> "eq"; null -> "n"; d -> "d"; else -> "o" }
fun g(i: Double?, c: Double?): String = when (i) { c -> "eq"; else -> "o" }
fun main() { println("${f(W(1), W(1), W(2))} ${f(null, W(1), W(2))} ${f(W(2), null, W(2))} ${f(null, null, W(1))}")
 val z: Double? = 0.0 / 0.0; println("${g(z, z)} ${g(1.5, 1.5)} ${g(null, null)}") }"#,
                "eq n d eq\no eq eq\n",
            ),
            // MoveOnly 枚举的无载荷 case 只比较判别值，主体不被移走。
            (
                r#"fun f(i: M): String = when (i) { M.B -> "b"; is M.A -> i.s.clone() }
fun main() { println("${f(M.B)} ${f(M.A("x"))}") }"#,
                "b x\n",
            ),
        ],
    );
    rejected(
        "",
        &[
            (
                r#"fun f(i: Int?, c: String?): String = when (i) { c -> "eq"; else -> "o" }
fun main() { println(f(1, "")) }"#,
                "L0107",
            ),
            (
                r#"fun f(i: Boolean?, c: Boolean?): String = when (i) { c -> "eq"; true -> "t"; null -> "n" }
fun main() { println(f(true, false)) }"#,
                "L0111",
            ),
        ],
    );
}

/// 闭包改写捕获的可空标量，调用结束后外层读到新值；同值的另一个绑定不受影响。
#[test]
fn a_closure_mutates_a_nullable_variable() {
    let prelude = r#"fun ap(f: () -> Unit): Unit { f(); f() }
fun ea(xs: List<Int?>, f: (Int?) -> Unit): Unit { for (x in xs) { f(x) } }
"#;
    both(
        prelude,
        &[
            (
                r#"fun main() { var c: Int? = null; ap({ c = (c ?: 1) + 1 }); println("${c ?: 0}") }"#,
                "3\n",
            ),
            (
                r#"fun main() { var c: Int? = 1; val e = c; ap({ c = null }); println("${c ?: 2} ${e ?: 0}") }"#,
                "2 1\n",
            ),
            (
                r#"fun main() { var last: Int? = null; var n = 0; ea(listOf(1, null, 9), { x -> n += 1; last = x }); println("${last ?: 0} ${n}") }"#,
                "9 3\n",
            ),
            (
                r#"fun main() { var m: Int? = 3; if (m != null) { ap({ m = 7 }); println("${m ?: -1}") }
 var c: Boolean? = null; ap({ if (c == null) { c = true } else { c = null } }); println("${c == null}") }"#,
                "7\ntrue\n",
            ),
        ],
    );
    rejected(
        prelude,
        &[(
            r#"fun main() { var m: Int? = null; val f = { m = 3 }; println("${m ?: 0}"); f() }"#,
            "L0135",
        )],
    );
}

/// 判空后的容器：遍历一个元素时改写兄弟元素，载荷在循环期间取出、出口放回，提前离开时析构一次。
#[test]
fn a_null_checked_container_is_written_while_iterating_an_element() {
    both(
        RECORDS,
        &[
            (
                r#"fun main() { val g: MutableList<R>? = mutableListOf(r(1), r(2)); if (g != null) { for (x in g[0].xs) { b(&g[1], x); g[1].n += x; g[1].hit(x) }; println("${g[1].n} ${g.size}") }; println("${g == null}") }"#,
                "11 2\nfalse\ndr11\ndr1\n",
            ),
            (
                r#"fun f(k: Int): Unit { val g: MutableList<R>? = mutableListOf(r(1), r(2)); val w = r(8)
 if (g == null) { return }
 for (x in g[0].xs) { g[1].hit(x); val t = r(20); if (x == k) { return }; println("a") }
 println("n") }
fun main() { f(1); println("z"); f(5) }"#,
                "dr20\ndr8\ndr3\ndr1\nz\na\ndr20\na\ndr20\nn\ndr8\ndr5\ndr1\n",
            ),
            (
                r#"fun main() { for (i in 0..<2) { val g: MutableList<R>? = mutableListOf(r(1), r(2)); if (g != null) { for (x in g[0].xs) { g[1].n += x; if (x == 1) { continue }; break }; if (i == 1) { return }; println("${g[1].n}") } } }"#,
                "5\ndr5\ndr1\ndr5\ndr1\n",
            ),
            (
                r#"fun main() { val g: MutableList<R>? = mutableListOf(r(1), r(2)); val k: MutableList<R>? = mutableListOf(r(5), r(6))
 if (g != null && k != null) { for (x in g[0].xs) { for (y in k[0].xs) { g[1].n += x; k[1].n += y } }; println("${g[1].n} ${k[1].n}") } }"#,
                "8 28\ndr28\ndr5\ndr8\ndr1\n",
            ),
            (
                r#"fun main() { val g: MutableList<MutableList<Int>>? = mutableListOf(mutableListOf(1, 2), mutableListOf(3)); if (g != null) { for (x in g[0]) { g[1].add(x); g[1][0] += x }; println("${g[1].size} ${g[1][0]}") } }"#,
                "3 6\n",
            ),
            // 先读出视图，再在普通循环内改写元素（基点报内部错误）。
            (
                r#"fun main() { val g: MutableList<R>? = mutableListOf(r(1), r(2)); if (g != null) { println("${g.size}"); for (i in 0..<3) { g[1].n += i }; println("${g[1].n}") } }"#,
                "2\n5\ndr5\ndr1\n",
            ),
        ],
    );
    rejected(
        RECORDS,
        &[(
            "fun main() { val g: MutableList<R>? = mutableListOf(r(1), r(2)); if (g != null) { for (x in g[0].xs) { g[0].n += x } } }",
            "L0135",
        )],
    );
}

/// 仍未实现的相邻写法在编译期拒绝，不产生输出。
#[test]
fn unsupported_element_neighbours_fail_without_output() {
    rejected(
        RECORDS,
        &[
            // 循环内需要可空存储。
            (
                r#"fun main() { var g: MutableList<R>? = mutableListOf(r(1), r(2)); if (g != null) { for (x in g[0].xs) { g[1].n += x; if (g == null) { println("?") } } } }"#,
                "UnsupportedNode",
            ),
            // `inout` 可空容器收窄后的改写。
            (
                r#"fun f(inout g: MutableList<R>?): Unit { if (g != null) { g[1].n += 3 } }
fun main() { var g: MutableList<R>? = mutableListOf(r(1), r(2)); f(&g) }"#,
                "UnsupportedNode",
            ),
            // MoveOnly 枚举的整体判等候选。
            (
                r#"enum class M { A(s: String), B }
fun f(i: M, j: M): String = when (i) { j -> "eq"; else -> "o" }
fun main() { println(f(M.B, M.B)) }"#,
                "UnsupportedNode",
            ),
            // 元素字段中的容器作独占接收者。
            (
                "fun main() { val g = mutableListOf(r(1), r(2)); g[1].xs.add(4) }",
                "L0164",
            ),
        ],
    );
}

/// 每层都含新的求值路径，嵌套十四层仍按层线性增长；准入若按路径重复搜索，这里会超时。
#[test]
fn nested_new_evaluation_paths_compile_in_linear_time() {
    let mut elvis = "o".to_owned();
    let mut arms = "0".to_owned();
    for level in 0..14 {
        elvis = format!("(mk(({elvis}) > {level}) ?: W({level})).a + {level}");
        arms = format!("when (i) {{ c -> {level}; {level} -> 1; else -> {arms} }}");
    }
    let source = format!(
        r#"value class W(val a: Int)
fun mk(b: Boolean): W? = if (b) W(1) else null
fun f(o: Int): Int = {elvis}
fun g(i: Int?, c: Int?): Int = {arms}
fun main() {{ println("${{f(3)}} ${{g(3, 3)}} ${{g(3, null)}} ${{g(null, 5)}}") }}
"#
    );
    let started = std::time::Instant::now();
    assert_both_native_entries(&source, b"14 13 1 0\n");
    assert!(started.elapsed().as_secs() < 60, "{:?}", started.elapsed());
}
