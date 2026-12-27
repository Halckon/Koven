//! SPEC-1387：判空后把对象的字段作 `&` 实参。借用期间取出载荷，调用返回后装回，非空证明继续有效。
use std::{ffi::OsStr, fs};

use super::{TestDirectory, assert_both_native_entries, run};

const HELPERS: &str = r#"class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
class Pen(var n: Int, var name: String)
class Box2(var res: Res, var pen: Pen, var xs: MutableList<Int>, var k: Int) {
    deinit() { println("box ${this.res.id}") } }
fun boxed(n: Int): Box2? { if (n == 0) { return null }
    return Box2(Res(n), Pen(n, "p"), mutableListOf(n), n) }
fun bump(inout k: Int): Unit { k += 1 }
fun write(inout p: Pen, k: Int): Int { p.n += k
    return p.n }
fun swap_in(inout r: Res, id: Int): Unit { r = Res(id) }
fun grow(inout xs: MutableList<Int>, k: Int): Unit { xs.add(k) }
fun both(inout p: Pen, inout k: Int): Unit { p.n += k
    k += 1 }
"#;

fn check(body: &str, expected: &[u8]) {
    assert_both_native_entries(&format!("{HELPERS}{body}"), expected);
}

/// 标量、对象、容器字段都能就地改写；同一对象的两个字段可以同时交出；之后仍按非空读取。
#[test]
fn fields_of_a_narrowed_owner_are_lent_exclusively() {
    check(
        r#"fun kinds(n: Int): Int { val a = boxed(n)
    if (a == null) { return -1 }
    bump(&a.k)
    bump(&a.k)
    write(&a.pen, 5)
    grow(&a.xs, 9)
    both(&a.pen, &a.k)
    return a.k * 100 + a.pen.n * 10 + a.xs.size }
fun param(own a: Box2?): Int { if (a == null) { return -1 }
    bump(&a.k)
    return a.k }
fun plain(own a: Box2): Int { bump(&a.k)
    return a.k }
fun main(): Unit { println("${kinds(3)}")
    println("${kinds(0)}")
    println("${param(boxed(3))}")
    println("${param(boxed(0))}")
    println("${plain(Box2(Res(5), Pen(1, "q"), mutableListOf(1), 1))}") }
"#,
        b"box 3\ndrop 3\n732\n-1\nbox 3\ndrop 3\n4\n-1\nbox 5\ndrop 5\n2\n",
    );
}

/// 被替换的资源字段立即析构一次，新值随对象析构一次。
#[test]
fn replacing_a_resource_field_drops_the_old_value_once() {
    check(
        r#"fun replaced(n: Int): Int { val a = boxed(n)
    if (a == null) { return -1 }
    swap_in(&a.res, 9)
    println("swapped")
    return a.res.id }
fun main(): Unit { println("${replaced(3)}")
    println("${replaced(0)}") }
"#,
        b"drop 3\nswapped\nbox 9\ndrop 9\n9\n-1\n",
    );
}

/// 循环、提前离开、部分分支与短路条件里改写后，汇合处仍是同一个非空对象。
#[test]
fn control_flow_keeps_the_narrowed_owner_whole() {
    check(
        r#"fun looped(n: Int): Int { val a = boxed(n)
    if (a == null) { return -1 }
    for (i in 0..<9) { bump(&a.k)
        if (a.k > 5) { break }
        if (i == 1) { continue }
        write(&a.pen, i) }
    return a.k * 10 + a.pen.n }
fun branch(n: Int, flag: Boolean): Int { val a = boxed(n)
    if (a == null) { return -1 }
    if (flag) { both(&a.pen, &a.k) } else { println("skip") }
    return a.pen.n }
fun condition(n: Int): Int { val a = boxed(n)
    if (a != null && write(&a.pen, 5) > 4) { return a.pen.n }
    return 0 }
fun main(): Unit { println("${looped(3)}")
    println("${branch(3, true)}")
    println("${branch(3, false)}")
    println("${condition(3)}")
    println("${condition(0)}") }
"#,
        b"box 3\ndrop 3\n63\nbox 3\ndrop 3\n6\nskip\nbox 3\ndrop 3\n3\nbox 3\ndrop 3\n8\n0\n",
    );
}

/// `&a` 的类型是声明类型 `T?`，不随判空收窄；借用形参没有独占权；对象另一字段仍被借用时暂不支持。
#[test]
fn whole_values_and_shared_owners_stay_refused() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    for (body, expected) in [
        (
            "fun swap_box(inout b: Box2, k: Int): Unit { b.k += k }\nfun f(n: Int): Int { var a = boxed(n)\n if (a == null) { return -1 }\n swap_box(&a, 1)\n return a.k }",
            "L0084",
        ),
        (
            "fun g(a: Box2?): Int { if (a == null) { return -1 }\n bump(&a.k)\n return a.k }\nfun f(n: Int): Int { val a = boxed(n)\n return g(a) }",
            "L0134",
        ),
        (
            "fun mix(p: Pen, inout k: Int): Int { k += p.n\n return k }\nfun f(n: Int): Int { val a = boxed(n)\n if (a == null) { return -1 }\n return mix(a.pen, &a.k) }",
            "UnsupportedNode",
        ),
    ] {
        fs::write(
            &source,
            format!("{HELPERS}{body}\nfun main(): Unit {{ println(\"${{f(1)}}\") }}\n"),
        )
        .expect("source write");
        let output = run([OsStr::new("run"), source.as_os_str()]);
        assert!(!output.status.success(), "{body}: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(expected),
            "{body}: {output:?}"
        );
    }
}
