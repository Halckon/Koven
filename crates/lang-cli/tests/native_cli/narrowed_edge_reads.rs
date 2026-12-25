//! SPEC-1368、1369：判空视图因改写或汇合而结束后，下一次读取落在只执行一次的条件边上。
//! 该边自行取得的视图必须在汇合之前归还。
use super::assert_both_native_entries;

const HELPERS: &str = r#"class Res(val id: Int) { deinit() { println("drop ${this.id}") } }
class Adder(val base: Int) { fun plus(k: Int): Int { return this.base + k } }
fun nums(own n: Int): MutableList<Int>? { if (n == 0) { return null }
    var out = mutableListOf<Int>()
    for (i in 0..<n) { out.add(i) }
    return out }
fun none(): Int? { return null }
fun some(): Int? { return 1 }
fun word(n: Int): String? { if (n == 0) { return null }
    return "w" }
fun adder(n: Int): Adder? { if (n == 0) { return null }
    return Adder(n) }
"#;

fn check(body: &str, expected: &[u8]) {
    assert_both_native_entries(&format!("{HELPERS}{body}"), expected);
}

/// 两条边各取一次：空边读取容器，非空边不读取，且容器的最后一次使用就在空边上。
#[test]
fn an_elvis_fallback_reads_after_a_joined_mutation() {
    check(
        r#"fun last(): Unit { var v = nums(2)
    if (v == null) { return }
    if (some() == 1) { v.add(9) }
    println("${none() ?: v.size}") }
fun main(): Unit { var v = nums(1)
    if (v == null) { return }
    if (some() == 1) { v.add(2) }
    println("${none() ?: v.size} ${some() ?: v.size}")
    for (i in 0..<2) { v.insertAt(0, none() ?: v.size) }
    val text: String = word(0) ?: "z${v.size}"
    println("${text} ${v[0]} ${v.size}")
    last() }
"#,
        b"2 1\nz4 3 4\n3\n",
    );
}

#[test]
fn a_safe_call_argument_reads_after_a_joined_mutation() {
    check(
        r#"fun total(m: Adder?): Int { var v = nums(1)
    if (v == null) { return 0 }
    if (some() == 1) { v.add(2) }
    val sum = m?.plus(v.size) ?: 0
    return sum * 10 + v.size }
fun main(): Unit { println("${total(adder(5))} ${total(adder(0))}") }
"#,
        b"72 2\n",
    );
}

#[test]
fn a_when_condition_reads_after_a_joined_mutation() {
    check(
        r#"fun pick(own n: Int): String { var v = nums(2)
    if (v == null) { return "none" }
    if (some() == 1) { v.add(7) }
    val found = when (n) { v[2] -> "last"
        100, v.size -> "size"
        in 0..<v.size -> "inside"
        else -> "out" }
    return "${found}${v.size}" }
fun main(): Unit { println("${pick(7)} ${pick(3)} ${pick(1)} ${pick(50)} ${pick(100)}") }
"#,
        b"last3 size3 inside3 out3 size3\n",
    );
}

/// `inout` 形参借给 `T?`：先共享借用再改成可空视图，借用结束后仍可改写。
#[test]
fn an_inout_parameter_is_lent_to_a_nullable_parameter() {
    check(
        r#"fun id_of(x: Res?): Int { if (x == null) { return 0 }
    return x.id }
fun count(x: MutableList<Int>?): Int { return x?.size ?: 0 }
fun update(inout r: Res, inout xs: MutableList<Int>): Int { val before = id_of(r) + count(xs)
    r = Res(8)
    xs.add(1)
    return before * 100 + id_of(r) * 10 + count(xs) }
fun main(): Unit { var r = Res(4)
    var xs = mutableListOf(1, 2)
    println("${update(&r, &xs)}")
    println("${r.id}") }
"#,
        b"drop 4\n683\n8\ndrop 8\n",
    );
}
