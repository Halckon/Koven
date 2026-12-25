//! SPEC-1384：`val r = a ?: return -1`，左侧是具名的可空所有者。非空边整体移出载荷，空边离开；
//! 两条边都不得重复析构，也不得漏掉其他所有者。
use super::assert_both_native_entries;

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
        r#"fun object(own a: Res?): Int { val r = a ?: return -1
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
fun main(): Unit { println("${object(res(1))} ${object(res(0))}")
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
