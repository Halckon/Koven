//! SPEC-0349：内建 `Result`/`Ok`/`Err` 在单文件与 project 两种模式无需 import 即可构建运行。
use super::*;

// String payload enum 的 native lowering 仍未支持（conformance q08），此处用 Int 载荷。
const PROGRAM: &str = r#"fun f(): Result<Int, Int> = Ok(1)
fun g(): Result<Int, Int> = Result.Err(2)
fun main(): Unit {
    val first: Int = when (f()) {
        is Ok -> 40
        is Err -> 0
    }
    val r = f()
    val second: Int = when (r) {
        is Ok -> r.success
        is Err -> 0
    }
    val failed = g()
    val third: Int = when (failed) {
        is Ok<Int, Int> -> 0
        is Err<Int, Int> -> failed.error
    }
    if (first + second + third == 43) { println("builtin-result") }
}
"#;

#[test]
fn builtin_result_constructs_and_matches_without_declaration_or_import() {
    let directory = TestDirectory::create();
    let source = directory.join("result.ko");
    fs::write(&source, PROGRAM).expect("source write");
    let executed = run([OsStr::new("run"), source.as_os_str()]);
    assert_eq!(executed.status.code(), Some(0), "{executed:?}");
    assert_eq!(executed.stdout, b"builtin-result\n");
    assert!(executed.stderr.is_empty(), "{executed:?}");

    let root = directory.join("project");
    fs::create_dir_all(root.join("src/app")).expect("project source root");
    fs::write(
        root.join("src/app/Main.ko"),
        format!("package app\n{PROGRAM}"),
    )
    .expect("project source write");
    let manifest = root.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"builtin-result\"\nsource-roots = [\"src\"]\n",
    )
    .expect("project manifest write");
    let project = run([
        OsStr::new("run"),
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("app.main"),
    ]);
    assert_eq!(project.status.code(), Some(0), "{project:?}");
    assert_eq!(project.stdout, executed.stdout);
    assert!(project.stderr.is_empty(), "{project:?}");
}

#[test]
fn user_top_level_result_conflicts_with_the_builtin_environment() {
    let directory = TestDirectory::create();
    let source = directory.join("conflict.ko");
    fs::write(
        &source,
        "enum class Result<T, E> { Ok(success: T), Err(error: E) }\nfun main(): Unit {}\n",
    )
    .expect("source write");
    let executed = run([
        OsStr::new("--message-format=json"),
        OsStr::new("run"),
        source.as_os_str(),
    ]);
    assert_eq!(executed.status.code(), Some(1), "{executed:?}");
    assert!(executed.stdout.is_empty());
    let records = String::from_utf8(executed.stderr)
        .expect("JSON Lines")
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("JSON record"))
        .collect::<Vec<_>>();
    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0]["code"], "L0150");
    assert_eq!(
        records[0]["message"],
        "top-level declaration `Result` conflicts with the built-in environment name"
    );
}

#[test]
fn builtin_result_unit_payload_composes_with_scalar_and_owned_errors() {
    assert_both_native_entries(
        r#"fun evaluated(label: String): Unit { println(label) }
fun observed(own value: Unit): Unit { println("unit observed") }

fun number(ok: Boolean): Result<Unit, Int> =
    if (ok) Ok(evaluated("number success")) else Err(17)
fun message(ok: Boolean): Result<Unit, String> =
    if (ok) Ok(evaluated("message success")) else Err("message error")

fun main(): Unit {
    val number_ok = number(true)
    when (number_ok) {
        is Ok -> observed(number_ok.success)
        is Err -> error("number unexpectedly failed")
    }
    val number_err = number(false)
    when (number_err) {
        is Ok -> error("number unexpectedly succeeded")
        is Err -> if (number_err.error == 17) { println("number error") }
    }
    val message_ok = message(true)
    when (message_ok) {
        is Ok -> observed(message_ok.success)
        is Err -> error("message unexpectedly failed")
    }
    val message_err = message(false)
    when (message_err) {
        is Ok -> error("message unexpectedly succeeded")
        is Err -> println(message_err.error)
    }
}
"#,
        b"number success\nunit observed\nnumber error\nmessage success\nunit observed\nmessage error\n",
    );
}

