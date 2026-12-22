use std::{ffi::OsStr, fs};

use super::{TestDirectory, assert_both_native_entries, run};

#[test]
fn copyable_elvis_executes_the_original_native_probe() {
    assert_both_native_entries(
        include_str!("../../../../conformance/probes/p15_elvis.ko"),
        b"elvis\n",
    );
}

#[test]
fn copyable_elvis_evaluates_fallback_only_for_an_absent_value() {
    assert_both_native_entries(
        r#"
fun fallback(): Int {
    println("fallback")
    return 7
}
fun choose(left: Int?): Int = ((left) ?: (fallback()))
fun prefer(left: Long?, fallback: Long): Long = left ?: fallback
fun main(): Unit {
    if (choose(0) != 0) { error("present") }
    println("present")
    if (choose(null) != 7) { error("absent") }
    println("absent")
    if (prefer(null, 11L) != 11L || prefer(4L, 11L) != 4L) { error("long") }
    println("long")
}
"#,
        b"present\nfallback\nabsent\nlong\n",
    );
}

#[test]
fn local_nullable_conversion_elvis_preserves_zero_and_uses_the_signed_fallback() {
    assert_both_native_entries(
        r#"
fun report(value: Long): Unit {
    val converted = value.toIntOrNull()
    println("with literal: ${(converted) ?: (-1)}")
}

fun main(): Unit {
    report(0L)
    report(42L)
    report(5000000000L)
}
"#,
        b"with literal: 0\nwith literal: 42\nwith literal: -1\n",
    );
}

#[test]
fn query_integer_conversion_tail_executes_in_both_entries() {
    let complete_source = include_str!("../../../../conformance/programs/query_pipeline/main.ko");
    let start = complete_source
        .find("    val okSmall = ")
        .expect("query integer conversion tail");
    let source = format!("fun main(): Unit {{\n{}", &complete_source[start..]);
    assert_both_native_entries(&source, b"toIntOrNull: 42, -1\n");
}

#[test]
fn copyable_map_lookup_elvis_keeps_present_values_and_evaluates_fallback_only_on_miss() {
    assert_both_native_entries(
        r#"
value class MetricKey(val region: String, val tier: Int)

fun key(region: String, tier: Int): MetricKey {
    println("key")
    return MetricKey(region.clone(), tier)
}

fun fallback(): Int {
    println("fallback")
    return -1
}

fun main(): Unit {
    var counters = mutableMapOf<MetricKey, Int>()
    counters[MetricKey("us", 1)] = 0
    counters[MetricKey("eu", 2)] = 7
    val (tier, region) = MetricKey("us", 1)
    val hit = counters[key(region, tier)] ?: fallback()
    val miss = (counters.get(key(region, 2))) ?: fallback()
    if (hit != 0 || miss != -1) { error("wrong lookup") }
    if ((counters[MetricKey("eu", 2)] ?: -1) != 7) { error("changed map") }
    println("map key (${region}, t${tier}): ${hit}, ${miss}")
}
"#,
        b"key\nkey\nfallback\nmap key (us, t1): 0, -1\n",
    );
}

#[test]
fn map_elvis_with_borrowed_string_argument_runs_once_after_equal_key_removal() {
    assert_both_native_entries(
        include_str!("../fixtures/map-elvis-mp01/main.ko"),
        include_bytes!("../fixtures/map-elvis-mp01/main.stdout"),
    );
}

#[test]
fn copyable_map_range_lookup_elvis_preserves_bounds_and_calls_fallback_only_on_miss() {
    assert_both_native_entries(
        r#"
fun key(i: Int): Int {
    println("key")
    return i
}

fun fallback(): IntRange {
    println("fallback")
    return 10..<12
}

fun longFallback(): LongRange {
    println("long fallback")
    return 20L..21L
}

fun main(): Unit {
    var map = mutableMapOf<Int, IntRange>()
    map.put(0, 1..3)
    val hit = (map[key(0)]) ?: fallback()
    val miss = map.get(key(1)) ?: fallback()
    if (1 !in hit || 0 in hit || 3 !in hit || 4 in hit) { error("hit bounds") }
    if (10 !in miss || 9 in miss || 11 !in miss || 12 in miss) { error("miss bounds") }
    var longMap = mutableMapOf<Int, LongRange>()
    longMap.put(0, 5L..<7L)
    val longHit = longMap.get(key(0)) ?: longFallback()
    val longMiss = longMap[key(1)] ?: longFallback()
    if (5L !in longHit || 4L in longHit || 6L !in longHit || 7L in longHit) { error("long hit bounds") }
    if (20L !in longMiss || 19L in longMiss || 21L !in longMiss || 22L in longMiss) { error("long miss bounds") }
    println("range")
}
"#,
        b"key\nkey\nfallback\nkey\nkey\nlong fallback\nrange\n",
    );
}

