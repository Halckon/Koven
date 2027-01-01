//! SPEC-1575：值类的字段作独占位置。局部值类拆开再重组；存放在别处的值类，可复制字段取副本后写回，
//! 其余字段先以空值换出整个值类。析构输出证明每个对象恰好析构一次。每例都跑单文件与项目两个入口。
use super::element_place_internal_errors::run_single_and_project;
use super::*;

const VALUES: &str = r#"class R(var n: Int) { deinit() { println("dR${n}") }
 inout fun hit(x: Int): Unit { n += x } }
value class V(var n: Int, var xs: MutableList<Int>, var r: R)
value class L(var xs: MutableList<Int>, var s: String, var n: Int, var o: R?)
value class C(var n: Int, var m: Int)
value class VV(var v: V, var k: Int)
class P(var v: V, var l: L, var c: C, var k: Int) { deinit() { println("dP${k}") } }
fun v(n: Int): V = V(n, mutableListOf(n), R(n))
fun l(n: Int): L = L(mutableListOf(n), "s${n}", n, null)
fun p(n: Int): P = P(v(n), l(n), C(n, n + 1), n)
fun inc(inout x: Int): Unit { x += 1 }
fun incR(inout x: R): Unit { x.n += 1 }
fun push(inout x: MutableList<Int>, own v: Int): Unit { x.add(v) }
fun two(inout a: Int, inout b: Int): Unit { a += 1; b += 10 }
fun count(inout a: Int, inout xs: MutableList<Int>): Unit { a += 1; xs.add(a) }
fun mix(inout a: Int, borrow r: R): Unit { a += r.n }
fun idx(i: Int): Int { println("i${i}"); return i }
fun arg(i: Int): Int { println("a${i}"); return i }
"#;

fn both(cases: &[(&str, &str)]) {
    for (body, expected) in cases {
        assert_both_native_entries(&format!("{VALUES}{body}"), expected.as_bytes());
    }
}

/// 两个入口都以 `message` 拒绝，且没有用户输出。
fn rejected(cases: &[(&str, &str)]) {
    for (body, message) in cases {
        let source = format!("{VALUES}{body}");
        for output in run_single_and_project("run", &source) {
            assert_ne!(output.status.code(), Some(0), "{source}");
            assert!(output.stdout.is_empty(), "{source}");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains(message), "{stderr}\n{source}");
        }
    }
}

/// 局部值类的每种写法都改写原绑定；此前 `v.n += 1` 能构建却丢失写入。
#[test]
fn local_value_class_writes_reach_the_binding() {
    both(&[
        (
            r#"fun main() { var c = C(1, 2); c.n += 4; c.m = 7; inc(&c.n); two(&c.n, &c.m); println("${c.n} ${c.m}") }"#,
            "7 17\n",
        ),
        (
            r#"fun main() { var a = v(1); a.n += arg(2); a.n = a.n + a.xs.size; a.xs.add(a.n); push(&a.xs, 5); a.xs[idx(0)] += arg(8)
 a.r.n += 1; a.r.hit(3); incR(&a.r); count(&a.n, &a.xs); println("${a.n} ${a.xs[0]} ${a.xs.size} ${a.r.n}"); a.r = R(9); println("-") }"#,
            "a2\ni0\na8\n5 9 4 6\ndR6\n-\ndR9\n",
        ),
        (
            r#"fun main() { var a = VV(v(1), 3); a.v.r.n += 1; inc(&a.v.n); inc(&a.k); a.v.xs.add(1); two(&a.v.n, &a.k); println("${a.v.r.n} ${a.v.n} ${a.k} ${a.v.xs.size}") }"#,
            "2 3 14 2\ndR2\n",
        ),
        // 复制出去的值类互不影响。
        (
            r#"fun main() { var a = C(1, 2); var b = a; b.n += 5; println("${a.n} ${b.n}") }"#,
            "1 6\n",
        ),
        (
            r#"fun main() { var a: L? = l(1); if (a != null) { a.n += 1; a.xs.add(3); inc(&a.n); a.o = R(1); println("${a.n} ${a.xs.size}") }
 when (a) { null -> { }; else -> { a.xs.add(1); println("${a.xs.size}") } } }"#,
            "3 2\n3\ndR1\n",
        ),
        (
            r#"value class G<T>(var x: T, var y: Int)
fun <T> f(inout g: G<T>, own a: T) { g.x = a; g.y += 1 }
fun main() { var g = G("a", 1); f(&g, "b"); g.y += 1; g.x = "${g.x}c"; println("${g.x} ${g.y}") }"#,
            "bc 3\n",
        ),
    ]);
}

