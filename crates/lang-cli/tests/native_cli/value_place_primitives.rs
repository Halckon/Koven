//! SPEC-1575：容器元素、元素之内的字段与多层字段作 `replace`、`swap` 的操作数；MoveOnly 元素作共享
//! 接收者；嵌套容器模板的泛型实例；`inout` 可空主体的 `when`、`?.` 与遍历。每例都跑两个入口。
use super::element_place_internal_errors::run_single_and_project;
use super::*;

const PLACES: &str = r#"class R(var n: Int) { deinit() { println("dR${n}") }
 fun show(): Int = n
 fun plus(x: Int): Int = n + x
 fun both(b: R, x: Int): Int = n + b.n * x
 inout fun up(): Unit { n += 1 } }
class P(var r: R, var n: Int, var rs: MutableList<R>) { deinit() { println("dP${n}") } }
class H(var g: MutableList<R>, var k: Int)
fun p(n: Int): P = P(R(n * 10), n, mutableListOf(R(n * 100)))
fun rs(): MutableList<R> = mutableListOf(R(1), R(2))
fun mk(c: Boolean): MutableList<R>? = if (c) { rs() } else { null }
fun mix(inout a: R, borrow b: R): Unit { a.n += b.n }
fun idx(i: Int): Int { println("i${i}"); return i }
"#;

fn both(cases: &[(&str, &str)]) {
    for (body, expected) in cases {
        assert_both_native_entries(&format!("{PLACES}{body}"), expected.as_bytes());
    }
}

/// 两个入口都以 `message` 拒绝，且没有用户输出。
fn rejected(cases: &[(&str, &str)]) {
    for (body, message) in cases {
        let source = format!("{PLACES}{body}");
        for output in run_single_and_project("run", &source) {
            assert_ne!(output.status.code(), Some(0), "{source}");
            assert!(output.stdout.is_empty(), "{source}");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains(message), "{stderr}\n{source}");
        }
    }
}

/// 旧值恰好交付一次：绑定时由绑定析构，丢弃时在语句末尾析构。
#[test]
fn replace_returns_the_old_value_once() {
    both(&[
        (
            r#"fun main() { val g = rs(); val o = replace(&g[idx(0)], R(3)); println("${o.n} ${g[0].n}"); replace(&g[1], R(4)); println("-") }"#,
            "i0\n1 3\ndR2\n-\ndR1\ndR4\ndR3\n",
        ),
        (
            r#"fun main() { val g = rs(); val o = replace(&g[0], replace(&g[1], R(3))); println("${o.n} ${g[0].n} ${g[1].n}") }"#,
            "1 2 3\ndR1\ndR3\ndR2\n",
        ),
        (
            r#"fun main() { val ps = mutableListOf(p(1), p(2)); val o = replace(&ps[1].r, R(3)); val q = replace(&ps[1].rs[0], R(4)); println("${o.n} ${q.n} ${replace(&ps[0].n, 9)}") }"#,
            "20 200 1\ndR200\ndR20\ndP2\ndR4\ndR3\ndP9\ndR100\ndR10\n",
        ),
        (
            r#"class W(var p: P)
class T(var g: MutableList<R>, var r: R) { inout fun f(): Unit { swap(&g[0], &r); val o = replace(&this.g[1], R(7)); println("o${o.n}"); swap(&g[0], &g[1]) } }
fun main() { val w = W(p(1)); val o = replace(&w.p.r, R(5)); println("${o.n} ${w.p.r.n}"); var t = T(rs(), R(3)); t.f(); println("${t.g[0].n} ${t.g[1].n} ${t.r.n}") }"#,
            "10 5\no2\ndR2\n7 3 1\ndR1\ndR3\ndR7\ndR10\ndP1\ndR100\ndR5\n",
        ),
        (
            r#"fun f(inout g: MutableList<String>, inout h: H): String { val o = replace(&h.g[0], R(8)); println("${o.n}"); return replace(&g[0], "new") }
fun main() { var g = mutableListOf("old"); var h = H(rs(), 1); println(f(&g, &h)); println("${g[0]} ${h.g[0].n}") }"#,
            "1\ndR1\nold\nnew 8\ndR2\ndR8\n",
        ),
        (
            r#"class Holder<T>(var item: T)
fun main() { val h = Holder(R(1)); val o = replace(&h.item, R(2)); println("${o.n} ${h.item.n}") }"#,
            "1 2\ndR1\ndR2\n",
        ),
    ]);
}

