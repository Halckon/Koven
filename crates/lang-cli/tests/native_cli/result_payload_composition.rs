//! Composes Result propagation with nested carriers and concrete enum payloads.

use super::{TestDirectory, assert_both_native_entries, run};
use std::{ffi::OsStr, fs};

#[test]
fn nested_result_propagation_keeps_inner_success_and_each_original_error() {
    assert_both_native_entries(
        r#"class Guard(val label: String, val continued: String) { deinit() { println(this.label) } }

fun input(state: Int): Result<Result<Int, String>, String> {
    println("input")
    if (state == 0) { return Result.Ok<Result<Int, String>, String>(Result.Ok<Int, String>(42)) }
    if (state == 1) { return Result.Ok<Result<Int, String>, String>(Result.Err<Int, String>("inner-${state}")) }
    return Result.Err<Result<Int, String>, String>("outer-${state}")
}

fun show(own result: Result<Long, String>): Unit {
    when (result) {
        is Ok -> if (result.success == 42L) { println("value kept") } else { error("wrong value") }
        is Err -> println(result.error)
    }
}

fun forward(state: Int): Result<Long, String> {
    val guard = Guard("drop", "continued")
    val value = input(state)??
    println(guard.continued)
    return Ok(value.toLong())
}
fun main(): Unit {
    show(forward(0))
    show(forward(1))
    show(forward(2))
}
"#,
        b"input\ncontinued\ndrop\nvalue kept\ninput\ndrop\ninner-1\ninput\ndrop\nouter-2\n",
    );
}

#[test]
fn concrete_copyable_generic_enum_result_preserves_instances_and_error() {
    assert_both_native_entries(
        r#"enum class Reading<T> { Found(value: T), Fixed(fixed: Long), Missing }
class Guard(val cleanup: String, val continued: String) {
    deinit() { println(this.cleanup) }
}

fun sampleInt(kind: Int, n: Int): Result<Reading<Int>, Int> {
    println("source int ${kind}")
    if (kind == 0) { return Err(n) }
    if (kind == 1) { return Result.Ok<Reading<Int>, Int>(Reading.Found(n)) }
    if (kind == 2) { return Result.Ok<Reading<Int>, Int>(Reading.Fixed(4294967297L)) }
    return Result.Ok<Reading<Int>, Int>(Reading.Missing)
}

fun same(incoming: Result<Reading<Int>, Int>): Result<Reading<Int>, Int> {
    val reading = incoming?
    println("continued int")
    return Ok(reading)
}

fun reportInt(result: Result<Reading<Int>, Int>) {
    when (result) {
        is Err -> println("int error ${result.error}")
        is Ok -> inspectInt(result.success)
    }
}

fun inspectInt(reading: Reading<Int>) {
    when (reading) {
        is Reading.Found -> println("found ${reading.value}")
        is Reading.Fixed -> println("fixed ${reading.fixed}")
        is Reading.Missing -> println("missing")
    }
}

fun sampleLong(ok: Boolean, n: Long): Result<Reading<Long>, String> {
    println("source long")
    if (ok) { return Result.Ok<Reading<Long>, String>(Reading.Found(n)) }
    return Err("original-${n}")
}

fun cross(own incoming: Result<Reading<Long>, String>): Result<Long, String> {
    val guard = Guard("drop long", "continued long")
    val reading = incoming?
    println(guard.continued)
    return Ok(inspectLong(reading))
}

fun inspectLong(reading: Reading<Long>): Long = when (reading) {
    is Reading.Found -> reading.value
    is Reading.Fixed -> reading.fixed
    is Reading.Missing -> 0L
}

fun reportLong(own result: Result<Long, String>) {
    when (result) {
        is Ok -> println("long ${result.success}")
        is Err -> println(result.error)
    }
}

fun main() {
    val found = sampleInt(1, 41)
    reportInt(same(found))
    reportInt(found)
    reportInt(same(sampleInt(2, 0)))
    reportInt(same(sampleInt(3, 0)))
    reportInt(same(sampleInt(0, 73)))
    reportLong(cross(sampleLong(true, 4294967298L)))
    reportLong(cross(sampleLong(false, 4294967299L)))
}
"#,
        b"source int 1\ncontinued int\nfound 41\nfound 41\nsource int 2\ncontinued int\nfixed 4294967297\nsource int 3\ncontinued int\nmissing\nsource int 0\nint error 73\nsource long\ncontinued long\ndrop long\nlong 4294967298\nsource long\ndrop long\noriginal-4294967299\n",
    );
}

