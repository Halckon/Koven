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

/// SPEC-0920 复审：回退读取另一被收窄的可空局部时，只有缺值边会结束其视图，两条边状态不同，
/// 因此不准入；构建必须以 UnsupportedNode 结构化失败，而不是 InvalidModel。去掉 Elvis 的同形程序可构建。
#[test]
fn owned_nullable_elvis_rejects_a_fallback_that_reads_another_narrowed_local() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    let fixture = r#"
fun pick(present: Boolean): String? {
    if (present) { return "val" + "ue" }
    return null
}
fun go(present: Boolean): String {
    val kept = pick(present)
    if (kept == null) { return "early" }
    val other = pick(false)
    return other ?: kept + "!"
}
fun main(): Unit { println(go(true)) }
"#;
    let build = |name: &str| {
        let output = directory.join(name);
        run([
            OsStr::new("build"),
            source.as_os_str(),
            OsStr::new("-o"),
            output.as_os_str(),
        ])
    };
    fs::write(
        &source,
        fixture.replace("other ?: kept + \"!\"", "kept + \"!\""),
    )
    .unwrap();
    let control = build("control");
    assert_eq!(control.status.code(), Some(0), "{control:?}");

    fs::write(&source, fixture).unwrap();
    let built = build("elvis");
    assert_eq!(built.status.code(), Some(2), "{built:?}");
    let stderr = String::from_utf8_lossy(&built.stderr);
    assert!(stderr.contains("UnsupportedNode"), "{built:?}");
    assert!(!stderr.contains("InvalidModel"), "{built:?}");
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

/// SPEC-0921：fallback 读取另一个已窄化的可空局部时，两条边的活动视图不同，准入必须
/// 拒绝并退化为 UnsupportedNode，不得进入 refine 后报 InvalidModel。
#[test]
fn owned_call_temporary_elvis_rejects_a_fallback_that_reads_a_narrowed_local() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    let fixture = r#"
fun pick(present: Boolean): String? {
    if (present) { return "val" + "ue" }
    return null
}
fun go(present: Boolean): String {
    val kept = pick(present)
    if (kept == null) { return "early" }
    return pick(false) ?: kept + "!"
}
fun main(): Unit { println(go(true)) }
"#;
    let build = |name: &str| {
        let output = directory.join(name);
        run([
            OsStr::new("build"),
            source.as_os_str(),
            OsStr::new("-o"),
            output.as_os_str(),
        ])
    };
    fs::write(
        &source,
        fixture.replace("pick(false) ?: kept + \"!\"", "kept + \"!\""),
    )
    .unwrap();
    let control = build("control");
    assert_eq!(control.status.code(), Some(0), "{control:?}");

    fs::write(&source, fixture).unwrap();
    let built = build("elvis");
    assert_eq!(built.status.code(), Some(2), "{built:?}");
    let stderr = String::from_utf8_lossy(&built.stderr);
    assert!(stderr.contains("UnsupportedNode"), "{built:?}");
    assert!(!stderr.contains("InvalidModel"), "{built:?}");
}

/// SPEC-0921 复审：前端不为可正常完成的调用临时值 Elvis 规划分支清理，fallback 中对
/// MoveOnly 绑定的移动、借用或字段读取无法在两条边上对齐，准入必须拒绝为 UnsupportedNode。
#[test]
fn owned_call_temporary_elvis_rejects_fallbacks_touching_move_only_bindings() {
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
        "fun g(flag: Boolean): String {\n    val h = Tag(\"h\" + \"x\")\n    val a = s(flag) ?: h.name + \"!\"\n    return a\n}",
        "fun g(flag: Boolean): String {\n    val h = Tag(\"h\" + \"x\")\n    val a = s(flag) ?: nameOf(h)\n    return a\n}",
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

/// SPEC-0922：循环体、带 subject 的 `when`、作为取值的 `if` 与 lambda 体仍不在准入位置；
/// 这些位置的入口状态可能带循环或待定借用，必须退化为 UnsupportedNode 而非 InvalidModel。
/// 复审：分支内 Elvis 所在路径随后 return、而另一个窄化中的 owned 可空局部在别的路径仍被
/// 使用时，前端把它的析构挂在 Elvis 分支出口，会在一条边上结束其视图，同样必须拒绝。
#[test]
fn nested_owned_elvis_rejects_loops_subject_when_and_value_if() {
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
        "fun g(flag: Boolean): String {\n    var i = 0\n    while (i < 1) {\n        val a = s(flag) ?: \"x\"\n        println(a)\n        i = i + 1\n    }\n    return \"r\"\n}",
        "fun g(flag: Boolean): String {\n    val n = 1\n    when (n) {\n        1 -> {\n            val a = s(flag) ?: \"x\"\n            println(a)\n        }\n        else -> println(\"e\")\n    }\n    return \"r\"\n}",
        "fun g(flag: Boolean): String {\n    val x = if (flag) {\n        val a = s(flag) ?: \"x\"\n        println(a)\n        1\n    } else {\n        0\n    }\n    return \"${x}\"\n}",
        "fun h(own o: String?, c: Boolean, d: Boolean): String {\n    val p: String? = s(c)\n    if (p != null) {\n        if (d) {\n            return o ?: \"x\"\n        }\n    }\n    println(\"mid\")\n    if (p != null) {\n        println(p)\n    }\n    return \"tail\"\n}\nfun g(flag: Boolean): String = h(s(flag), flag, flag)",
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