#[test]
fn builtin_result_propagates_once_and_drops_live_locals_on_both_exits() {
    assert_both_native_entries(
        r#"class Trace(val label: String) {
    deinit() { println(this.label) }
}
fun source(ok: Boolean): Result<Int, Int> {
    println("evaluated")
    if (ok) { return Ok(7) }
    return Err(19)
}
fun twice(ok: Boolean): Result<Int, Int> {
    val outer = Trace("drop outer")
    val inner = Trace("drop inner")
    val value = source(ok)?
    println("continued")
    return Ok(value * 2)
}
fun main(): Unit {
    val success = twice(true)
    when (success) {
        is Ok -> if (success.success == 14) { println("ok 14") }
        is Err -> error("unexpected error")
    }
    val failure = twice(false)
    when (failure) {
        is Ok -> error("unexpected success")
        is Err -> if (failure.error == 19) { println("err 19") }
    }
}
"#,
        b"evaluated\ncontinued\ndrop inner\ndrop outer\nok 14\nevaluated\ndrop inner\ndrop outer\nerr 19\n",
    );
}

#[test]
fn builtin_result_err_returns_from_the_lambda_only() {
    assert_both_native_entries(
        r#"fun source(ok: Boolean): Result<Int, Int> = if (ok) Ok(7) else Err(19)
fun evaluate(ok: Boolean): Result<Int, Int> {
    val inner: (Boolean) -> Result<Int, Int> = { flag ->
        val value = source(flag)?
        println("lambda continued")
        Ok(value)
    }
    val result = inner(ok)
    println("outer continued")
    return result
}
fun main(): Unit {
    val good = evaluate(true)
    when (good) {
        is Ok -> if (good.success == 7) { println("ok 7") }
        is Err -> error("unexpected error")
    }
    val bad = evaluate(false)
    when (bad) {
        is Ok -> error("unexpected success")
        is Err -> if (bad.error == 19) { println("err 19") }
    }
}
"#,
        b"lambda continued\nouter continued\nok 7\nouter continued\nerr 19\n",
    );
}

#[test]
fn builtin_result_moves_string_out_of_ok_and_returns_the_original_err() {
    let source = r#"class Trace(val label: String) {
    deinit() { println(this.label) }
}
fun source(ok: Boolean, seed: Int): Result<String, ERROR_TYPE> {
    println("operand")
    if (ok) { return Ok("ok-${seed}") }
    return Err(ERROR_VALUE)
}
fun propagate(ok: Boolean, seed: Int): Result<String, ERROR_TYPE> {
    val outer = Trace("drop outer")
    val inner = Trace("drop inner")
    val input = source(ok, seed)
    val value = input?
    println("continued")
    return Ok(value)
}
fun main(): Unit {
    val success = propagate(true, 17)
    when (success) {
        is Ok -> println(success.success)
        is Err -> error("unexpected error")
    }
    val failure = propagate(false, 29)
    when (failure) {
        is Ok -> error("unexpected success")
        is Err -> ERROR_BODY
    }
}
"#;
    for (error_type, error_value, error_body) in [
        ("String", r#""err-${seed}""#, "println(failure.error)"),
        (
            "Int",
            "seed",
            r#"if (failure.error == 29) { println("err-29") }"#,
        ),
    ] {
        let program = source
            .replace("ERROR_TYPE", error_type)
            .replace("ERROR_VALUE", error_value)
            .replace("ERROR_BODY", error_body);
        assert_both_native_entries(
            &program,
            b"operand\ncontinued\ndrop inner\ndrop outer\nok-17\noperand\ndrop inner\ndrop outer\nerr-29\n",
        );
    }
}

#[test]
fn builtin_result_propagation_requires_a_live_owned_carrier() {
    let directory = TestDirectory::create();
    let source = directory.join("ownership.ko");
    for (parameter, reuse, expected) in [
        ("own input", "val movedAgain = input", "L0131"),
        ("borrow input", "", "L0133"),
    ] {
        fs::write(
            &source,
            format!(
                "fun propagate({parameter}: Result<String, String>): Result<String, String> {{
                    val value = input?
                    {reuse}
                    return Ok(value)
                }}"
            ),
        )
        .unwrap();
        let checked = run([
            OsStr::new("--message-format=json"),
            OsStr::new("check"),
            source.as_os_str(),
        ]);
        assert_eq!(checked.status.code(), Some(1), "{checked:?}");
        assert!(checked.stdout.is_empty(), "{checked:?}");
        let diagnostics = checked
            .stderr
            .split(|&byte| byte == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_slice::<serde_json::Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert_eq!(diagnostics[0]["code"], expected, "{diagnostics:?}");
    }
}