#[test]
fn copyable_nominal_map_lookup_elvis_preserves_fields_and_runs_fallback_only_on_miss() {
    assert_both_native_entries(
        r#"
value class Point(val x: Int, val marked: Boolean)
enum class Code { Empty, Number(value: Int) }

fun key(i: Int): Int {
    println("key")
    return i
}

fun fallbackPoint(): Point {
    println("fallback point")
    return Point(-1, true)
}

fun fallbackCode(): Code {
    println("fallback code")
    return Code.Number(7)
}

fun main(): Unit {
    var points = mutableMapOf<Int, Point>()
    points.put(0, Point(0, false))
    val point = (points[key(0)]) ?: fallbackPoint()
    val absent = points.get(key(1)) ?: fallbackPoint()
    if (point.x != 0 || point.marked || absent.x != -1 || !absent.marked) { error("point") }

    var codes = mutableMapOf<Int, Code>()
    codes.put(0, Code.Empty)
    codes.put(1, Code.Number(42))
    val empty = codes.get(key(0)) ?: fallbackCode()
    val number = codes[key(1)] ?: fallbackCode()
    val missing = codes.get(key(2)) ?: fallbackCode()
    when (empty) {
        Code.Empty -> println("empty")
        is Code.Number -> error("present empty case")
    }
    when (number) {
        Code.Empty -> error("missing number")
        is Code.Number -> if (number.value != 42) { error("number payload") }
    }
    when (missing) {
        Code.Empty -> error("wrong fallback case")
        is Code.Number -> if (missing.value != 7) { error("fallback payload") }
    }
    println("nominal")
}
"#,
        b"key\nkey\nfallback point\nkey\nkey\nkey\nfallback code\nempty\nnominal\n",
    );
}

#[test]
fn copyable_get_or_null_elvis_reads_each_index_once_and_falls_back_only_for_absence() {
    assert_both_native_entries(
        r#"
fun array(): Array<Double> {
    println("receiver")
    return arrayOf(0.0, 2.5)
}
fun index(i: Int): Int {
    println("index")
    return i
}
fun fallback(): Double {
    println("fallback")
    return 4.5
}
fun read(i: Int): Double = (array().getOrNull(index(i))) ?: fallback()
fun main(): Unit {
    if (read(0) != 0.0) { error("present zero") }
    if (read(-1) != 4.5) { error("negative") }
    if (read(2) != 4.5) { error("past end") }

    val items = listOf<Int?>(null, 0)
    val fromNull = items.getOrNull(0) ?: 7
    val fromZero = items.getOrNull(1) ?: 8
    if (fromNull != 7 || fromZero != 0) { error("nullable element") }

    var flags = mutableListOf(false)
    val flag = flags.getOrNull(0) ?: true
    if (flag) { error("present false") }
    val letter = arrayOf('中').getOrNull(0) ?: '果'
    if (letter != '中') { error("present char") }
    println("index fallback")
}
"#,
        b"receiver\nindex\nreceiver\nindex\nfallback\nreceiver\nindex\nfallback\nindex fallback\n",
    );
}

#[test]
fn copyable_get_or_null_elvis_preserves_zero_and_evaluates_named_index_once() {
    assert_both_native_entries(
        r#"
fun offset(i: Int): Int { println("index"); return i + 1 }
fun miss(i: Int): Int { println("fallback"); return i }
fun main(): Unit {
    val values = listOf(0, -2)
    println("${values.getOrNull(-1) ?: -1}")
    println("${values.getOrNull(1) ?: -1}")
    println("${values.getOrNull(index = offset(-1)) ?: miss(2)}")
    println("${values.getOrNull(index = offset(1)) ?: miss(3)}")
}
"#,
        b"-1\n-2\nindex\n0\nindex\nfallback\n3\n",
    );
}

#[test]
fn copyable_integer_elvis_evaluates_operands_once_and_falls_back_on_failure() {
    assert_both_native_entries(
        r#"
fun operand(n: Int): Int { println("operand ${n}"); return n }
fun miss(n: Int): Int { println("fallback"); return n }
fun main(): Unit {
    val hi = 2147483647
    val lo = -2147483648
    println("${operand(3).checkedPlus(other = operand(-3)) ?: miss(1)}")
    println("${operand(hi).checkedPlus(operand(1)) ?: miss(2)}")
    println("${lo.checkedMinus(1) ?: -1}")
    println("${hi.checkedTimes(2) ?: -2}")
    println("${lo.checkedDiv(-1) ?: -3}")
    println("${7.checkedDiv(0) ?: 8}")
    println("${lo.checkedRem(-1) ?: -4}")
    println("${7.checkedRem(0) ?: -5}")
}
"#,
        b"operand 3\noperand -3\n0\noperand 2147483647\noperand 1\nfallback\n2\n-1\n-2\n-3\n8\n0\n-5\n",
    );
}

