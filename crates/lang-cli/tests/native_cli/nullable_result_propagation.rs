//! Inline nullable payloads remain intact across an active Result Ok branch.

use super::assert_both_native_entries;

#[test]
fn nullable_result_propagation_keeps_presence_and_runs_each_cleanup_once() {
    assert_both_native_entries(
        r#"class Guard(val dropped: String, val continued: String) { deinit() { println(this.dropped) } }

fun input(index: Int, fail: Boolean): Result<Int?, String> {
    println("input")
    if (fail) { return Result.Err<Int?, String>("source-${index}") }
    val values = listOf(0)
    return Result.Ok<Int?, String>(values.getOrNull(index))
}

fun same(index: Int, fail: Boolean): Result<Int?, String> {
    val guard = Guard("drop same", "same continued")
    val success = input(index, fail)?
    println(guard.continued)
    return Result.Ok<Int?, String>(success)
}

fun cross(index: Int, fail: Boolean): Result<Long, String> {
    val guard = Guard("drop cross", "cross continued")
    val success = input(index, fail)?
    println(guard.continued)
    if (success == null) { return Ok(42L) }
    error("unexpected present payload")
}

fun showSame(own result: Result<Int?, String>): Unit {
    when (result) {
        is Ok -> {
            val success = result.success
            if (success == null) { println("absent") }
            else if (success == 0) { println("zero") }
            else { error("changed success") }
        }
        is Err -> println(result.error)
    }
}

fun showCross(own result: Result<Long, String>): Unit {
    when (result) {
        is Ok -> if (result.success == 42L) { println("cross ok") } else { error("changed success") }
        is Err -> println(result.error)
    }
}

fun main(): Unit {
    showSame(same(0, false))
    showSame(same(1, false))
    showSame(same(2, true))
    showCross(cross(3, false))
    showCross(cross(4, true))
}
"#,
        b"input\nsame continued\ndrop same\nzero\ninput\nsame continued\ndrop same\nabsent\ninput\ndrop same\nsource-2\ninput\ncross continued\ndrop cross\ncross ok\ninput\ndrop cross\nsource-4\n",
    );
}

#[test]
fn nullable_result_propagation_copies_scalar_bits_from_a_copyable_carrier() {
    assert_both_native_entries(
        r#"fun checked(input: Int): Result<Int?, Int> {
    return Result.Ok<Int?, Int>(input.checkedPlus(1))
}

fun copyChecked(input: Int): Result<Int?, Int> {
    val got = checked(input)?
    return Result.Ok<Int?, Int>(got)
}

fun copyBoolean(input: Boolean?): Result<Boolean?, Int> {
    val got = Result.Ok<Boolean?, Int>(input)?
    return Result.Ok<Boolean?, Int>(got)
}

fun copyChar(input: Char?): Result<Char?, Int> {
    val got = Result.Ok<Char?, Int>(input)?
    return Result.Ok<Char?, Int>(got)
}

fun copyDouble(input: Double?): Result<Double?, Int> {
    val got = Result.Ok<Double?, Int>(input)?
    return Result.Ok<Double?, Int>(got)
}

fun main(): Unit {
    val overflow = copyChecked(2147483647)
    when (overflow) {
        is Ok -> if (overflow.success != null) { error("overflow was present") }
        is Err -> error("overflow became an Err")
    }
    val zero = copyChecked(-1)
    when (zero) {
        is Ok -> if (zero.success != 0) { error("zero was lost") }
        is Err -> error("zero became an Err")
    }
    val falseValue = copyBoolean(false)
    when (falseValue) {
        is Ok -> {
            val payload = falseValue.success
            if (payload != null) {
                if (payload != false) { error("false was lost") }
            } else { error("unexpected null") }
        }
        is Err -> error("false became an Err")
    }
    val character = copyChar('文')
    when (character) {
        is Ok -> {
            val payload = character.success
            if (payload != null) {
                if (payload != '文') { error("character changed") }
            } else { error("unexpected null") }
        }
        is Err -> error("character became an Err")
    }
    val floating = copyDouble(0.5)
    when (floating) {
        is Ok -> if (floating.success != 0.5) { error("floating value changed") }
        is Err -> error("floating value became an Err")
    }
    println("payloads preserved")
}
"#,
        b"payloads preserved\n",
    );
}