#[test]
fn swap_exchanges_projected_places_without_drops() {
    both(&[
        (
            r#"fun main() { val g = rs(); swap(&g[0], &g[1]); println("${g[0].n} ${g[1].n}"); val ps = mutableListOf(p(1), p(2)); swap(&ps[0].r, &ps[1].r); swap(&ps[1].r, &g[0]); println("${ps[0].r.n} ${ps[1].r.n} ${g[0].n}") }"#,
            "2 1\n20 2 10\ndP2\ndR200\ndR2\ndP1\ndR100\ndR20\ndR1\ndR10\n",
        ),
        (
            r#"fun main() { val g = mutableListOf(mutableListOf(R(1)), mutableListOf(R(2))); swap(&g[0][0], &g[1][0]); println("${g[0][0].n}"); swap(&g[0], &g[1]); println("${g[0][0].n}") }"#,
            "2\n1\ndR2\ndR1\n",
        ),
        (
            r#"fun main() { var g = mk(true); if (g != null) { swap(&g[0], &g[1]); mix(&g[0], g[1]); val o = replace(&g[1], R(7)); println("${o.n} ${g[0].n} ${g[1].n}"); g.add(R(9)) } }"#,
            "1 3 7\ndR1\ndR9\ndR7\ndR3\n",
        ),
        (
            r#"fun f(inout g: MutableList<R>?): Unit { if (g != null) { swap(&g[0], &g[1]); replace(&g[1], R(7)); println("-") } }
fun main() { var g = mk(true); f(&g); if (g != null) { println("${g[0].n} ${g[1].n}") } }"#,
            "dR1\n-\n2 7\ndR7\ndR2\n",
        ),
    ]);
}

/// 新值提前退出时不交换；旧值与容器各析构一次。
#[test]
fn replacement_exits_do_not_exchange() {
    both(&[
        (
            r#"fun f(b: Boolean): Int { val h = H(rs(), 1); val o = replace(&h.g[idx(0)], if (b) { return 5 } else { R(3) }); return o.n }
fun main() { println("${f(true)}"); println("${f(false)}") }"#,
            "i0\ndR2\ndR1\n5\ni0\ndR1\ndR2\ndR3\n1\n",
        ),
        (
            r#"fun main() { val s = rs(); for (i in 0..<4) { val o = replace(&s[0], if (i == 1) { continue } else if (i == 3) { break } else { R(i + 10) }); println("o${o.n}") }; println("-") }"#,
            "o1\ndR1\no10\ndR10\n-\ndR2\ndR12\n",
        ),
        (
            r#"fun q(b: Boolean): Result<R, String> { if (b) { return Result.Ok(R(8)) }; return Result.Err("e") }
fun f(b: Boolean): Result<Int, String> { val s = rs(); val o = replace(&s[1], q(b)?); return Result.Ok(o.n) }
fun main() { when (f(true)) { is Result.Ok -> println("k"); is Result.Err -> println("e") }; when (f(false)) { is Result.Ok -> println("k"); is Result.Err -> println("e") } }"#,
            "dR2\ndR8\ndR1\nk\ndR2\ndR1\ne\n",
        ),
    ]);
}

/// 元素作共享接收者：下标先于实参求值一次，实参可以提前退出。
#[test]
fn elements_are_borrowed_as_receivers() {
    both(&[
        (
            r#"fun f(b: Boolean): Int { val s = rs(); return s[idx(1)].plus(if (b) { return 9 } else { idx(3) }) }
fun main() { println("${f(true)}"); println("${f(false)}") }"#,
            "i1\ndR2\ndR1\n9\ni1\ni3\ndR2\ndR1\n5\n",
        ),
        (
            r#"fun f(h: H, inout k: H, s: List<R>, a: Array<R>): Int = h.g[0].both(h.g[1], h.k) + k.g[0].both(k.g[1], k.k) + s[0].show() + a[0].show()
fun main() { val h = H(rs(), 3); var k = H(rs(), 6); println("${f(h, &k, listOf(R(3)), arrayOf(R(4)))}") }"#,
            "dR4\ndR3\n27\ndR2\ndR1\ndR2\ndR1\n",
        ),
        (
            r#"fun main() { var g = mk(true); if (g != null) { println("${g[0].show() + g[idx(1)].both(g[0], g[1].n)}"); g.add(R(4)); println("${g[2].show()}") }
 val s = mutableListOf(rs()); for (i in 0..<3) { println("${s[0][1].plus(if (i == 1) { continue } else { i })}") }; for (x in s[0]) { println("${s[0][0].plus(x.n)}") } }"#,
            "i1\n5\n4\n2\n4\n2\n3\ndR2\ndR1\ndR4\ndR2\ndR1\n",
        ),
        (
            r#"fun use(item: R, own n: Int): Unit { println("${item.n} ${n}") }
fun f(own b: Boolean): Unit { val s = arrayOf<R>(R(1)); use(s[0], when (b) { true -> { return }; else -> { 7 } }) }
fun main() { f(true); f(false) }"#,
            "dR1\n1 7\ndR1\n",
        ),
    ]);
}