#[test]
fn builtin_result_propagation_leaves_the_nominal_error_owner_with_the_caller() {
    assert_both_native_entries(
        r#"class Failure(val code: Int) {
    deinit() { println("released error") }
}
fun input(ok: Boolean): Result<String, Failure> {
    if (ok) { return Ok("owned success".clone()) }
    return Err(Failure(29))
}
fun propagate(ok: Boolean): Result<String, Failure> {
    val value = input(ok)?
    println("continued")
    return Ok(value)
}
fun main(): Unit {
    val good = propagate(true)
    when (good) {
        is Ok -> println(good.success)
        is Err -> error("unexpected error")
    }
    val bad = propagate(false)
    when (bad) {
        is Ok -> error("unexpected success")
        is Err -> println("error held at caller")
    }
    println("scope closing")
}
"#,
        b"continued\nowned success\nerror held at caller\nscope closing\nreleased error\n",
    );
}

#[test]
fn builtin_result_cross_carrier_preserves_copyable_and_string_errors() {
    let source = r#"class Activity {
    deinit() { println("drop scope") }
}
fun load(ok: Boolean, seed: Int): Result<Int, ERROR_TYPE> {
    println("operand")
    if (ok) { return Ok(seed) }
    return Err(ERROR_VALUE)
}
fun relay(ok: Boolean, seed: Int): Result<String, ERROR_TYPE> {
    val activity = Activity()
    val value = load(ok, seed)?
    println("continued")
    return Ok("ok-${value + 2}")
}
fun main(): Unit {
    val good = relay(true, 40)
    when (good) {
        is Ok -> println(good.success)
        is Err -> error("unexpected Err")
    }
    val bad = relay(false, -29)
    when (bad) {
        is Ok -> error("unexpected Ok")
        is Err -> ERROR_BODY
    }
}
"#;
    for (error_type, error_value, error_body, expected) in [
        (
            "Int",
            "seed",
            r#"if (bad.error == -29) { println("err:-29") } else { error("changed error") }"#,
            &b"operand\ncontinued\ndrop scope\nok-42\noperand\ndrop scope\nerr:-29\n"[..],
        ),
        (
            "String",
            r#""北\0:${seed}""#,
            "println(bad.error)",
            "operand\ncontinued\ndrop scope\nok-42\noperand\ndrop scope\n北\0:-29\n".as_bytes(),
        ),
    ] {
        assert_both_native_entries(
            &source
                .replace("ERROR_TYPE", error_type)
                .replace("ERROR_VALUE", error_value)
                .replace("ERROR_BODY", error_body),
            expected,
        );
    }
}

#[test]
fn builtin_result_cross_carrier_moves_the_error_into_an_existing_list_carrier() {
    assert_both_native_entries(
        r#"class Problem(val label: String) {
    deinit() { println(this.label) }
}
class Activity {
    deinit() { println("drop scope") }
}
fun load(ok: Boolean): Result<String, Problem> {
    println("operand")
    if (ok) { return Ok("owned success".clone()) }
    return Err(Problem("original error"))
}
fun relay(ok: Boolean): Result<MutableList<Int>, Problem> {
    val activity = Activity()
    val text = load(ok)?
    println(text)
    var entries: MutableList<Int> = mutableListOf()
    entries.add(42)
    return Ok(entries)
}
fun main(): Unit {
    val good = relay(true)
    when (good) {
        is Ok -> println("list returned")
        is Err -> error("unexpected Err")
    }
    val bad = relay(false)
    when (bad) {
        is Ok -> error("unexpected Ok")
        is Err -> println("error held by caller")
    }
    println("scope closing")
}
"#,
        b"operand\nowned success\ndrop scope\nlist returned\noperand\ndrop scope\nerror held by caller\nscope closing\noriginal error\n",
    );
}

