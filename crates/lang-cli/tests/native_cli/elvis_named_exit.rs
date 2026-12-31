//! SPEC-1384：`val r = a ?: return -1`，左侧是具名的可空所有者。非空边整体移出载荷，空边离开；
//! 两条边都不得重复析构，也不得漏掉其他所有者。
use std::{ffi::OsStr, fs};

use super::{TestDirectory, assert_both_native_entries, run};

const HELPERS: &str = r#"class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
fun res(id: Int): Res? { if (id == 0) { return null }
    return Res(id) }
fun word(n: Int): String? { if (n == 0) { return null }
    return "w${n}" }
fun nums(n: Int): MutableList<Int>? { if (n == 0) { return null }
    return mutableListOf(n, n + 1) }
fun id_of(x: Res?): Int { if (x == null) { return 0 }
    return x.id }
"#;

fn check(body: &str, expected: &[u8]) {
    assert_both_native_entries(&format!("{HELPERS}{body}"), expected);
}

#[test]
fn a_named_owner_moves_out_or_leaves() {
    check(
        r#"fun whole(own a: Res?): Int { val r = a ?: return -1
    return r.id }
fun text(own a: String?): String { val r = a ?: return "none"
    return "<${r}>" }
fun list(n: Int): Int { val a = nums(n)
    var r = a ?: return -1
    r.add(5)
    return r.size }
fun failure(own a: Res?): Result<Int, String> { val r = a ?: return Err("no")
    return Ok(r.id) }
fun reads_empty(own a: Res?): Int { val r = a ?: return id_of(a) - 5
    return r.id }
fun reused(n: Int): Int { var a = res(n)
    val r = a ?: return -1
    a = res(9)
    return r.id + id_of(a) }
fun main(): Unit { println("${whole(res(1))} ${whole(res(0))}")
    println("${text(word(2))} ${text(word(0))}")
    println("${list(3)} ${list(0)}")
    for (n in 0..<2) { when (failure(res(n))) { is Ok -> println("ok")
        is Err -> println("err") } }
    println("${reads_empty(res(2))} ${reads_empty(res(0))}")
    println("${reused(4)} ${reused(0)}") }
"#,
        b"drop 1\n1 -1\n<w2> none\n3 -1\nerr\ndrop 1\nok\ndrop 2\n2 -5\ndrop 4\ndrop 9\n13 -1\n",
    );
}

/// 空边离开时仍要清理其他所有者与已求值的实参；循环里每轮的所有者各自析构。
#[test]
fn leaving_on_null_releases_every_other_owner() {
    check(
        r#"fun pair(own x: Res, own y: Res): Int { return x.id * 10 + y.id }
fun argument(own a: Res?): Int { return pair(Res(7), a ?: return -1) }
fun chain(own a: Res?, own b: Res?, own c: String?): Int { val x = a ?: return -1
    val y = b ?: return -2
    val z = c ?: return -3
    return x.id + y.id + z.length }
fun looped(n: Int): Int { val keep = Res(50)
    var total = 0
    for (i in 0..<9) { val a = res(n - i)
        if (i == 0) { continue }
        val r = a ?: return total + keep.id
        total += r.id }
    return total }
fun main(): Unit { println("${argument(res(3))}")
    println("${argument(res(0))}")
    println("${chain(res(1), res(2), word(3))}")
    println("${chain(res(1), res(0), word(3))}")
    println("${chain(res(1), res(2), word(0))}")
    println("${looped(3)}") }
"#,
        b"drop 3\ndrop 7\n73\ndrop 7\n-1\ndrop 2\ndrop 1\n5\ndrop 1\n-2\ndrop 2\ndrop 1\n-3\ndrop 3\ndrop 2\ndrop 1\ndrop 50\n53\n",
    );
}

/// `continue` 把空值留给下一轮重新赋值，`break` 之后不再析构；两处都不得提前释放空包装。
#[test]
fn a_null_left_for_the_next_iteration_stays_usable() {
    check(
        r#"fun refilled(n: Int): Int { var a = nums(n)
    var total = 0
    for (i in 0..<4) { val r = a ?: continue
        total += r.size
        a = nums(i) }
    return total }
fun restarted(n: Int): Int { var a = nums(n)
    var total = 0
    for (i in 0..<4) { if (a == null) { a = nums(i) }
        val r = a ?: continue
        total += r.size
        a = null }
    return total }
fun counted(n: Int): Int { var a = word(n)
    var total = 0
    var k = n
    while (true) { val r = a ?: break
        total += r.length
        k -= 1
        a = word(k) }
    return total }
fun main(): Unit { println("${refilled(3)} ${refilled(0)}")
    println("${restarted(3)} ${restarted(0)}")
    println("${counted(3)} ${counted(0)}") }
"#,
        b"2 0\n8 6\n6 0\n",
    );
}

/// 右侧可以把已知为空的左侧整体交出去；泛型载荷按实例化后的类型移出。
#[test]
fn the_fallback_may_hand_on_the_empty_owner() {
    check(
        r#"fun give(own x: Res?): Int { return id_of(x) + 50 }
fun handed(own a: Res?): Int { val r = a ?: return give(a)
    return r.id }
fun <T> pick(own a: T?, own other: T): T { val r = a ?: return other
    return r }
fun main(): Unit { println("${handed(res(3))} ${handed(res(0))}")
    println("${pick(res(1), Res(2)).id}")
    println("${pick(res(0), Res(4)).id}")
    println("${pick(word(0), "s")} ${pick<Int>(5, 6)}") }
"#,
        b"drop 3\n3 50\ndrop 2\ndrop 1\n1\ndrop 4\n4\ns 5\n",
    );
}

/// 移出后左侧已搬空；借用形参不能移出；只在部分分支移走资源需要条件析构，仍拒绝。
#[test]
fn unsound_or_conditional_moves_stay_refused() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    for (body, expected) in [
        (
            "fun f(own a: Res?): Int { val r = a ?: return -1\n return r.id + id_of(a) }",
            "L0131",
        ),
        (
            "fun f(a: Res?): Int { val r = a ?: return -1\n return r.id }",
            "L0133",
        ),
    ] {
        fs::write(
            &source,
            format!("{HELPERS}{body}\nfun main(): Unit {{ println(\"${{f(res(1))}}\") }}\n"),
        )
        .expect("source write");
        let output = run([OsStr::new("run"), source.as_os_str()]);
        assert!(!output.status.success(), "{body}: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(expected),
            "{body}: {output:?}"
        );
    }
    // SPEC-1576: conditional owner drop slots lower this valid conditional move cleanly.
    fs::write(
        &source,
        format!(
            "{HELPERS}fun f(own a: Res?): Int {{ var t = 0\n if (t == 0) {{ val r = a ?: return -1\n  t = r.id }}\n return t }}\nfun main(): Unit {{ println(\"${{f(res(1))}}\") }}\n"
        ),
    )
    .expect("source write");
    let output = run([OsStr::new("run"), source.as_os_str()]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(output.stdout, b"drop 1\n1\n", "{output:?}");
}