#[test]
fn copyable_integer_elvis_converts_in_range_and_falls_back_on_overflow() {
    assert_both_native_entries(
        r#"
fun narrow(n: Long): Int = (n.toIntOrNull()) ?: -1
fun main(): Unit {
    println("${narrow(0L)} ${narrow(-2L)} ${narrow(2147483647L)} ${narrow(2147483648L)}")
}
"#,
        b"0 -2 2147483647 -1\n",
    );
}

#[test]
fn copyable_conversion_elvis_distinguishes_truncated_zero_from_failed_floats() {
    assert_both_native_entries(
        r#"
fun observe(n: Double): Double { println("read"); return n }
fun miss(n:Int):Int { println("miss"); return n }
fun main(): Unit {
    val nan = 0.0 / 0.0
    val inf = 1.0 / 0.0
    println("${observe(-0.0).toIntOrNull() ?: miss(1)}")
    println("${(observe(-2.9).toIntOrNull()) ?: miss(2)}")
    println("${observe(nan).toIntOrNull() ?: miss(3)}")
    println("${observe(2147483648.0).toIntOrNull() ?: miss(4)}")
    println("${inf.toLongOrNull() ?: -5L} ${(-0.5f).toUIntOrNull() ?: 6u} ${(-1.5f).toULongOrNull() ?: 7uL}")
}
"#,
        b"read\n0\nread\n-2\nread\nmiss\n3\nread\nmiss\n4\n-5 0 7\n",
    );
}

#[test]
fn copyable_conversion_elvis_preserves_valid_code_points_and_lazily_replaces_invalid_ones() {
    assert_both_native_entries(
        r#"
fun observed(n: Int): Int { println("read"); return n }
fun miss(): Char { println("miss"); return '?' }
fun decode(code: Int): Char = (observed(code).toCharOrNull()) ?: miss()
fun main(): Unit {
    println("${decode(0).code}")
    println("${decode(1114111).code}")
    println("${decode(55296)}")
    println("${decode(1114112)}")
    println("${decode(-1)}")
}
"#,
        b"read\n0\nread\n1114111\nread\nmiss\n?\nread\nmiss\n?\nread\nmiss\n?\n",
    );
}

#[test]
fn nested_scalar_elvis_releases_the_parent_before_the_selected_fallback() {
    assert_both_native_entries(
        r#"
class User(val score: Int) { deinit() { println("user") } }
class Parent(val user: User?) { deinit() { println("parent") } }
fun make(n: Int): Parent {
    println("make")
    return if (n == 0) Parent(null) else Parent(User(n))
}
fun observed(n: Double): Double { println("convert"); return n }
fun miss(): Int { println("miss"); return -1 }
fun score(n: Int, x: Double): Int = ((make(n)).user)?.score ?: ((observed(x).toIntOrNull() ?: miss()))
fun literal(n: Int): Int = make(n).user?.score ?: ((-2.9).toIntOrNull() ?: -1)
fun main() {
    println("${score(9, 1.0)}")
    println("${score(0, -0.5)}")
    println("${score(0, 2147483648.0)}")
    println("${literal(0)}")
}
"#,
        b"make\nparent\nuser\n9\nmake\nparent\nconvert\n0\nmake\nparent\nconvert\nmiss\n-1\nmake\nparent\n-2\n",
    );
}

#[test]
fn nested_scalar_elvis_short_circuits_each_nullable_call_in_source_order() {
    assert_both_native_entries(
        r#"
fun pick(n: Int): Int? { println("pick ${n}"); if (n < 0) { return null }; return n }
fun miss(n: Int): Int { println("miss"); return n }
fun choose(a: Int, b: Int): Int = pick(a) ?: pick(b) ?: miss(7)
fun main() {
    println("${choose(0, 1)}")
    println("${choose(-1, 2)}")
    println("${choose(-1, -2)}")
}
"#,
        b"pick 0\n0\npick -1\npick 2\n2\npick -1\npick -2\nmiss\n7\n",
    );
}