#[test]
fn builtin_result_cross_carrier_exits_the_nearest_lambda() {
    assert_both_native_entries(
        r#"class Activity {
    deinit() { println("drop lambda") }
}
fun load(ok: Boolean): Result<String, Int> {
    println("operand")
    if (ok) { return Ok("ok-42".clone()) }
    return Err(-29)
}
fun evaluate(ok: Boolean): Result<Int, Int> {
    val propagate: () -> Result<Int, Int> = {
        val scope = Activity()
        val value = load(ok)?
        println(value)
        println("lambda continued")
        Ok(42)
    }
    val result = propagate()
    println("outer continued")
    return result
}
fun main(): Unit {
    val good = evaluate(true)
    when (good) {
        is Ok -> if (good.success != 42) { error("wrong success") }
        is Err -> error("unexpected Err")
    }
    val bad = evaluate(false)
    when (bad) {
        is Ok -> error("unexpected Ok")
        is Err -> if (bad.error == -29) { println("err:-29") } else { error("changed error") }
    }
}
"#,
        b"operand\nok-42\nlambda continued\ndrop lambda\nouter continued\noperand\ndrop lambda\nouter continued\nerr:-29\n",
    );
}

#[test]
fn builtin_result_propagation_in_loop_cleans_while_on_error() {
    assert_both_native_entries(
        r#"class Guard(val label: String) {
    deinit() { println("drop " + label) }
}
class Cursor(var remaining: Int)
fun next(inout cursor: Cursor, ok: Boolean): Result<Int, String> {
    println("next")
    if (!ok) { return Err("bad " + cursor.remaining.toString()) }
    cursor.remaining = cursor.remaining - 1
    return Ok(4)
}
fun parse(ok: Boolean): Result<String, String> {
    val outer = Guard("outer")
    var cursor = Cursor(2)
    var sum = 0
    while (cursor.remaining > 0) {
        val iteration = Guard("iteration")
        val value = next(&cursor, ok)?
        println(iteration.label)
        sum = sum + value
    }
    println(outer.label)
    return Ok("sum " + sum.toString())
}
fun report(ok: Boolean): Unit {
    val result = parse(ok)
    when (result) {
        is Ok -> println(result.success)
        is Err -> println(result.error)
    }
}
fun main(): Unit { report(true); report(false) }
"#,
        b"next\niteration\ndrop iteration\nnext\niteration\ndrop iteration\nouter\ndrop outer\nsum 8\nnext\ndrop iteration\ndrop outer\nbad 2\n",
    );
}

#[test]
fn builtin_result_propagates_parse_long_into_unit() {
    assert_both_native_entries(
        r#"import koven.text.ParseError
import koven.text.parseLong

class Guard(val phase: String) { deinit() { println(phase) } }
fun done(): Unit { println("unit success") }

fun read(text: String): Result<Unit, ParseError> {
    val guard = Guard("drop parse")
    val parsed = parseLong(text)?
    if (parsed != 9223372036854775807L) { error("lost Long payload") }
    return Ok(done())
}

fun report(text: String): Unit {
    val result = read(text)
    when (result) {
        is Ok -> println("parsed")
        is Err -> {
            val problem = result.error
            when (problem) {
                is ParseError.InvalidDigit -> {
                    if (problem.offset != 2) { error("lost error value") }
                    println("invalid digit at 2")
                }
                ParseError.MissingDigits -> error("wrong variant")
                ParseError.OutOfRange -> error("wrong variant")
            }
        }
    }
}

fun main(): Unit {
    report("9223372036854775807")
    report("12x")
}
"#,
        "unit success\ndrop parse\nparsed\ndrop parse\ninvalid digit at 2\n".as_bytes(),
    );
}

#[test]
fn builtin_result_propagates_move_only_enum_error_from_long() {
    assert_both_native_entries(
        r#"class Guard(val phase: String) { deinit() { println(phase) } }
class Witness(val line: Int, val text: String) {
    deinit() {
        if (line != 9) { error("lost error line") }
        println(text)
    }
}
enum class LogError { Line(detail: String, witness: Witness), Other }

fun source(ok: Boolean): Result<Long, LogError> {
    println("operand")
    if (ok) { return Ok(4294967297L) }
    return Err(LogError.Line("owned text".clone(), Witness(9, "北\0部".clone())))
}

fun read(ok: Boolean): Result<String, LogError> {
    val guard = Guard("drop read")
    val value = source(ok)?
    if (value != 4294967297L) { error("lost Long") }
    println("continued")
    return Ok("result".clone())
}

fun main(): Unit {
    val good = read(true)
    when (good) {
        is Ok -> println(good.success)
        is Err -> error("expected success")
    }
    val bad = read(false)
    when (bad) {
        is Ok -> error("expected error")
        is Err -> {
            println("error held at caller")
            println("scope closing")
        }
    }
}
"#,
        "operand\ncontinued\ndrop read\nresult\noperand\ndrop read\nerror held at caller\nscope closing\n北\0部\n"
            .as_bytes(),
    );
}