/// 视图只能借用，不能作为 `Result` 的载荷；函数值载荷见 `result_function_payload`。
#[test]
fn result_still_rejects_view_payloads() {
    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).unwrap();
    let source = directory.join("src/main.ko");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"nested-result-boundary\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();

    for (program, expected) in [
        (
            "fun forward(own input: Result<View<Int>, Int>): Result<Int, Int> { return Ok(input?.size) }",
            &["L0163"][..],
        ),
        (
            "fun head(xs: List<Int>): Result<View<Int>, Int> { return Ok(xs[0..<1]) }",
            &["L0162", "L0163"][..],
        ),
    ] {
        fs::write(&source, program).unwrap();
        let single = run([
            OsStr::new("--message-format=json"),
            OsStr::new("check"),
            source.as_os_str(),
        ]);
        let project = run([
            OsStr::new("--message-format=json"),
            OsStr::new("check"),
            OsStr::new("--project"),
            manifest.as_os_str(),
        ]);
        for output in [single, project] {
            assert_eq!(output.status.code(), Some(1), "{program}: {output:?}");
            assert!(output.stdout.is_empty(), "{program}: {output:?}");
            let codes = String::from_utf8(output.stderr)
                .unwrap()
                .lines()
                .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
                .map(|diagnostic| diagnostic["code"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>();
            for code in expected {
                assert!(
                    codes.iter().any(|found| found == code),
                    "{program}: {codes:?}"
                );
            }
        }
    }
}

const OWNED_VALUE_CLASS_RESULT: &str = r#"
class Failure(val marker: String) { deinit() { println(this.marker) } }
class Guard(val marker: String) { deinit() { println(this.marker) } }
value class Lease(private val guard: Guard) {
    own fun finish(): Result<Unit, Failure> { return Ok(println("finish")) }
}
fun acquire(fail: Boolean): Result<Lease, Failure> {
    println("acquire")
    if (fail) { return Err(Failure("original error released")) }
    return Ok(Lease(Guard("lease released")))
}
fun work(fail: Boolean): Result<Unit, Failure> {
    val cleanup = Guard("work cleanup")
    val carrier = acquire(fail)
    val lease = carrier?
    return lease.finish()
}
fun main(): Unit {
    val ok = work(false)
    println("after success")
    val err = work(true)
    println("after error")
}
"#;

#[test]
fn owned_result_value_class_success_moves_both_payloads_once() {
    assert_both_native_entries(
        OWNED_VALUE_CLASS_RESULT,
        b"acquire\nfinish\nlease released\nwork cleanup\nafter success\nacquire\nwork cleanup\nafter error\noriginal error released\n",
    );
}

#[test]
fn owned_result_value_class_success_does_not_leave_a_second_owner() {
    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).unwrap();
    let source = directory.join("src/main.ko");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"result-value-move\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();

    for replacement in [
        "val duplicate = carrier?; return lease.finish()",
        "val first = lease.finish(); return lease.finish()",
    ] {
        let fixture = OWNED_VALUE_CLASS_RESULT.replace("return lease.finish()", replacement);
        fs::write(&source, fixture).unwrap();
        for checked in [
            run([
                OsStr::new("--message-format=json"),
                OsStr::new("check"),
                source.as_os_str(),
            ]),
            run([
                OsStr::new("--message-format=json"),
                OsStr::new("check"),
                OsStr::new("--project"),
                manifest.as_os_str(),
            ]),
        ] {
            assert_eq!(checked.status.code(), Some(1), "{checked:?}");
            assert!(checked.stdout.is_empty(), "{checked:?}");
            let stderr = String::from_utf8(checked.stderr).unwrap();
            let reports: Vec<serde_json::Value> = stderr
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
            assert!(
                !reports.is_empty() && reports.iter().all(|row| row["code"] == "L0131"),
                "{stderr}"
            );
        }
    }
}