#[test]
fn nested_get_or_null_reads_each_selected_index_once_and_preserves_zero() {
    assert_both_native_entries(
        r#"
fun index(i: Int): Int { println("index ${i}"); return i }
fun miss(): Int { println("miss"); return -1 }
fun pick(values: List<Int?>, a: Int, b: Int): Int {
    return values.getOrNull(index(a)) ?: ((values.getOrNull(index = index(b))) ?: miss())
}
fun main() {
    val values = listOf<Int?>(null, 0, 2)
    println("${pick(values, 1, 2)}")
    println("${pick(values, 0, 2)}")
    println("${pick(values, -1, 0)}")
    println("${pick(values, 3, 3)}")
}
"#,
        b"index 1\n0\nindex 0\nindex 2\n2\nindex -1\nindex 0\nmiss\n-1\nindex 3\nindex 3\nmiss\n-1\n",
    );
}

#[test]
fn nested_get_or_null_after_checked_division_releases_each_local_borrow() {
    assert_both_native_entries(
        r#"
fun index(i: Int): Int { println("index ${i}"); return i }
fun main() {
    val a = arrayOf(4)
    var b = mutableListOf(0)
    val first = 0.checkedDiv(1) ?: a.getOrNull(index(0)) ?: b.getOrNull(index(1)) ?: -1
    val second = 1.checkedDiv(0) ?: ((a)).getOrNull(index(1)) ?: b.getOrNull(index(0)) ?: -1
    b.add(9)
    val last = a.getOrNull(-1) ?: b.getOrNull(1) ?: -1
    println("${first} ${second} ${last}")
}
"#,
        b"index 1\nindex 0\n0 0 9\n",
    );
}

#[test]
fn nested_get_or_null_requires_a_named_receiver_and_non_consuming_index() {
    assert_unsupported_elvis(&[
        r#"fun bump(inout n: Int): Int { n = n + 1; return n }
fun main() { var n = 0; val xs = listOf(0); val x = 1.checkedDiv(0) ?: xs.getOrNull(bump(&n)) ?: 7; println("${x}") }"#,
        r#"fun take(own text: String): Int { println(text); return 0 }
fun main() { val s = "outer"; val xs = listOf(0); val x = 1.checkedDiv(0) ?: xs.getOrNull(take(s)) ?: 7; println("${x}") }"#,
        r#"fun fresh(inout n: Int): List<Int> { n = n + 1; return listOf(n) }
fun main() { var n = 0; val x = 1.checkedDiv(0) ?: fresh(&n).getOrNull(0) ?: 7; println("${x}") }"#,
        r#"fun fresh(): List<Int> = listOf(9)
fun main() { val x = 1.checkedDiv(0) ?: fresh().getOrNull(0) ?: 7; println("${x}") }"#,
    ]);
}

#[test]
fn nested_scalar_elvis_allows_parameters_along_the_expression_body_fallback_chain() {
    assert_both_native_entries(
        r#"
fun pair(a: Int?, b: Int?, c: Int?): Int = ((a) ?: (((b) ?: c ?: 7)))
fun main() {
    println("${pair(0, 1, 2)} ${pair(null, 0, 1)}")
    println("${pair(null, null, 3)} ${pair(null, null, null)}")
}
"#,
        b"0 0\n3 7\n",
    );
}

#[test]
fn copyable_member_elvis_keeps_mutating_and_moving_fallbacks_outside_scalar_reads() {
    assert_unsupported_elvis(&[
        r#"fun miss(inout n: Int): Int { n = n + 1; return n }
fun main() { var n = 3; val x = 1.checkedDiv(0) ?: miss(&n); println("${x}") }"#,
        r#"fun miss(own text: String): Int { println(text); return 7 }
fun main() { val label = "outer"; val items = listOf(0); println("${items.getOrNull(1) ?: miss(label)}") }"#,
    ]);
}

#[test]
fn nested_scalar_elvis_accepts_the_original_block_return() {
    assert_both_native_entries(
        r#"fun blockPair(a: Int?, b: Int?): Int { return a ?: b ?: 7 }
fun main() { println("${blockPair(null, 2)}") }"#,
        b"2\n",
    );
}

#[test]
fn nested_scalar_elvis_block_return_cleans_up_after_the_selected_fallback() {
    assert_both_native_entries(
        r#"
class Guard(val n: Int) { deinit() { println("drop ${this.n}") } }
fun observe(n: Int): Int { println("divide"); return n }
fun fallback(): Int { println("fallback"); return 7 }
fun chain(a: Int?, own b: Int?, n: Int, d: Int): Int {
    val guard = Guard(n)
    return ((a) ?: ((b) ?: (observe(n).checkedDiv(d) ?: fallback())))
}
fun main() {
    println("${chain(0, 1, 2, 0)}")
    println("${chain(null, 0, 4, 0)}")
    println("${chain(null, null, 8, 2)}")
    println("${chain(null, null, 9, 0)}")
}
"#,
        b"drop 2\n0\ndrop 4\n0\ndivide\ndrop 8\n4\ndivide\nfallback\ndrop 9\n7\n",
    );
}