#[test]
fn nullable_unit_result_propagation_preserves_three_states_and_cleans_up() {
    assert_both_native_entries(
        r#"class Guard(val dropped: String, val continued: String) { deinit() { println(this.dropped) } }

fun effect(): Unit { println("present source") }

fun produce(mode: Int): Result<Unit?, String> {
    println("produce")
    if (mode == 2) { return Err("original error") }
    if (mode == 0) { return Ok(null) }
    val unit: Unit? = effect()
    return Ok(unit)
}

fun same(mode: Int): Result<Unit?, String> {
    val guard = Guard("drop same", "same continued")
    val payload = produce(mode)?
    println(guard.continued)
    return Ok(payload)
}

fun cross(mode: Int): Result<Int, String> {
    val guard = Guard("drop cross", "cross continued")
    val payload: Unit? = produce(mode)?
    println(guard.continued)
    if (payload == null) { return Ok(10) }
    return Ok(20)
}

fun showSame(own outcome: Result<Unit?, String>): Unit {
    when (outcome) {
        is Ok -> if (outcome.success == null) { println("same absent") } else { println("same present") }
        is Err -> println(outcome.error)
    }
}

fun showCross(own outcome: Result<Int, String>): Unit {
    when (outcome) {
        is Ok -> println("cross ${outcome.success}")
        is Err -> println(outcome.error)
    }
}

fun main(): Unit {
    showSame(same(0))
    showSame(same(1))
    showSame(same(2))
    showCross(cross(0))
    showCross(cross(1))
    showCross(cross(2))
}
"#,
        b"produce\nsame continued\ndrop same\nsame absent\nproduce\npresent source\nsame continued\ndrop same\nsame present\nproduce\ndrop same\noriginal error\nproduce\ncross continued\ndrop cross\ncross 10\nproduce\npresent source\ncross continued\ndrop cross\ncross 20\nproduce\ndrop cross\noriginal error\n",
    );
}

#[test]
fn nullable_string_result_propagation_transfers_each_owned_payload_once() {
    assert_both_native_entries(
        r#"class Guard(val label: String) { deinit() { println(this.label) } }

fun produce(mode: Int, seed: String): Result<String?, String> {
    println("produce")
    if (mode == 2) { return Err(seed + " error") }
    if (mode == 0) { return Ok(null) }
    val text: String? = seed + " present"
    return Ok(text)
}

fun same(mode: Int, seed: String): Result<String?, String> {
    val guard = Guard("drop same")
    val payload: String? = produce(mode, seed)?
    println("same continued")
    return Ok(payload)
}

fun cross(mode: Int, seed: String): Result<Int, String> {
    val guard = Guard("drop cross")
    val payload: String? = produce(mode, seed)?
    if (payload != null) {
        println(payload)
        return Ok(1)
    }
    return Ok(0)
}

fun inspectSame(own outcome: Result<String?, String>): Result<Int, String> {
    val payload: String? = outcome?
    if (payload != null) {
        println(payload)
        return Ok(1)
    }
    return Ok(0)
}

fun showCross(own outcome: Result<Int, String>) {
    when (outcome) {
        is Ok -> println("cross ${outcome.success}")
        is Err -> println(outcome.error)
    }
}

fun main() {
    showCross(inspectSame(same(0, "same")))
    showCross(inspectSame(same(1, "same")))
    showCross(inspectSame(same(2, "same")))
    showCross(cross(0, "cross"))
    showCross(cross(1, "cross"))
    showCross(cross(2, "cross"))
}
"#,
        b"produce\nsame continued\ndrop same\ncross 0\nproduce\nsame continued\ndrop same\nsame present\ncross 1\nproduce\ndrop same\nsame error\nproduce\ndrop cross\ncross 0\nproduce\ncross present\ndrop cross\ncross 1\nproduce\ndrop cross\ncross error\n",
    );
}