/// 值类存放在容器元素、对象字段、`inout` 形参或当前接收者中。
#[test]
fn stored_value_class_fields_are_written_in_place() {
    both(&[
        (
            r#"fun main() { val vs = mutableListOf(l(1), l(2)); vs[idx(1)].xs.add(arg(3)); push(&vs[1].xs, 4); vs[1].xs[idx(0)] = arg(9)
 inc(&vs[1].n); vs[1].n += 1; vs[1].s = "z"; vs[1].o = R(7); println("${vs[1].xs.size} ${vs[1].xs[0]} ${vs[1].n} ${vs[1].s} ${vs[0].xs.size}") }"#,
            "i1\na3\ni0\na9\n3 9 4 z 1\ndR7\n",
        ),
        (
            r#"fun main() { val ps = mutableListOf(p(1), p(2)); ps[1].l.xs.add(3); inc(&ps[1].v.n); inc(&ps[1].c.m); ps[1].c.n += 5; ps[1].l.o = R(8); ps[1].v.r = R(6)
 for (x in ps[0].l.xs) { ps[1].l.xs.add(x); inc(&ps[1].k) }
 println("${ps[1].l.xs.size} ${ps[1].v.n} ${ps[1].c.n} ${ps[1].c.m} ${ps[1].k}") }"#,
            "dR2\n3 3 7 4 3\ndP3\ndR8\ndR6\ndP1\ndR1\n",
        ),
        (
            r#"fun f(inout a: L, inout c: C): Unit { a.xs.add(3); push(&a.xs, 4); a.xs.removeAt(0); inc(&a.n); a.s = "q"; two(&c.n, &c.m) }
fun main() { var a = l(1); var c = C(1, 2); f(&a, &c); println("${a.xs.size} ${a.xs[0]} ${a.n} ${a.s} ${c.n} ${c.m}") }"#,
            "2 3 2 q 2 12\n",
        ),
        (
            r#"class T(var l: L, var c: C) { inout fun f(): Unit { l.xs.add(2); this.l.xs.add(3); push(&l.xs, 4); inc(&c.n); c.m += 1; l.o = R(5) } }
fun main() { var t = T(l(1), C(1, 2)); t.f(); println("${t.l.xs.size} ${t.c.n} ${t.c.m}") }"#,
            "4 2 3\ndR5\n",
        ),
        (
            r#"fun f(inout a: L?): Unit { if (a != null) { a.n += 1; a.xs.add(3); inc(&a.n); a.o = R(1) } }
fun main() { var a: L? = l(1); f(&a); if (a != null) { println("${a.n} ${a.xs.size}") } }"#,
            "3 2\ndR1\n",
        ),
    ]);
}

/// 右侧或实参提前退出时没有写入，也没有遗留的借用。
#[test]
fn exits_leave_the_value_whole() {
    both(&[
        (
            r#"fun f(b: Boolean): Int { var a = v(1); a.xs.add(if (b) { return 7 } else { 5 }); push(&a.xs, if (b) { 1 } else { return 2 }); return 0 }
fun main() { println("${f(true)}"); println("${f(false)}") }"#,
            "dR1\n7\ndR1\n2\n",
        ),
        (
            r#"fun q(x: Int): Result<Int, String> { if (x == 2) { return Result.Err("e") }; return Result.Ok(x) }
fun f(inout a: L, x: Int): Result<Int, String> { a.xs.add(q(x)?); a.n += q(x)?; return Result.Ok(a.n) }
fun main() { var a = l(1); a.o = R(4); when (f(&a, 1)) { is Result.Ok -> println("ok"); is Result.Err -> println("err") }; when (f(&a, 2)) { is Result.Ok -> println("ok"); is Result.Err -> println("err") }; println("${a.xs.size} ${a.n}") }"#,
            "ok\nerr\n2 2\ndR4\n",
        ),
        (
            r#"fun main() { var a = l(1); a.o = R(3); for (i in 0..<4) { a.xs.add(if (i == 1) { continue } else if (i == 3) { break } else { i }); inc(&a.n); a.o = R(i + 10) }; println("${a.n} ${a.xs.size}") }"#,
            "dR3\ndR10\n3 3\ndR12\n",
        ),
    ]);
}