#[test]
fn result_with_nullable_copyable_value_class_and_enum_ok_runs_on_both_entries() {
    super::assert_both_native_entries(
        r#"value class Score(val v: Int)
enum class Color { Red, Green, Blue }

fun getScore(k: Int): Result<Score?, Int> = when (k) {
    0 -> Ok(null)
    1 -> Ok(Score(1))
    else -> Ok(Score(4))
}

fun getColor(k: Int): Result<Color?, Int> = when (k) {
    0 -> Ok(null)
    1 -> Ok(Color.Red)
    else -> Err(9)
}

fun describeScore(r: Result<Score?, Int>): Int = when (r) {
    is Ok -> when (r.success) {
        null -> -1
        Score(1) -> 10
        else -> 20
    }
    is Err -> -9
}

fun describeColor(r: Result<Color?, Int>): Int = when (r) {
    is Ok -> when (r.success) {
        null -> 0
        Color.Red, Color.Green -> 1
        Color.Blue -> 2
    }
    is Err -> -9
}

fun main() {
    println("${describeScore(getScore(0))},${describeScore(getScore(1))},${describeScore(getScore(2))}")
    println("${describeColor(getColor(0))},${describeColor(getColor(1))},${describeColor(getColor(2))}")
}
"#,
        b"-1,10,20\n0,1,-9\n",
    );
}

#[test]
fn copyable_elvis_right_propagates_result_and_short_circuits_when_present() {
    super::assert_both_native_entries(
        r#"fun fetch(flag: Boolean): Result<Int, String> {
    println("fetch")
    if (flag) return Ok(5)
    return Err("boom")
}

fun resolve(a: Int?, flag: Boolean): Result<Int, String> {
    val opt: Int? = a
    val x = opt ?: fetch(flag)?
    return Ok(x + 1)
}

fun main() {
    val r0 = resolve(10, false)
    when (r0) { is Ok -> println("ok:${r0.success}"); is Err -> println(r0.error) }
    val r1 = resolve(null, true)
    when (r1) { is Ok -> println("ok:${r1.success}"); is Err -> println(r1.error) }
    val r2 = resolve(null, false)
    when (r2) { is Ok -> println("ok:${r2.success}"); is Err -> println(r2.error) }
}
"#,
        b"ok:11\nfetch\nok:6\nfetch\nboom\n",
    );
}

#[test]
fn result_copyable_scalar_and_unit_with_value_class_error_run_on_both_entries() {
    super::assert_both_native_entries(
        r#"value class ErrInfo(val code: Int, val sub: Int)

fun getDouble(flag: Boolean): Result<Double, ErrInfo> = if (flag) Ok(1.5) else Err(ErrInfo(7, 3))
fun getBool(flag: Boolean): Result<Boolean, ErrInfo> = if (flag) Ok(true) else Err(ErrInfo(9, 1))
fun getLong(flag: Boolean): Result<Long, ErrInfo> = if (flag) Ok(42L) else Err(ErrInfo(5, 2))
fun noop() {}
fun getUnit(flag: Boolean): Result<Unit, ErrInfo> = if (flag) Ok(noop()) else Err(ErrInfo(3, 4))

fun main() {
    val d = getDouble(false)
    when (d) { is Ok -> println("d:${d.success}"); is Err -> { val e = d.error; println("d:${e.code}:${e.sub}") } }
    val b = getBool(false)
    when (b) { is Ok -> println("b:${b.success}"); is Err -> { val e = b.error; println("b:${e.code}:${e.sub}") } }
    val l = getLong(true)
    when (l) { is Ok -> println("l:${l.success}"); is Err -> { val e = l.error; println("l:${e.code}:${e.sub}") } }
    val u = getUnit(false)
    when (u) { is Ok -> println("u:ok"); is Err -> { val e = u.error; println("u:${e.code}:${e.sub}") } }
}
"#,
        b"d:7:3\nb:9:1\nl:42\nu:3:4\n",
    );
}

#[test]
fn result_string_with_copyable_value_class_error_propagates_on_both_entries() {
    super::assert_both_native_entries(
        r#"value class ErrInfo(val code: Int, val sub: Int)

fun fetchText(flag: Boolean): Result<String, ErrInfo> =
    if (flag) Ok("hi") else Err(ErrInfo(4, 2))

fun wrapText(flag: Boolean): Result<String, ErrInfo> {
    val s = fetchText(flag)?
    return Ok("${s}!")
}

fun main() {
    val a = wrapText(true)
    when (a) { is Ok -> println(a.success); is Err -> println("${a.error.code}:${a.error.sub}") }
    val b = wrapText(false)
    when (b) { is Ok -> println(b.success); is Err -> println("${b.error.code}:${b.error.sub}") }
}
"#,
        b"hi!\n4:2\n",
    );
}

