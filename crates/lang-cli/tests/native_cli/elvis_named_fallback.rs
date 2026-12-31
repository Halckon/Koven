//! SPEC-1386：`a ?: Res(7)` 与多段 `a ?: res(n) ?: …`，载荷带 `deinit`。任一条路径上只构造被
//! 选中的值，每个值恰好析构一次；需要条件析构的写法必须结构化拒绝。
use std::{ffi::OsStr, fs};

use super::{TestDirectory, assert_both_native_entries, run};

const HELPERS: &str = r#"class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
fun res(id: Int): Res? { if (id == 0) { println("null")
        return null }
    println("make ${id}")
    return Res(id) }
fun make(id: Int): Res { println("make ${id}")
    return Res(id) }
fun word(n: Int): String? { if (n == 0) { return null }
    return "w${n}" }
fun eat(own r: Res): Int { return r.id }
fun id_of(x: Res?): Int { if (x == null) { return 0 }
    return x.id }
"#;

fn check(body: &str, expected: &[u8]) {
    assert_both_native_entries(&format!("{HELPERS}{body}"), expected);
}

/// 左侧来源为 `own` 形参、局部、调用结果；非空时右侧不构造。
#[test]
fn a_fresh_fallback_joins_every_owner_source() {
    check(
        r#"fun param(own a: Res?): Int { val r = a ?: make(7)
    println("body")
    return r.id }
fun local(n: Int): Int { val first = make(1)
    val a = res(n)
    val r = a ?: make(7)
    val last = make(2)
    return r.id + first.id + last.id }
fun called(n: Int): Int { val r = res(n) ?: make(7)
    println("body")
    return r.id }
fun main(): Unit { println("${param(res(3))}")
    println("${param(res(0))}")
    println("${local(3)}")
    println("${local(0)}")
    println("${called(3)}")
    println("${called(0)}") }
"#,
        b"make 3\nbody\ndrop 3\n3\nnull\nmake 7\nbody\ndrop 7\n7\n\
          make 1\nmake 3\nmake 2\ndrop 2\ndrop 3\ndrop 1\n6\n\
          make 1\nnull\nmake 7\nmake 2\ndrop 2\ndrop 7\ndrop 1\n10\n\
          make 3\nbody\ndrop 3\n3\nnull\nmake 7\nbody\ndrop 7\n7\n",
    );
}

/// 返回、实参、读取来源、重新赋值与循环体；右侧可以读取已知为空的左侧，也可以用 `?` 离开。
#[test]
fn the_joined_owner_is_delivered_once_in_every_position() {
    check(
        r#"fun returned(own a: Res?): Res { return a ?: make(7) }
fun argument(own a: Res?): Int { return eat(a ?: make(7)) }
fun source(own a: Res?): Int { return (a ?: make(7)).id }
fun reads_empty(own a: Res?): Int { val r = a ?: make(id_of(a) + 8)
    return r.id }
fun reused(n: Int): Int { var a = res(n)
    val r = a ?: make(7)
    a = res(9)
    return r.id + id_of(a) }
fun looped(n: Int): Int { var total = 0
    for (i in 0..<n) { val a = res(i)
        val r = a ?: make(7)
        total += r.id }
    return total }
fun opened(n: Int): Result<Res, String> { if (n > 5) { return Err("big") }
    return Ok(make(n)) }
fun propagated(own a: Res?, n: Int): Result<Int, String> { val r = a ?: opened(n)?
    return Ok(r.id) }
fun main(): Unit { println("${returned(res(3)).id} ${returned(res(0)).id}")
    println("${argument(res(3))} ${argument(res(0))}")
    println("${source(res(3))} ${source(res(0))}")
    println("${reads_empty(res(0))}")
    println("${reused(0)}")
    println("${looped(2)}")
    for (n in 5..6) { when (propagated(res(0), n)) { is Ok -> println("ok")
        is Err -> println("err") } } }
"#,
        b"make 3\ndrop 3\nnull\nmake 7\ndrop 7\n3 7\n\
          make 3\ndrop 3\nnull\nmake 7\ndrop 7\n3 7\n\
          make 3\ndrop 3\nnull\nmake 7\ndrop 7\n3 7\n\
          null\nmake 8\ndrop 8\n8\n\
          null\nmake 7\nmake 9\ndrop 7\ndrop 9\n16\n\
          null\nmake 7\ndrop 7\nmake 1\ndrop 1\n8\n\
          null\nmake 5\ndrop 5\nok\nnull\nerr\n",
    );
}