/// 不可变路径与重叠由检查拒绝；没有占位值或仍被借用的值类在构建时拒绝，不得误编译。
#[test]
fn unavailable_value_class_places_are_rejected() {
    rejected(&[
        (r#"fun main() { val a = v(1); a.xs.add(1) }"#, "L0134"),
        (
            r#"value class K(val xs: MutableList<Int>)
fun main() { var a = K(mutableListOf(1)); a.xs.add(1) }"#,
            "L0134",
        ),
        (
            r#"fun main() { var a = C(1, 2); two(&a.n, &a.n) }"#,
            "L0135",
        ),
        (
            r#"fun main() { var a = v(1); mix(&a.n, a.r) }"#,
            "UnsupportedNode",
        ),
        (
            r#"fun main() { var a = v(1); borrow val b = a.r; inc(&a.n); println("${b.n}") }"#,
            "UnsupportedNode",
        ),
        (
            r#"fun main() { var a = v(1); for (x in a.xs) { inc(&a.n) } }"#,
            "UnsupportedNode",
        ),
    ]);
}

/// SPEC-1575 VPL-01: one exclusive inline List field of a concrete value
/// with a non-vacant Resource sibling. The previously rejected two exact
/// programs remain, now as positives with observable writeback and cleanup.
#[test]
fn nonvacant_value_class_single_list_projection_native() {
    both(&[
        (
            r#"fun main() { val vs = mutableListOf(v(1)); vs[0].xs.add(1) }"#,
            "dR1\n",
        ),
        (
            r#"fun f(inout a: V): Unit { a.xs.add(1) }
fun main() { var a = v(1); f(&a) }"#,
            "dR1\n",
        ),
        (
            r#"fun f(inout a: V): Unit { push(&a.xs, 4) }
fun main() { var a = v(8); f(&a); println("${a.xs.size} ${a.xs[1]} ${a.r.n}") }"#,
            "2 4 8\ndR8\n",
        ),
        (
            r#"fun main() { val vs = mutableListOf(V(1, mutableListOf(1), R(8))); vs[idx(0)].xs.add(arg(4)); println("${vs[0].xs.size} ${vs[0].xs[1]} ${vs[0].r.n}") }"#,
            "i0\na4\n2 4 8\ndR8\n",
        ),
        (
            r#"fun f(inout vs: MutableList<V>) { push(&vs[idx(0)].xs, arg(5)) }
fun main() { var vs = mutableListOf(v(7)); f(&vs); println("${vs[0].xs.size} ${vs[0].xs[1]} ${vs[0].r.n}") }"#,
            "i0\na5\n2 5 7\ndR7\n",
        ),
    ]);
}

/// Preserve index evaluation before the later argument, including on the
/// aborting edge: arg() must not print and the call must not dispatch.
#[test]
fn nonvacant_value_class_projection_bounds_precede_later_argument() {
    let program = format!(
        r#"{VALUES}fun f(inout vs: MutableList<V>) {{ push(&vs[idx(1)].xs, arg(5)) }}
fun main() {{ var vs = mutableListOf(v(7)); f(&vs); println("unexpected") }}"#
    );
    for output in run_single_and_project("check", &program) {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
    }
    for output in run_single_and_project("run", &program) {
        assert_eq!(output.status.code(), Some(134), "{output:?}");
        assert_eq!(output.stdout, b"i1\n", "{output:?}");
        assert!(
            output
                .stderr
                .starts_with(b"abort: index 1 out of bounds for size 1\n"),
            "{output:?}"
        );
    }
}