#[test]
fn result_error_value_class_chained_projection_runs_on_both_entries() {
    super::assert_both_native_entries(
        r#"value class ErrInfo(val code: Int, val sub: Int)

fun noop() {}

fun fetchDouble(flag: Boolean): Result<Double, ErrInfo> =
    if (flag) Ok(2.5) else Err(ErrInfo(7, 3))

fun fetchUnit(flag: Boolean): Result<Unit, ErrInfo> =
    if (flag) Ok(noop()) else Err(ErrInfo(5, 9))

fun main() {
    val a = fetchDouble(false)
    when (a) { is Ok -> println("${a.success}"); is Err -> println("${a.error.code}:${a.error.sub}") }
    val b = fetchUnit(false)
    when (b) { is Ok -> println("ok"); is Err -> println("${b.error.code}:${b.error.sub}") }
}
"#,
        b"7:3\n5:9\n",
    );
}

#[test]
fn result_nullable_copyable_nominal_propagates_and_safe_calls_on_both_entries() {
    super::assert_both_native_entries(
        r#"value class Pair(val x: Int, val y: Int)

fun findPair(k: Int): Result<Pair?, Int> =
    if (k > 0) Ok(Pair(k, k + 1)) else if (k == 0) Ok(null) else Err(9)

fun readX(k: Int): Result<Int, Int> {
    val p = findPair(k)?
    return Ok(p?.x ?: -1)
}

fun main() {
    val a = readX(2)
    when (a) { is Ok -> println("${a.success}"); is Err -> println("e:${a.error}") }
    val b = readX(0)
    when (b) { is Ok -> println("${b.success}"); is Err -> println("e:${b.error}") }
    val c = readX(-1)
    when (c) { is Ok -> println("${c.success}"); is Err -> println("e:${c.error}") }
}
"#,
        b"2\n-1\ne:9\n",
    );
}

#[test]
fn result_nullable_scalar_error_propagates_on_both_entries() {
    super::assert_both_native_entries(
        r#"fun fetchInt(code: Int): Result<Int, Int?> =
    if (code > 0) Ok(code) else if (code == 0) Err(null) else Err(code)

fun wrapInt(code: Int): Result<Int, Int?> {
    val x = fetchInt(code)?
    return Ok(x + 10)
}

fun noop() {}

fun fetchUnit(flag: Boolean): Result<Unit, Boolean?> =
    if (flag) Ok(noop()) else Err(null)

fun wrapUnit(flag: Boolean): Result<Unit, Boolean?> {
    fetchUnit(flag)?
    return Ok(noop())
}

fun main() {
    val a = wrapInt(3)
    when (a) { is Ok -> println("${a.success}"); is Err -> println("e:${a.error ?: -1}") }
    val b = wrapInt(0)
    when (b) { is Ok -> println("${b.success}"); is Err -> println("e:${b.error ?: -1}") }
    val c = wrapInt(-5)
    when (c) { is Ok -> println("${c.success}"); is Err -> println("e:${c.error ?: -1}") }
    val u = wrapUnit(false)
    when (u) { is Ok -> println("ok"); is Err -> println("u:${u.error ?: true}") }
}
"#,
        b"13\ne:-1\ne:-5\nu:true\n",
    );
}