#[test]
fn nullable_string_result_propagation_preserves_nominal_owned_errors() {
    assert_both_native_entries(
        r#"class Issue(val message: String) {
    deinit() {
        println("drop issue")
        println(this.message)
    }
}

class Guard(val label: String) { deinit() { println(this.label) } }

fun produce(mode: Int, seed: String): Result<String?, Issue> {
    println("produce")
    if (mode == 2) { return Err(Issue(seed + " failure")) }
    if (mode == 0) { return Ok(null) }
    val text: String? = seed + " value"
    return Ok(text)
}

fun same(mode: Int, seed: String): Result<String?, Issue> {
    val guard = Guard("drop same")
    val payload = produce(mode, seed)?
    println("same continued")
    return Ok(payload)
}

fun cross(own incoming: Result<String?, Issue>): Result<Int, Issue> {
    val guard = Guard("drop cross")
    val payload: String? = incoming?
    if (payload != null) {
        println(payload)
        return Ok(1)
    }
    return Ok(0)
}

fun report(own result: Result<Int, Issue>) {
    when (result) {
        is Ok -> if (result.success == 0) { println("absent") } else { println("present") }
        is Err -> println("failure")
    }
}

fun main() {
    report(cross(same(0, "seed")))
    report(cross(same(1, "seed")))
    report(cross(same(2, "seed")))
}
"#,
        b"produce\nsame continued\ndrop same\ndrop cross\nabsent\nproduce\nsame continued\ndrop same\nseed value\ndrop cross\npresent\nproduce\ndrop same\ndrop cross\nfailure\ndrop issue\nseed failure\n",
    );
}

#[test]
fn nullable_string_result_propagation_rebuilds_copyable_error_carrier() {
    assert_both_native_entries(
        r#"fun produce(mode: Int, seed: String): Result<String?, Int> {
    if (mode == 2) { return Err(23) }
    if (mode == 0) { return Ok(null) }
    val text: String? = seed + " value"
    return Ok(text)
}

fun cross(mode: Int): Result<Int, Int> {
    val payload: String? = produce(mode, "seed")?
    if (payload != null) {
        println(payload)
        return Ok(1)
    }
    return Ok(0)
}

fun main() {
    for (mode in 0..2) {
        val result = cross(mode)
        when (result) {
            is Ok -> println("ok ${result.success}")
            is Err -> println("err ${result.error}")
        }
    }
}
"#,
        b"ok 0\nseed value\nok 1\nerr 23\n",
    );
}

#[test]
fn copyable_nullable_unit_result_propagation_keeps_presence_error_and_source() {
    assert_both_native_entries(
        r#"class Guard(val message: String) { deinit() { println(this.message) } }

fun effect(): Unit { println("source") }

fun produce(mode: Int): Result<Unit?, Int> {
    println("produce")
    if (mode == 2) { return Err(mode * 17 + 39) }
    if (mode == 0) { return Ok(null) }
    val payload: Unit? = effect()
    return Ok(payload)
}

fun same(mode: Int): Result<Unit?, Int> {
    val guard = Guard("drop same")
    val input = produce(mode)
    val payload = input?
    when (input) {
        is Ok -> if (input.success == null) { println("original absent") } else { println("original present") }
        is Err -> error("must return before reading Err")
    }
    return Ok(payload)
}

fun cross(mode: Int): Result<Int, Int> {
    val guard = Guard("drop cross")
    val payload: Unit? = produce(mode)?
    if (payload == null) { return Ok(10) }
    return Ok(20)
}

fun showSame(result: Result<Unit?, Int>) {
    when (result) {
        is Ok -> if (result.success == null) { println("same absent") } else { println("same present") }
        is Err -> println("same error ${result.error}")
    }
}

fun showCross(result: Result<Int, Int>) {
    when (result) {
        is Ok -> println("cross ${result.success}")
        is Err -> println("cross error ${result.error}")
    }
}

fun main() {
    showSame(same(0))
    showSame(same(1))
    showSame(same(2))
    showCross(cross(0))
    showCross(cross(1))
    showCross(cross(2))
}
"#,
        b"produce\noriginal absent\ndrop same\nsame absent\nproduce\nsource\noriginal present\ndrop same\nsame present\nproduce\ndrop same\nsame error 73\nproduce\ndrop cross\ncross 10\nproduce\nsource\ndrop cross\ncross 20\nproduce\ndrop cross\ncross error 73\n",
    );
}