/// 类型实参自身含类型参数的泛型函数与泛型类成员。
#[test]
fn nested_container_templates_instantiate() {
    both(&[
        (
            r#"fun <T> f(inout g: MutableList<MutableList<T>>, own a: T, own b: T): Int { g[0].add(a); g[0][0] = b; return g[0].size }
fun main() { var g = mutableListOf(mutableListOf(R(1))); println("${f(&g, R(2), R(3))}"); var h = mutableListOf(mutableListOf(1)); println("${f(&h, 2, 3)} ${h[0][0]}"); var s = mutableListOf(mutableListOf("a")); println("${f(&s, "b", "c")} ${s[0][0]}") }"#,
            "dR1\n2\n2 3\n2 c\ndR2\ndR3\n",
        ),
        (
            r#"class G<T>(var n: Int, var xs: MutableList<T>)
class K<T>(var g: MutableList<MutableList<T>>) { inout fun f(own t: T): Unit { g[0].add(t) } }
fun inc(inout x: Int): Unit { x += 1 }
fun <T> f(inout g: MutableList<G<T>>, own t: T): Unit { g[0].xs.add(t); g[0].n = 5; inc(&g[0].n) }
fun <T> size(g: List<List<T>>): Int = g[0].size
fun main() { var g = mutableListOf(G(1, mutableListOf(R(1)))); f(&g, R(2)); println("${g[0].n} ${g[0].xs.size}"); var k = K(mutableListOf(mutableListOf(1))); k.f(2); println("${k.g[0].size} ${size(listOf(listOf("a", "b")))}") }"#,
            "6 2\n2 2\ndR2\ndR1\n",
        ),
    ]);
}

const OPTIONAL: &str = r#"class A(var n: Int) { deinit() { println("dA${n}") }
 fun get(): Int = n
 fun plus(x: Int): Int = n + x
 inout fun up(): Unit { n += 1 } }
"#;

/// `inout` 可空主体：分支里读、改写、置空与提前返回都作用于调用方的值。
#[test]
fn inout_nullable_subjects_branch_and_mutate() {
    for (body, expected) in [
        (
            r#"fun f(inout g: A?, b: Boolean): Int { when (g) { null -> { g = A(4) }; else -> { g.n += 1; g.up(); if (b) { return g.get() }; g = null } }; return 0 }
fun main() { var g: A? = null; println("${f(&g, true)}"); println("${f(&g, true)}"); println("${f(&g, false)}"); println(if (g == null) { "nil" } else { "some" }) }"#,
            "0\n6\ndA8\n0\nnil\n",
        ),
        (
            r#"fun f(inout g: A?): Int { for (i in 0..<5) { when (g) { null -> { g = A(i) }; else -> { if (i == 1) { continue }; if (i == 3) { break }; g.n += 10 } } }; return g?.get() ?: 0 }
fun main() { var g: A? = null; println("${f(&g)}") }"#,
            "10\ndA10\n",
        ),
        (
            r#"fun f(inout g: A?, b: Boolean): Int { val x = g?.plus(if (b) { return 7 } else { 3 }); return x ?: 0 }
fun main() { var g: A? = A(1); println("${f(&g, true)} ${f(&g, false)}"); g = null; println("${f(&g, true)}") }"#,
            "7 4\ndA1\n0\n",
        ),
        (
            r#"fun f(inout g: MutableList<Int>?): Int = when (g) { null -> 0; else -> { g.add(3); g.size } }
fun s(inout s: String?): Int = s?.length ?: 0
fun l(inout l: List<Int>?): Int = l?.size ?: 0
fun m(inout m: MutableMap<String, Int>?): Int = m?.size ?: 0
fun main() { var g: MutableList<Int>? = mutableListOf(1); println("${f(&g)} ${f(&g)} ${g?.size ?: 0}"); var a: String? = "abc"; var b: List<Int>? = null; var c: MutableMap<String, Int>? = mutableMapOf("a" to 1); println("${s(&a)} ${l(&b)} ${m(&c)}") }"#,
            "2 3 3\n3 0 1\n",
        ),
    ] {
        assert_both_native_entries(&format!("{OPTIONAL}{body}"), expected.as_bytes());
    }
}