#[test]
fn builtin_result_propagates_each_supported_scalar_payload() {
    let template = r#"fun source(ok: Boolean, good: PAYLOAD, bad: PAYLOAD): Result<PAYLOAD, PAYLOAD> {
    if (ok) { return Ok(good) }
    return Err(bad)
}
fun read(ok: Boolean, good: PAYLOAD, bad: PAYLOAD): Result<Int, PAYLOAD> {
    val value = source(ok, good, bad)?
    if (value != good) { error("changed success payload") }
    println("continued")
    return Ok(42)
}
fun main(): Unit {
    val expectedGood: PAYLOAD = GOOD_VALUE
    val expectedBad: PAYLOAD = BAD_VALUE
    val good = read(true, expectedGood, expectedBad)
    when (good) {
        is Ok -> if (good.success != 42) { error("changed target payload") }
        is Err -> error("expected success")
    }
    val bad = read(false, expectedGood, expectedBad)
    when (bad) {
        is Ok -> error("expected failure")
        is Err -> {
            if (bad.error != expectedBad) { error("changed error payload") }
            println("original error")
        }
    }
}
"#;
    for (kind, good, bad) in [
        ("Byte", "-101", "97"),
        ("Short", "30000", "-30000"),
        ("Int", "1073741825", "-47"),
        ("Long", "4294967297L", "-4294967298L"),
        ("UByte", "241u.toUByte()", "42u.toUByte()"),
        ("UShort", "65534u.toUShort()", "32769u.toUShort()"),
        ("UInt", "4294967294u", "2147483649u"),
        ("ULong", "18446744073709551614uL", "9223372036854775809uL"),
        ("Boolean", "true", "false"),
        ("Char", "'北'", "'x'"),
        ("Float", "1.25f", "-0.5f"),
        ("Double", "2.5", "-0.125"),
    ] {
        let source = template
            .replace("PAYLOAD", kind)
            .replace("GOOD_VALUE", good)
            .replace("BAD_VALUE", bad);
        assert_both_native_entries(&source, b"continued\noriginal error\n");
    }
}

#[test]
fn builtin_result_propagates_unit_in_both_payload_positions() {
    assert_both_native_entries(
        r#"class Guard(val phase: String) { deinit() { println(phase) } }
fun evaluated(label: String): Unit { println(label) }
fun observed(own value: Unit): Unit { println("observed unit") }

fun write(ok: Boolean): Result<Unit, String> {
    if (ok) { return Ok(evaluated("wrote")) }
    return Err("write failed".clone())
}
fun returnCode(ok: Boolean): Result<Int, String> {
    val guard = Guard("drop write scope")
    observed(write(ok)?)
    return Ok(42)
}
fun checked(ok: Boolean): Result<Char, Unit> {
    if (ok) { return Ok('東') }
    return Err(evaluated("unit failure evaluated"))
}
fun charCode(ok: Boolean): Result<Int, Unit> {
    val letter = checked(ok)?
    if (letter != '東') { error("changed Char") }
    return Ok(17)
}
fun main(): Unit {
    val written = returnCode(true)
    when (written) {
        is Ok -> if (written.success == 42) { println("write returned 42") }
        is Err -> error("write should succeed")
    }
    val failed = returnCode(false)
    when (failed) {
        is Ok -> error("write should fail")
        is Err -> println(failed.error)
    }
    val char = charCode(true)
    when (char) {
        is Ok -> if (char.success == 17) { println("char returned 17") }
        is Err -> error("char should succeed")
    }
    val unit = charCode(false)
    when (unit) {
        is Ok -> error("char should fail")
        is Err -> observed(unit.error)
    }
}
"#,
        b"wrote\nobserved unit\ndrop write scope\nwrite returned 42\ndrop write scope\nwrite failed\nchar returned 17\nunit failure evaluated\nobserved unit\n",
    );
}