#[test]
fn nested_scalar_elvis_block_return_matches_the_boolean_expression_body() {
    assert_both_native_entries(
        r#"
fun expr(a: Boolean?, b: Boolean?): Boolean = a ?: b ?: true
fun choose(borrow a: Boolean?, own b: Boolean?): Boolean { return a ?: b ?: true }
fun main() {
    println("${expr(false, true)} ${choose(false, true)}")
    println("${expr(null, false)} ${choose(null, false)}")
    println("${expr(null, null)} ${choose(null, null)}")
}
"#,
        b"false false\nfalse false\ntrue true\n",
    );
}

#[test]
fn nested_scalar_elvis_preserves_parameter_positions_and_rejects_unproven_effects() {
    assert_unsupported_elvis(&[
        r#"fun id(n: Int): Int = n
fun wrapped(a: Int?, b: Int?): Int { return id(a ?: b ?: 7) }
fun main() { println("${wrapped(null, 2)}") }"#,
        r#"fun local(a: Int?, b: Int?): Int { val x = a ?: b ?: 7; return x }
fun main() { println("${local(null, 2)}") }"#,
        r#"fun branch(a: Int?, b: Int?, flag: Boolean): Int { if (flag) return a ?: b ?: 7; return 0 }
fun main() { println("${branch(null, 2, true)}") }"#,
        r#"fun sum(a: Int?, b: Int?): Int = 1 + (a ?: b ?: 7)
fun main() { println("${sum(null, 2)}") }"#,
        r#"fun bump(inout n: Int): Int { n = n + 1; return n }
fun main() { var n = 3; val x = 1.checkedDiv(0) ?: (bump(&n).checkedPlus(1) ?: 7); println("${x}") }"#,
        r#"fun take(own text: String): Int { println(text); return 7 }
fun main() { val label = "outer"; val x = 1.checkedDiv(0) ?: (1.checkedPlus(take(label)) ?: 7); println("${x}") }"#,
        r#"class Boxed(val n: Int)
fun some(boxed: Boxed): Int? = boxed.n
fun main() { val box = Boxed(3); val x = 1.checkedDiv(0) ?: (some(box) ?: 7); println("${x}") }"#,
        r#"fun early(n: Int): Int { return n.checkedDiv(0) ?: (n.checkedDiv(1) ?: return 7) }
fun main() { println("${early(0)}") }"#,
    ]);
}

fn assert_unsupported_elvis(programs: &[&str]) {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    for program in programs {
        fs::write(&source, program).unwrap();
        let output = run([OsStr::new("run"), source.as_os_str()]);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{program}: {output:?}");
        assert!(stderr.contains("UnsupportedNode"), "{program}: {output:?}");
        assert!(!stderr.contains("InvalidModel"), "{program}: {output:?}");
    }
}

#[test]
fn copyable_integer_elvis_keeps_an_operand_return_before_the_fallback() {
    assert_both_native_entries(
        r#"
fun observed(n: Int): Int { println("operand ${n}"); return n }
fun early(i: Int): Int { return observed(i).checkedPlus(return 4) ?: observed(3) }
fun main() { println("${early(1)}") }
"#,
        b"operand 1\n4\n",
    );
}

#[test]
fn copyable_get_or_null_elvis_keeps_the_index_return_and_skips_fallback() {
    assert_both_native_entries(
        r#"
fun receiver(): List<Int> {
    println("receiver")
    return listOf(7)
}
fun fallback(): Int {
    println("unexpected fallback")
    return 9
}
fun early(): Int {
    return receiver().getOrNull(return 42) ?: fallback()
}
fun main(): Unit { println(early().toString()) }
"#,
        b"receiver\n42\n",
    );
}

#[test]
fn implicit_unit_storage_preserves_presence_and_evaluates_the_source_once() {
    assert_both_native_entries(
        r#"
fun effect(label: String): Unit { println(label) }
fun implicit(): Unit? = effect("expression return")
fun explicit(): Unit? { return effect("explicit return") }
fun absentBody(): Unit? = null
fun absentReturn(): Unit? { return (null) }
fun plainUnit(stop: Boolean): Unit {
    if (stop) { return }
    println("plain Unit")
}

fun main(): Unit {
    val unit: Unit = effect("named")
    val present: Unit? = unit
    if (present == null) { error("named Unit is absent") }
    if (implicit() == null) { error("expression return is absent") }
    if (explicit() == null) { error("explicit return is absent") }
    val absent: Unit? = null
    if (absent != null || absentBody() != null || absentReturn() != null) { error("null is present") }
    plainUnit(true)
    plainUnit(false)
}
"#,
        b"named\nexpression return\nexplicit return\nplain Unit\n",
    );
}