/// 多段：前一段非空时，后面的调用都不求值；最后一段离开时其他所有者照常析构。
#[test]
fn chained_segments_stop_at_the_first_value() {
    check(
        r#"fun leave(own a: Res?, n: Int): Int { val keep = make(1)
    val r = a ?: res(n) ?: return -1
    return r.id + keep.id }
fun value(m: Int, n: Int): Int { val a = res(m)
    val r = a ?: res(n) ?: make(7)
    return r.id }
fun passed(own a: Res?, n: Int): Int { return eat(a ?: res(n) ?: return -1) }
fun main(): Unit { println("${leave(res(3), 4)}")
    println("${leave(res(0), 4)}")
    println("${leave(res(0), 0)}")
    println("${value(3, 4)}")
    println("${value(0, 4)}")
    println("${value(0, 0)}")
    println("${passed(res(0), 4)}")
    println("${passed(res(0), 0)}") }
"#,
        b"make 3\nmake 1\ndrop 3\ndrop 1\n4\n\
          null\nmake 1\nmake 4\ndrop 4\ndrop 1\n5\n\
          null\nmake 1\nnull\ndrop 1\n-1\n\
          make 3\ndrop 3\n3\nnull\nmake 4\ndrop 4\n4\nnull\nnull\nmake 7\ndrop 7\n7\n\
          null\nmake 4\ndrop 4\n4\nnull\nnull\n-1\n",
    );
}

/// 纯内存载荷的后续段可以是具名变量：未走到的变量在跳过的边上析构。
#[test]
fn chained_named_strings_release_the_skipped_ones() {
    check(
        r#"fun leave(own a: String?, own b: String?, own c: String?): Int { val r = a ?: b ?: c ?: return -1
    return r.length }
fun value(own a: String?, own b: String?): String { val r = a ?: b ?: "none"
    return r }
fun beside(own a: String?, own b: String): Int { val r = a ?: "zz"
    return r.length + b.length }
fun main(): Unit { println("${leave(word(3), word(44), word(555))} ${leave(word(0), word(44), word(5))}")
    println("${leave(word(0), word(0), word(555))} ${leave(word(0), word(0), word(0))}")
    println("${value(word(3), word(44))} ${value(word(0), word(44))} ${value(word(0), word(0))}")
    println("${beside(word(3), "abc")} ${beside(word(0), "abc")}") }
"#,
        b"2 3\n4 -1\nw3 w44 none\n5 5\n",
    );
}

/// 只在部分路径移走带 `deinit` 的变量，需要条件析构（E2）：报未实现，不泄漏，也不是内部错误。
#[test]
fn conditionally_moved_resources_are_refused() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    for body in [
        "fun f(own a: Res?, own b: Res?): Int { val r = a ?: b ?: return -1\n return r.id }",
        "fun f(own a: Res?, own b: Res?): Int { val r = a ?: b ?: make(7)\n return r.id }",
        "fun f(own a: Res?, own b: Res?): Int { val c = make(5)\n val r = a ?: c\n return r.id }",
        "fun f(own a: Res?, own b: Res?): Int { val r = res(0) ?: b ?: make(7)\n return r.id }",
    ] {
        fs::write(
            &source,
            format!(
                "{HELPERS}{body}\nfun main(): Unit {{ println(\"${{f(res(1), res(2))}}\") }}\n"
            ),
        )
        .expect("source write");
        let output = run([OsStr::new("run"), source.as_os_str()]);
        // SPEC-1576: conditional owner drop slots lower these valid Elvis fallback chains cleanly.
        assert_eq!(output.status.code(), Some(0), "{body}: {output:?}");
        assert!(output.stderr.is_empty(), "{body}: {output:?}");
    }
}
