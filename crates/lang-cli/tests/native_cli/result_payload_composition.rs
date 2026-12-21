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

#[test]
fn canonical_result_does_not_use_generic_enum_success_admission() {
    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).unwrap();
    let source = directory.join("src/main.ko");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"nested-result-boundary\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();

    for nested in ["Result<Int?, Int>", "Result<Result<Int, Int>, Int>"] {
        fs::write(
            &source,
            format!(
                "fun forward(input: Result<{nested}, Int>): Result<{nested}, Int> {{ return Ok(input?) }}"
            ),
        )
        .unwrap();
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
            assert_eq!(output.status.code(), Some(1), "{nested}: {output:?}");
            assert!(output.stdout.is_empty(), "{nested}: {output:?}");
            let diagnostic: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
            assert_eq!(diagnostic["code"], "L0165", "{nested}: {diagnostic}");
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