/// SPEC-0920：具名 owned `String?` 局部（含 `var`）在顶层 `val` 初始化与 `return` 值位置接
/// String 回退；回退只在缺值时求值，左侧在 Elvis 之前仍可读取。
#[test]
fn owned_nullable_string_local_joins_a_string_fallback() {
    assert_both_native_entries(
        r#"
fun pick(present: Boolean): String? {
    if (present) { return "value" }
    return null
}
fun fallback(): String {
    println("fallback")
    return "lit"
}
fun show(present: Boolean): String {
    val result = pick(present)
    return result ?: "missing"
}
fun main(): Unit {
    val absent = pick(false)
    val first = absent ?: fallback()
    println(first)
    var present = pick(true)
    println("${present == null}")
    val second = present ?: fallback()
    println(second)
    println(show(false))
    println(show(true))
}
"#,
        b"fallback\nlit\nfalse\nvalue\nmissing\nvalue\n",
    );
}

/// SPEC-0920：唯一 owned 形参与非 Unit 返回位置；普通 class 负载在两条边各交付一个 owner。
#[test]
fn owned_nullable_parameter_and_class_local_join_their_fallbacks() {
    assert_both_native_entries(
        r#"
class Token(val label: String)
fun pick(present: Boolean): Token? {
    if (present) { return Token("present") }
    return null
}
fun describe(own value: String?): String {
    return value ?: "missing"
}
fun show(present: Boolean): Unit {
    val found = pick(present)
    val token = found ?: Token("fallback")
    println(token.label)
}
fun main(): Unit {
    println(describe(null))
    println(describe("given"))
    show(false)
    show(true)
}
"#,
        b"missing\ngiven\nfallback\npresent\n",
    );
}

/// SPEC-0920 复审：前面判空早退留下的另一局部的收窄视图在 Elvis 期间保持活动；Elvis 两条边都不
/// 触碰该视图，之后仍可读取被收窄的局部。
#[test]
fn owned_nullable_elvis_keeps_an_unrelated_narrowed_view_alive() {
    assert_both_native_entries(
        r#"
fun pick(present: Boolean): String? {
    if (present) { return "val" + "ue" }
    return null
}
fun go(present: Boolean): Unit {
    val kept = pick(present)
    if (kept == null) { return }
    val other = pick(false)
    val chosen = other ?: "fb"
    println(kept)
    println(chosen)
}
fun main(): Unit {
    go(true)
    go(false)
}
"#,
        b"value\nfb\n",
    );
}

/// SPEC-0921：调用临时值作 Copyable Elvis 左侧。左侧调用只求值一次，fallback 只在
/// 缺值时求值；0 与 false 等合法载荷不得被当作缺值。
#[test]
fn copyable_call_temporary_elvis_evaluates_the_call_once() {
    assert_both_native_entries(
        r#"
fun pick(flag: Boolean, value: Int): Int? {
    println("pick")
    if (flag) {
        return value
    }
    return null
}
fun fallback(): Int {
    println("fallback")
    return 7
}
fun flagOf(present: Boolean): Boolean? {
    if (present) {
        return false
    }
    return null
}
fun choose(flag: Boolean): Int = pick(flag, 0) ?: fallback()
fun main(): Unit {
    val a = pick(true, 5) ?: -1
    println("a=${a}")
    val b = (pick(false, 5)) ?: -1
    println("b=${b}")
    println("c=${choose(true)}")
    println("d=${choose(false)}")
    val e = flagOf(true) ?: true
    println("e=${e}")
}
"#,
        b"pick\na=5\npick\nb=-1\npick\nc=0\npick\nfallback\nd=7\ne=false\n",
    );
}

/// SPEC-0921：owned 可空调用临时值（String 或普通类）作 Elvis 左侧。左侧调用只求值
/// 一次；缺值边先退役空包装再求 fallback，有值边把载荷交给结果，fallback 不被求值。
#[test]
fn owned_call_temporary_elvis_joins_string_and_class_fallbacks() {
    assert_both_native_entries(
        r#"
class Tag(val name: String)
fun make(flag: Boolean, n: Int): Tag? {
    println("make")
    if (flag) {
        return Tag("got" + "${n}")
    }
    return null
}
fun fallback(): Tag {
    println("fallback")
    return Tag("lit")
}
fun text(flag: Boolean): String? {
    println("text")
    if (flag) {
        return "t" + "ext"
    }
    return null
}
fun choose(flag: Boolean): Tag {
    return make(flag, 2) ?: fallback()
}
fun label(flag: Boolean): String = (text(flag)) ?: "dflt"
fun main(): Unit {
    val a = make(true, 1) ?: fallback()
    println(a.name)
    val b = make(false, 1) ?: Tag("inline")
    println(b.name)
    println(choose(false).name)
    println(choose(true).name)
    println(label(true))
    println(label(false))
}
"#,
        b"make\ngot1\nmake\ninline\nmake\nfallback\nlit\nmake\ngot2\ntext\ntext\ntext\ndflt\n",
    );
}