/// 遍历判空后 `inout` 容器的一个元素、改写兄弟元素；离开函数前载荷放回调用方。
#[test]
fn inout_nullable_containers_iterate_one_element_and_mutate_another() {
    both(&[
        (
            r#"fun f(inout g: MutableList<MutableList<Int>>?, k: Int): Int { if (g != null) { for (x in g[0]) { if (x == k) { return x }; g[1].add(x) }; g[0].add(7) }; return 0 }
fun main() { var g: MutableList<MutableList<Int>>? = mutableListOf(mutableListOf(1, 2, 3), mutableListOf(9)); println("${f(&g, 2)}"); println("${f(&g, 8)}"); if (g != null) { println("${g[0].size} ${g[1].size}") } }"#,
            "2\n0\n4 5\n",
        ),
        (
            r#"fun q(x: Int): Result<Int, String> { if (x == 3) { return Result.Err("e") }; return Result.Ok(x) }
fun f(inout g: MutableList<MutableList<Int>>?): Result<Int, String> { when (g) { null -> { }; else -> { for (x in g[0]) { g[1].add(q(x)?) } } }; return Result.Ok(1) }
fun main() { var g: MutableList<MutableList<Int>>? = mutableListOf(mutableListOf(1, 2, 3), mutableListOf(9)); when (f(&g)) { is Result.Ok -> println("ok"); is Result.Err -> println("err") }; if (g != null) { println("${g[0].size} ${g[1].size}") } }"#,
            "err\n3 3\n",
        ),
        (
            r#"fun f(inout g: MutableList<P>?, b: Int): Unit { if (g != null) { for (x in g[0].rs) { if (x.n == b) { break }; g[1].rs.add(R(x.n + 10)); g[1].r.up() } } }
fun main() { var g: MutableList<P>? = mutableListOf(p(1), p(2)); f(&g, 2); if (g != null) { println("${g[1].rs.size} ${g[1].r.n}") } }"#,
            "2 21\ndP2\ndR110\ndR200\ndR21\ndP1\ndR100\ndR10\n",
        ),
    ]);
}

/// 重叠、未知下标与不可变位置仍由检查拒绝；越界在交换前中止。
#[test]
fn overlapping_or_immutable_places_are_rejected() {
    rejected(&[
        (
            r#"fun main() { val g = rs(); swap(&g[0], &g[0]) }"#,
            "L0135",
        ),
        (
            r#"fun f(i: Int, j: Int): Unit { val g = rs(); swap(&g[i], &g[j]) }
fun main() { f(0, 1) }"#,
            "L0135",
        ),
        (
            r#"fun main() { val g = listOf(R(1)); val o = replace(&g[0], R(2)) }"#,
            "L0122",
        ),
        (
            r#"fun f(g: MutableList<R>): Unit { val o = replace(&g[0], R(2)) }
fun main() { f(rs()) }"#,
            "L0134",
        ),
    ]);
    let source = format!(
        "{PLACES}fun main() {{ val g = rs(); val o = replace(&g[9], R(3)); println(\"no\") }}"
    );
    for output in run_single_and_project("run", &source) {
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("index 9 out of bounds for size 2"),
            "{stderr}"
        );
    }
}

/// 十六层嵌套的 `replace`：每层只准入、构建一次。
#[test]
fn sixteen_nested_replacements_compile_without_blowup() {
    let nested = (0..16).fold("R(99)".to_owned(), |inner, level| {
        format!("replace(&g[{level}], if (c) {{ {inner} }} else {{ R(50) }})")
    });
    let items: Vec<_> = (0..16).map(|n| format!("R({n})")).collect();
    let source = format!(
        "{PLACES}fun f(c: Boolean): Int {{ val g = mutableListOf({}); val o = {nested}; return o.n * 100 + g[0].n }}\nfun main() {{ val t = f(true); println(\"${{t}}\") }}",
        items.join(", ")
    );
    // 每层旧值交给外一层：`o` 是最后一个元素，其余后移一位。
    let drops: String = (0..16).rev().map(|n| format!("dR{n}\n")).collect();
    assert_both_native_streams_with_child_timeout(
        &source,
        format!("{drops}dR99\n1599\n").as_bytes(),
        b"",
        Some(std::time::Duration::from_secs(300)),
    );
}
