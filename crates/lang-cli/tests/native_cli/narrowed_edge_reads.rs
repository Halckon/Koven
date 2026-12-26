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

/// 只在一条边上求值的操作数改写了外层对象：该边消费旧视图，另一条边须在汇合前归还它。
#[test]
fn a_conditional_operand_may_mutate_a_narrowed_owner() {
    check(
        r#"class Part(var n: Int) { inout fun add(k: Int): Int { this.n += k
    return this.n } }
class Hold(var part: Part, var xs: MutableList<Int>)
fun res(id: Int): Res? { if (id == 0) { return null }
    return Res(id) }
fun hold(n: Int): Hold? { if (n == 0) { return null }
    return Hold(Part(n), mutableListOf(n, 7)) }
fun fallback(id: Int): Unit { var v = nums(3)
    if (v == null) { return }
    val r = res(id) ?: Res(v.removeAt(2))
    println("${r.id} ${v.size}") }
fun argument(m: Adder?): Unit { var h = hold(1)
    if (h == null) { return }
    val sum = m?.plus(h.part.add(6)) ?: 9
    println("${sum} ${h.part.n}") }
fun main(): Unit { fallback(4)
    fallback(0)
    argument(adder(5))
    argument(adder(0))
    var h = hold(3)
    if (h == null) { return }
    println("${h.part.add(h.xs[1])} ${h.part.n}") }
"#,
        b"4 3\ndrop 4\n2 2\ndrop 2\n12 7\n9 1\n10 10\n",
    );
}

/// 每次只在一侧改写时，两条边的视图状态必须在汇合处一致，否则校验状态逐次翻倍直到超限。
#[test]
fn repeated_conditional_mutations_stay_linear_to_verify() {
    let steps = "    if (h.part.n > 3) { h.part.bump() }\n".repeat(30);
    check(
        &format!(
            r#"class Part(var n: Int) {{ inout fun bump(): Unit {{ this.n += 1 }} }}
class Hold(var part: Part)
fun hold(n: Int): Hold? {{ if (n == 0) {{ return null }}
    return Hold(Part(n)) }}
fun main(): Unit {{ var h = hold(4)
    if (h == null) {{ return }}
{steps}    println("${{h.part.n}}") }}
"#
        ),
        b"34\n",
    );
}