/// SPEC-0921 复审 / SPEC-0964：前端把未选定的调用临时值 Elvis 回退按读取规划，回退本身是
/// MoveOnly place（移动局部或 own 形参）时会交付一个前端仍持有的 owner，准入必须拒绝为
/// UnsupportedNode。回退中借用或读字段的形状由 SPEC-0964 放开（见 `elvis_value_delivery`）。
#[test]
fn owned_call_temporary_elvis_rejects_fallbacks_moving_move_only_places() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    let prelude = r#"
class Tag(val name: String)
fun s(flag: Boolean): String? {
    if (flag) { return "v" + "al" }
    return null
}
fun nameOf(tag: Tag): String = "n"
"#;
    for (index, tail) in [
        "fun g(flag: Boolean): String {\n    val loc = \"lo\" + \"c\"\n    val a = s(flag) ?: loc\n    return a\n}",
        "fun h(own p: String, flag: Boolean): String = s(flag) ?: p\nfun g(flag: Boolean): String = h(\"p\" + \"q\", flag)",
    ]
    .into_iter()
    .enumerate()
    {
        fs::write(
            &source,
            format!("{prelude}{tail}\nfun main(): Unit {{ println(g(false)) }}\n"),
        )
        .unwrap();
        let output = directory.join(&format!("case{index}"));
        let built = run([
            OsStr::new("build"),
            source.as_os_str(),
            OsStr::new("-o"),
            output.as_os_str(),
        ]);
        let stderr = String::from_utf8_lossy(&built.stderr);
        assert_eq!(built.status.code(), Some(2), "{index}: {built:?}");
        assert!(stderr.contains("UnsupportedNode"), "{index}: {built:?}");
        assert!(!stderr.contains("InvalidModel"), "{index}: {built:?}");
    }
}

/// SPEC-0922：owned Elvis 汇合可写在语句位置 `if`/`else if`/`else`、无 subject 的 `when`
/// 分支与嵌套 `block { }` 里；分支内条件移动的 own 形参在未走该分支时仍按原路径析构。
#[test]
fn nested_owned_elvis_joins_inside_branches_and_blocks() {
    assert_both_native_entries(
        r#"
class Tag(val name: String)
fun text(flag: Boolean): String? {
    if (flag) {
        return "t" + "ext"
    }
    return null
}
fun tag(flag: Boolean): Tag? {
    if (flag) {
        return Tag("ta" + "g")
    }
    return null
}
fun branch(n: Int) {
    if (n == 0) {
        val s = text(true) ?: "zero"
        println(s)
    } else if (n == 1) {
        val s = text(false) ?: "one"
        println(s)
    } else {
        val t = tag(false) ?: Tag("other")
        println(t.name)
    }
}
fun moved(own o: String?, flag: Boolean) {
    if (flag) {
        val s = o ?: "absent"
        println(s)
    }
    println("after")
}
fun choose(n: Int) {
    when {
        n > 0 -> {
            val t = tag(true) ?: Tag("w")
            println(t.name)
        }
        else -> {
            block {
                val s = text(false) ?: "blk"
                println(s)
            }
        }
    }
}
fun kept(own o: String?, flag: Boolean): String {
    val p = "k" + "k"
    if (flag) {
        return o ?: "x"
    }
    println(p)
    return "tail"
}
fun early(flag: Boolean): String {
    if (flag) {
        return text(false) ?: "early"
    }
    return "late"
}
fun main(): Unit {
    branch(0)
    branch(1)
    branch(2)
    moved("pre" + "sent", true)
    moved(null, true)
    moved("kept" + "!", false)
    choose(1)
    choose(0)
    println(early(true))
    println(early(false))
    println(kept("a" + "b", true))
    println(kept(null, true))
    println(kept("q" + "r", false))
}
"#,
        b"text\none\nother\npresent\nafter\nabsent\nafter\nafter\ntag\nblk\nearly\nlate\nab\nx\nkk\ntail\n",
    );
}