#[test]
fn nullable_unit_result_constructor_materializes_the_bare_unit_before_propagation() {
    assert_both_native_entries(
        r#"fun effect(): Unit { println("source") }
fun produce(ok: Boolean): Result<Unit?, String> {
    if (!ok) { return Err("left failed") }
    val unit = effect()
    return Ok(unit)
}
fun forward(ok: Boolean): Result<Unit?, String> = Ok(produce(ok)?)
fun main() {
    val present = forward(true)
    when (present) {
        is Ok -> if (present.success != null) { println("present") }
        is Err -> error("expected present")
    }
    val absent = forward(false)
    when (absent) {
        is Ok -> error("expected error")
        is Err -> println(absent.error)
    }
}
"#,
        b"source\npresent\nleft failed\n",
    );
}

#[test]
fn owned_result_class_propagation_drops_the_active_payload_and_live_locals_once() {
    assert_both_native_entries(
        r#"class Token(val number: Int, val label: String) {
    deinit() { println(this.label) }
}
fun make(ok: Boolean): Result<Token, String> {
    println("make")
    if (ok) { return Ok(Token(42, "drop token")) }
    return Err("failed")
}
fun forward(ok: Boolean): Result<Int, String> {
    val live = Token(0, "drop live")
    val carrier = make(ok)
    val token = carrier?
    println("continued")
    return Ok(token.number)
}
fun show(own result: Result<Int, String>): Unit {
    when (result) {
        is Ok -> println("ok ${result.success}")
        is Err -> println(result.error)
    }
}
fun main() {
    show(forward(true))
    show(forward(false))
}
"#,
        b"make\ncontinued\ndrop token\ndrop live\nok 42\nmake\ndrop live\nfailed\n",
    );
}

#[test]
fn owned_result_class_propagation_preserves_move_diagnostics() {
    use super::{TestDirectory, run};
    use std::{ffi::OsStr, fs};

    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).unwrap();
    let path = directory.join("src/main.ko");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"result-move\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();
    for (mode, body, diagnostic) in [
        (
            "own",
            "val kept = r?; val again = r?; return Ok(0)",
            "L0131",
        ),
        (
            // SPEC-0935 permits consuming a narrowed owned subject, but not a borrowed one.
            "borrow",
            "when (r) { is Ok -> sink(r.success)\n is Err -> {} }; return Ok(0)",
            "L0133",
        ),
        (
            // Even an owned list lends its elements. `?` would consume the whole carrier.
            "own",
            "for (item in listOf(r)) { val moved = item? }; return Ok(0)",
            "L0133",
        ),
    ] {
        fs::write(
            &path,
            format!(
                r#"class Token(val value: Int)
fun sink(own token: Token): Unit {{}}
fun use({mode} r: Result<Token, String>): Result<Int, String> {{ {body} }}
fun main(): Unit {{}}
"#
            ),
        )
        .unwrap();
        let single = run([
            OsStr::new("--message-format=json"),
            OsStr::new("check"),
            path.as_os_str(),
        ]);
        let project = run([
            OsStr::new("--message-format=json"),
            OsStr::new("check"),
            OsStr::new("--project"),
            manifest.as_os_str(),
        ]);
        for (entry, checked) in [("single", single), ("project", project)] {
            assert_eq!(
                checked.status.code(),
                Some(1),
                "{entry}/{mode}: {checked:?}"
            );
            assert!(checked.stdout.is_empty(), "{checked:?}");
            let stderr = String::from_utf8(checked.stderr).unwrap();
            let reports: Vec<serde_json::Value> = stderr
                .lines()
                .map(|line| serde_json::from_str(line).expect("structured diagnostic"))
                .collect();
            assert!(!reports.is_empty(), "{reports:?}");
            assert!(
                reports.iter().all(|report| report["code"] == diagnostic),
                "expected only {diagnostic}: {reports:?}",
            );
        }
    }
}