#[test]
fn builtin_result_propagates_copyable_enum_success() {
    assert_both_native_entries(
        r#"enum class Reading { Found(offset: Int), Missing }

fun relay(incoming: Result<Reading, Int>): Result<Int, Int> {
    val reading: Reading = incoming?
    return when (reading) {
        is Reading.Found -> Ok(reading.offset)
        Reading.Missing -> Ok(-1)
    }
}

fun main(): Unit {
    val result = relay(Result.Ok<Reading, Int>(Reading.Found(9)))
    when (result) {
        is Ok -> println("${result.success}")
        is Err -> error("unexpected Err")
    }
}
"#,
        b"9\n",
    );
}

#[test]
fn builtin_result_preserves_a_copyable_value_class_error() {
    assert_both_native_entries(
        r#"value class Problem(val code: Int)

class Scope {
    deinit() { println("drop scope") }
}

fun intResult(ok: Boolean): Result<Int, Problem> {
    println("integer source")
    if (ok) { return Ok(40) }
    return Err(Problem(-29))
}

fun nullableText(ok: Boolean): Result<String?, Problem> {
    println("text source")
    if (ok) { return Ok("text".clone()) }
    return Err(Problem(-31))
}

fun unchanged(ok: Boolean): Result<Int, Problem> {
    val guard = Scope()
    val value = intResult(ok)?
    return Ok(value + 2)
}

fun rebuilt(ok: Boolean): Result<Int, Problem> {
    val guard = Scope()
    val text = nullableText(ok)?
    if (text != null) { println(text) }
    return Ok(19)
}

fun report(result: Result<Int, Problem>): Unit {
    when (result) {
        is Ok -> println("${result.success}")
        is Err -> {
            val problem = result.error
            println("${problem.code}")
        }
    }
}

fun main(): Unit {
    report(unchanged(true))
    report(unchanged(false))
    report(rebuilt(true))
    report(rebuilt(false))
}
"#,
        b"integer source\ndrop scope\n42\ninteger source\ndrop scope\n-29\ntext source\ntext\ndrop scope\n19\ntext source\ndrop scope\n-31\n",
    );
}

// These are the original real-program GoAWK probes, not rewritten equivalents.
#[test]
fn goawk_result_complement_reaches_only_the_short_circuit_rhs() {
    for (name, program) in [
        (
            "param_or",
            r#"fun missing(probe: Result<Int, Int>): Boolean {
    if (probe is Ok || probe.error != 1) return false
    return true
}

fun main(): Unit {
    println(if (missing(Ok(0))) "1" else "0")
    println(if (missing(Err(1))) "1" else "0")
    println(if (missing(Err(2))) "1" else "0")
}
"#,
        ),
        (
            "short_or",
            r#"fun missing(input: Result<Int, Int>): Boolean {
    val probe = input
    if (probe is Ok || probe.error != 1) return false
    return true
}

fun main(): Unit {
    println(if (missing(Ok(0))) "1" else "0")
    println(if (missing(Err(1))) "1" else "0")
    println(if (missing(Err(2))) "1" else "0")
}
"#,
        ),
    ] {
        let directory = TestDirectory::create();
        let source = directory.join("probe.ko");
        fs::write(&source, program).expect("exact original source");
        let single = run([OsStr::new("run"), source.as_os_str()]);
        assert_eq!(single.status.code(), Some(0), "{name}: {single:?}");
        assert_eq!(single.stdout, b"0\n1\n0\n", "{name}");
        assert!(single.stderr.is_empty(), "{name}: {single:?}");

        fs::create_dir_all(directory.join("project/src/app")).expect("project root");
        fs::write(
            directory.join("project/src/app/Main.ko"),
            format!("package app\n{program}"),
        )
        .expect("original source plus package");
        let manifest = directory.join("project/project.toml");
        fs::write(
            &manifest,
            "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"goawk-result\"\nsource-roots = [\"src\"]\n",
        )
        .expect("project manifest");
        let project = run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("app.main"),
        ]);
        assert_eq!(project.status.code(), Some(0), "{name}: {project:?}");
        assert_eq!(project.stdout, single.stdout, "{name}");
        assert!(project.stderr.is_empty(), "{name}: {project:?}");
    }
}