/// SPEC-0922：带 subject 的 `when`、作为取值的 `if` 与 lambda 体仍不在准入位置；这些位置的
/// 入口状态可能带待定借用，必须退化为 UnsupportedNode 而非 InvalidModel。循环体与“分支内
/// return Elvis、外层窄化局部在别的路径仍被使用”两种形状由 SPEC-0964 放开。
#[test]
fn nested_owned_elvis_rejects_subject_when_value_if_and_lambda() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    let prelude = r#"
fun s(flag: Boolean): String? {
    if (flag) { return "v" + "al" }
    return null
}
fun run(body: () -> Unit) { body() }
"#;
    for (index, tail) in [
        "fun g(flag: Boolean): String {\n    val n = 1\n    when (n) {\n        1 -> {\n            val a = s(flag) ?: \"x\"\n            println(a)\n        }\n        else -> println(\"e\")\n    }\n    return \"r\"\n}",
        "fun g(flag: Boolean): String {\n    val x = if (flag) {\n        val a = s(flag) ?: \"x\"\n        println(a)\n        1\n    } else {\n        0\n    }\n    return \"${x}\"\n}",
        "fun g(flag: Boolean): String {\n    run {\n        if (flag) {\n            val a = s(flag) ?: \"x\"\n            println(a)\n        }\n        println(\"t\")\n    }\n    return \"r\"\n}",
    ]
    .into_iter()
    .enumerate()
    {
        fs::write(
            &source,
            format!("{prelude}{tail}\nfun main(): Unit {{ println(g(false)) }}\n"),
        )
        .unwrap();
        let output = directory.join(&format!("case{index}"));
        let built = run([
            OsStr::new("build"),
            source.as_os_str(),
            OsStr::new("-o"),
            output.as_os_str(),
        ]);
        let stderr = String::from_utf8_lossy(&built.stderr);
        assert_eq!(built.status.code(), Some(2), "{index}: {built:?}");
        assert!(stderr.contains("UnsupportedNode"), "{index}: {built:?}");
        assert!(!stderr.contains("InvalidModel"), "{index}: {built:?}");
    }
}

/// SPEC-1143：Copyable 可空整数参数 Elvis 右侧支持带符号整数字面量回退（如 `a ?: -1`）。
#[test]
fn nullable_integer_parameter_elvis_accepts_signed_integer_literal_fallbacks() {
    assert_both_native_entries(
        r#"
fun fallbackByte(a: Byte?): Byte = a ?: -1
fun fallbackShort(a: Short?): Short = a ?: -2
fun fallbackInt(a: Int?): Int = a ?: -3
fun fallbackLong(a: Long?): Long = a ?: -4
fun fallbackBlock(a: Short?): Short {
    return a ?: -5
}
fun main(): Unit {
    println("${fallbackByte(null)} ${fallbackByte(3.toByte())}")
    println("${fallbackShort(null)} ${fallbackShort(4.toShort())}")
    println("${fallbackInt(null)} ${fallbackInt(5)}")
    println("${fallbackLong(null)} ${fallbackLong(6L)}")
    println("${fallbackBlock(null)} ${fallbackBlock(7.toShort())}")
}
"#,
        b"-1 3\n-2 4\n-3 5\n-4 6\n-5 7\n",
    );
}

#[test]
fn initialized_local_nullable_scalars_accept_signed_literal_fallbacks() {
    super::assert_both_native_entries(
        r#"fun main() {
    val lAbsent: Long? = null
    val lZero: Long? = 0L
    val dAbsent: Double? = null
    val dPresent: Double? = 1.25
    val fAbsent: Float? = null
    val fPresent: Float? = 2.5f
    val iAbsent: Int? = null
    val iPresent: Int? = 7
    println("${iAbsent ?: -3},${iPresent ?: -3},${lAbsent ?: -5L},${lZero ?: -5L}")
    println("${dAbsent ?: -2.5},${dPresent ?: -2.5},${fAbsent ?: -1.5f},${fPresent ?: -1.5f}")
}
"#,
        b"-3,7,-5,0\n-2.5,1.25,-1.5,2.5\n",
    );
}

#[test]
fn nullable_scalar_parameter_elvis_accepts_signed_literal_fallbacks() {
    super::assert_both_native_entries(
        r#"fun intOr(a: Int?): Int = a ?: -9
fun longOr(a: Long?): Long = a ?: -12L
fun doubleOr(a: Double?): Double = a ?: -3.5
fun floatOr(a: Float?): Float = a ?: -1.25f
fun main() {
    println("${intOr(null)},${intOr(4)},${longOr(null)},${longOr(8L)}")
    println("${doubleOr(null)},${doubleOr(0.5)},${floatOr(null)},${floatOr(2.0f)}")
}
"#,
        b"-9,4,-12,8\n-3.5,0.5,-1.25,2.0\n",
    );
}