#[test]
fn nullable_unit_result_propagation_keeps_nominal_owned_error() {
    assert_both_native_entries(
        r#"class LocalIssue(val detail: String) {
    deinit() {
        println("drop issue")
        println(this.detail)
    }
}
class Guard(val text: String) { deinit() { println(this.text) } }

fun effect(): Unit { println("source") }

fun source(mode: Int, label: String): Result<Unit?, LocalIssue> {
    println("produce")
    if (mode == 2) { return Err(LocalIssue(label + " error")) }
    if (mode == 0) { return Ok(null) }
    val present: Unit? = effect()
    return Ok(present)
}

fun same(mode: Int): Result<Unit?, LocalIssue> {
    val guard = Guard("drop same")
    val payload = source(mode, "same")?
    println("same continued")
    return Ok(payload)
}

fun cross(own original: Result<Unit?, LocalIssue>): Result<Int, LocalIssue> {
    val guard = Guard("drop cross")
    val payload: Unit? = original?
    if (payload == null) { return Ok(0) }
    return Ok(1)
}

fun showSame(own result: Result<Unit?, LocalIssue>) {
    when (result) {
        is Ok -> if (result.success == null) { println("same absent") } else { println("same present") }
        is Err -> println("same failed")
    }
}

fun showCross(own result: Result<Int, LocalIssue>) {
    when (result) {
        is Ok -> println("cross ${result.success}")
        is Err -> println("cross failed")
    }
}

fun main() {
    showSame(same(0))
    showSame(same(1))
    showSame(same(2))
    showCross(cross(source(0, "cross")))
    showCross(cross(source(1, "cross")))
    showCross(cross(source(2, "cross")))
}
"#,
        b"produce\nsame continued\ndrop same\nsame absent\nproduce\nsource\nsame continued\ndrop same\nsame present\nproduce\ndrop same\nsame failed\ndrop issue\nsame error\nproduce\ndrop cross\ncross 0\nproduce\nsource\ndrop cross\ncross 1\nproduce\ndrop cross\ncross failed\ndrop issue\ncross error\n",
    );
}

#[test]
fn nullable_unit_result_propagation_keeps_nominal_copyable_case() {
    assert_both_native_entries(
        r#"enum class LocalCode { Closed, Short(count: Int) }

fun effect(): Unit { println("ready") }

fun source(mode: Int): Result<Unit?, LocalCode> {
    if (mode == 2) { return Err(LocalCode.Short(7)) }
    if (mode == 0) { return Ok(null) }
    val present: Unit? = effect()
    return Ok(present)
}

fun connect(mode: Int): Result<Int, LocalCode> {
    val input = source(mode)
    val payload: Unit? = input?
    if (payload == null) { return Ok(0) }
    return Ok(1)
}

fun show(mode: Int) {
    val result = connect(mode)
    when (result) {
        is Ok -> println("code ${result.success}")
        is Err -> {
            val issue = result.error
            when (issue) {
                is LocalCode.Closed -> error("unexpected variant")
                is LocalCode.Short -> println("short ${issue.count}")
            }
        }
    }
}

fun main() {
    show(0)
    show(1)
    show(2)
}
"#,
        b"code 0\nready\ncode 1\nshort 7\n",
    );
}