#[test]
fn result_nullable_unit_payloads_propagate_on_both_entries() {
    super::assert_both_native_entries(
        r#"fun noop() {}

fun fetchUnitErr(flag: Boolean): Result<Int, Unit?> =
    if (flag) Ok(7) else Err(null)

fun wrapUnitErr(flag: Boolean): Result<Int, Unit?> {
    val n = fetchUnitErr(flag)?
    return Ok(n + 1)
}

fun fetchUnitBool(state: Int): Result<Unit?, Boolean?> {
    val present: Unit? = noop()
    return if (state == 0) Ok(present) else if (state == 1) Ok(null) else Err(null)
}

fun wrapUnitBool(state: Int): Result<Unit?, Boolean?> {
    val u = fetchUnitBool(state)?
    return Ok(u)
}

fun fetchUnitInt(state: Int): Result<Unit?, Int?> {
    val present: Unit? = noop()
    return if (state == 0) Ok(present) else if (state == 1) Ok(null) else Err(9)
}

fun wrapUnitInt(state: Int): Result<Unit?, Int?> {
    val u = fetchUnitInt(state)?
    return Ok(u)
}

fun main() {
    val a = wrapUnitErr(true)
    when (a) { is Ok -> println("${a.success}"); is Err -> println("ue") }
    val b = wrapUnitErr(false)
    when (b) { is Ok -> println("${b.success}"); is Err -> println("ue") }
    val c = wrapUnitBool(0)
    when (c) { is Ok -> println(if (c.success == null) "nb-null" else "nb-ok"); is Err -> println("nb-err") }
    val d = wrapUnitBool(1)
    when (d) { is Ok -> println(if (d.success == null) "nb-null" else "nb-ok"); is Err -> println("nb-err") }
    val e = wrapUnitBool(2)
    when (e) { is Ok -> println("nb-ok"); is Err -> println("nb-err") }
    val f = wrapUnitInt(2)
    when (f) { is Ok -> println("ni-ok"); is Err -> println("ni:${f.error ?: -1}") }
}
"#,
        b"8\nue\nnb-ok\nnb-null\nnb-err\nni:9\n",
    );
}

/// SPEC-1351：已收窄 `Result` 的 Map 载荷读取 `.size` 只借用载荷；原 `Result` 仍是唯一 owner，
/// 在循环提前离开与正常作用域结束时各析构一次。
#[test]
fn map_payload_size_borrows_the_result_owner() {
    assert_both_native_entries(
        r#"class Res(val tag: String) { deinit() { println("drop " + this.tag) } }
enum class Bag { Full(items: MutableMap<Int, Res>), Empty }
fun load(k: Int): Result<MutableMap<Int, Res>, String> {
    if (k == 0) { return Err("missing") }
    var items = mutableMapOf<Int, Res>()
    items.put(1, Res("m${k}"))
    return Ok(items)
}
fun fixed(): Result<Map<String, Int>, String> = Ok(mapOf("a" to 1, "b" to 2))
fun show(own r: Result<MutableMap<Int, Res>, String>): Unit {
    val guard = Res("guard")
    when (r) {
        is Ok -> {
            println("${r.success.size}")
            println("${r.success.size + 1}")
        }
        is Err -> println(r.error)
    }
    println("shown")
}
fun main(): Unit {
    show(load(5))
    show(load(0))
    for (i in 1..<4) {
        val r = load(i)
        when (r) {
            is Ok -> {
                if (r.success.size == i) { continue }
                println("break")
                break
            }
            is Err -> println(r.error)
        }
    }
    val f = fixed()
    when (f) {
        is Ok -> println("${f.success.size}")
        is Err -> println(f.error)
    }
    var items = mutableMapOf<Int, Res>()
    items.put(7, Res("bag"))
    val bag = Bag.Full(items)
    when (bag) {
        is Bag.Full -> println("${bag.items.size}")
        is Bag.Empty -> println("empty")
    }
    println("end")
}
"#,
        b"1\n2\nshown\ndrop guard\ndrop m5\nmissing\nshown\ndrop guard\n\
drop m1\nbreak\ndrop m2\n2\n1\nend\ndrop bag\n",
    );
}

/// 载荷 Map 的键查询尚未接线：必须明确报未实现，不能产生无效 SSA。
#[test]
fn map_payload_queries_are_explicitly_unsupported() {
    let directory = TestDirectory::create();
    for (name, query) in [
        ("contains", r#"println("${r.success.contains("a")}")"#),
        ("infix", r#"println("${"a" in r.success}")"#),
        ("index", r#"println("${r.success["a"] ?: -1}")"#),
        (
            "get",
            r#"{ val v = r.success.get("a"); println("${v ?: -1}") }"#,
        ),
    ] {
        let source = directory.join(&format!("{name}.ko"));
        fs::write(
            &source,
            format!(
                r#"fun load(): Result<Map<String, Int>, String> = Ok(mapOf("a" to 1))
fun main(): Unit {{
    val r = load()
    when (r) {{
        is Ok -> {query}
        is Err -> println(r.error)
    }}
}}
"#
            ),
        )
        .unwrap();
        let executed = run([OsStr::new("run"), source.as_os_str()]);
        assert_eq!(executed.status.code(), Some(2), "{name}: {executed:?}");
        assert!(
            String::from_utf8_lossy(&executed.stderr).contains("UnsupportedNode"),
            "{name}: {executed:?}"
        );
    }
}
