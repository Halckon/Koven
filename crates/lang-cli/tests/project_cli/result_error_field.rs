//! Ordinary single-file and project reads of a nominal Result payload field.
use super::{OsStr, TestProject, run};

const TYPES: &str = r#"
class Failure(val code: Int)
fun result(ok: Boolean): Result<Int, Failure> {
    if (ok) { return Ok(17) }
    return Err(Failure(42))
}
"#;
const MAIN: &str = r#"
fun read(ok: Boolean): Int {
    val r = result(ok)
    return when (r) {
        is Ok -> r.success
        is Err -> r.error.code
    }
}
fun main(): Unit {
    val good = read(true)
    val bad = read(false)
    if (good != 17 || bad != 42) { error("wrong active Result payload") }
    println("ok")
}
"#;

fn run_both(name: &str, types: &str, source: &str) -> [std::process::Output; 2] {
    let project = TestProject::create(name);
    let manifest = project.manifest(&["src"]);
    project.write("single.ko", &format!("{types}\n{source}"));
    project.write("src/app/ResultSource.ko", &format!("package app\n{types}"));
    project.write("src/app/Main.ko", &format!("package app\n{source}"));
    let single = project.join("single.ko");
    [
        run([OsStr::new("run"), single.as_os_str()]),
        run([
            OsStr::new("run"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--entry"),
            OsStr::new("app.main"),
        ]),
    ]
}

// The payload is known but not available under the actual case fact. This is
// Guide 06 L0113, not SPEC-0319's incomplete type-analysis boundary L0165.
// Keep the original run commands and source layout; only request the machine
// diagnostic so each negative authenticates the exact primary and case label.
fn assert_inactive_both(name: &str, types: &str, source: &str, access: &str, field: &str) {
    const RESULT_TEXT: &str = include_str!("../../../lang-std/koven/core/result.ko");
    let case = match field {
        "error" => "Err",
        "success" => "Ok",
        _ => panic!("known Result payload"),
    };
    let field_marker = format!(".{field}");
    let field_offset = access.find(&field_marker).expect("exact payload access") + 1;
    let label_marker = format!("    {case}({field}: ");
    let label_start = RESULT_TEXT
        .find(&label_marker)
        .expect("actual standard Result case")
        + 4;
    let project = TestProject::create(name);
    let manifest = project.manifest(&["src"]);
    let single_text = format!("{types}\n{source}");
    let project_text = format!("package app\n{source}");
    project.write("single.ko", &single_text);
    project.write("src/app/ResultSource.ko", &format!("package app\n{types}"));
    project.write("src/app/Main.ko", &project_text);
    let single = project.join("single.ko");
    let format = OsStr::new("--message-format=json");
    for (output, text, source_name) in [
        (
            run([format, OsStr::new("run"), single.as_os_str()]),
            single_text.as_str(),
            single.to_str().unwrap(),
        ),
        (
            run([
                format,
                OsStr::new("run"),
                OsStr::new("--project"),
                manifest.as_os_str(),
                OsStr::new("--entry"),
                OsStr::new("app.main"),
            ]),
            project_text.as_str(),
            "src/app/Main.ko",
        ),
    ] {
        assert_eq!(output.status.code(), Some(1), "{name}: {output:?}");
        assert!(output.stdout.is_empty(), "{name}: {output:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        let [line] = stderr.lines().collect::<Vec<_>>()[..] else {
            panic!("one structured diagnostic: {name}: {stderr}");
        };
        let diagnostic: serde_json::Value = serde_json::from_str(line).unwrap();
        assert_eq!(diagnostic["code"], "L0113", "{diagnostic}");
        assert_eq!(diagnostic["severity"], "error", "{diagnostic}");
        assert_eq!(text.matches(access).count(), 1, "{access}");
        let start = text.find(access).unwrap() + field_offset;
        let end = start + field.len();
        let primary = &diagnostic["primary"];
        assert_eq!(primary["source"], source_name);
        assert_eq!(primary["byte_start"], start);
        assert_eq!(primary["byte_end"], end);
        assert_eq!(&text[start..end], field);

        let [label] = diagnostic["details"].as_array().unwrap().as_slice() else {
            panic!("one actual declaring case label: {diagnostic}");
        };
        assert_eq!(label["kind"], "label");
        assert_eq!(label["message"], "payload is declared by this case");
        let location = &label["location"];
        assert_eq!(location["source"], "koven-std/koven/core/result.ko");
        assert_eq!(location["byte_start"], label_start);
        assert_eq!(location["byte_end"], label_start + case.len());
        assert_eq!(&RESULT_TEXT[label_start..label_start + case.len()], case);
    }
    super::assert_no_build_temporaries(project.path());
}

#[test]
fn result_error_field_reads_only_the_active_case_in_both_entry_modes() {
    for output in run_both("active-result-error-field", TYPES, MAIN) {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(output.stdout, b"ok\n");
        assert!(output.stderr.is_empty(), "{output:?}");
    }
}

#[test]
fn result_error_field_is_rejected_in_the_ok_case_in_both_entry_modes() {
    let wrong = MAIN.replace("is Ok -> r.success", "is Ok -> r.error.code");
    assert_inactive_both(
        "inactive-result-error-field",
        TYPES,
        &wrong,
        "is Ok -> r.error.code",
        "error",
    );
}

const SUCCESS_TYPES: &str = r#"
class Payload(val code: Int)
fun result(ok: Boolean): Result<Payload, Int> {
    if (ok) { return Ok(Payload(42)) }
    return Err(17)
}
"#;
const SUCCESS_MAIN: &str = r#"
fun read(ok: Boolean): Int {
    val r = result(ok)
    return when (r) {
        is Ok -> r.success.code
        is Err -> r.error
    }
}
fun main(): Unit {
    val good = read(true)
    val bad = read(false)
    if (good != 42 || bad != 17) { error("wrong active Result payload") }
    println("ok")
}
"#;

#[test]
fn result_success_field_reads_only_the_active_case_in_both_entry_modes() {
    for output in run_both("active-result-success-field", SUCCESS_TYPES, SUCCESS_MAIN) {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(output.stdout, b"ok\n");
        assert!(output.stderr.is_empty(), "{output:?}");
    }
}

#[test]
fn result_success_field_rejects_inactive_and_borrowed_move_out_in_both_entry_modes() {
    let inactive = SUCCESS_MAIN.replace("is Err -> r.error", "is Err -> r.success.code");
    // SPEC-0935 permits consuming a narrowed owned subject, but not a borrowed one.
    let consuming = r#"
fun consume(own p: Payload): Unit {}
fun read(borrow r: Result<Payload, Int>): Unit {
    when (r) {
        is Ok -> consume(r.success)
        is Err -> {}
    }
}
fun main(): Unit {}
"#;
    assert_inactive_both(
        "inactive-result-success-field",
        SUCCESS_TYPES,
        &inactive,
        "is Err -> r.success.code",
        "success",
    );
    let fixture = "consume-borrowed-result-success-payload";
    for output in run_both(fixture, SUCCESS_TYPES, consuming) {
        assert!(!output.status.success(), "{fixture}: {output:?}");
        assert!(output.stdout.is_empty(), "{fixture}: {output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("L0133"), "{fixture}: {stderr}");
    }
}

#[test]
fn result_success_value_class_direct_and_snapshot_fields_agree_in_both_entry_modes() {
    let types = SUCCESS_TYPES.replace("class Payload", "value class Payload");
    let snapshot = SUCCESS_MAIN.replace(
        "is Ok -> r.success.code",
        "is Ok -> { val active = r.success; active.code }",
    );
    for (fixture, source) in [
        ("result-value-class-direct-field", SUCCESS_MAIN),
        ("result-value-class-snapshot-field", &snapshot),
    ] {
        for output in run_both(fixture, &types, source) {
            assert_eq!(output.status.code(), Some(0), "{output:?}");
            assert_eq!(output.stdout, b"ok\n");
            assert!(output.stderr.is_empty(), "{output:?}");
        }
    }
    let inactive = SUCCESS_MAIN.replace("is Err -> r.error", "is Err -> r.success.code");
    assert_inactive_both(
        "result-value-class-inactive-field",
        &types,
        &inactive,
        "is Err -> r.success.code",
        "success",
    );
}

#[test]
fn result_success_value_class_c4_formats_owned_active_ok_in_both_entries() {
    const MIXED_TYPES: &str = r#"
value class Payload(val code: Int)
fun result(ok: Boolean): Result<Payload, String> {
    if (ok) { return Ok(Payload(5)) }
    return Err("failure")
}
"#;
    const SOURCE: &str = r#"
fun ifCompare(ok: Boolean): Unit {
    val r = result(ok)
    if (r is Ok) { println("n ${r.success.code > 0}") }
}
fun ifDirect(ok: Boolean): Unit {
    val r = result(ok)
    if (r is Ok) { println("n ${r.success.code}") }
}
fun whenDirect(ok: Boolean): Unit {
    val r = result(ok)
    when (r) { is Ok -> println("n ${r.success.code}"); is Err -> println("err") }
}
fun main(): Unit {
    ifCompare(true)
    ifCompare(false)
    ifDirect(true)
    ifDirect(false)
    whenDirect(true)
    whenDirect(false)
}
"#;
    for output in run_both("active-result-ok-moveonly-carrier", MIXED_TYPES, SOURCE) {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(output.stdout, b"n true\nn 5\nn 5\nerr\n");
        assert!(output.stderr.is_empty(), "{output:?}");
    }
    let inactive = SOURCE.replace(
        "is Err -> println(\"err\")",
        "is Err -> println(\"n ${r.success.code}\")",
    );
    assert_inactive_both(
        "inactive-result-ok-moveonly-carrier",
        MIXED_TYPES,
        &inactive,
        r#"is Err -> println("n ${r.success.code}")"#,
        "success",
    );
}

#[test]
fn result_error_field_string_is_lent_only_on_active_edges_in_both_entries() {
    let types = r#"
class Failure(val code: Int, val message: String)
fun result(ok: Boolean): Result<Int, Failure> {
    if (ok) { return Ok(17) }
    return Err(Failure(42, "failed"))
}
"#;
    let source = r#"
fun emit(text: String): Unit { println(text) }
fun show(ok: Boolean): Unit {
    val r = result(ok)
    if (r is Err) { println(r.error.message) } else { println("good") }
    when (r) { is Err -> emit(r.error.message); is Ok -> println("ok") }
}
fun main(): Unit { show(false); show(true) }
"#;
    for output in run_both("active-result-error-string", types, source) {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(output.stdout, b"failed\nfailed\ngood\nok\n");
        assert!(output.stderr.is_empty(), "{output:?}");
    }
    for (name, body, code) in [
        ("unknown", "println(r.error.message)", "L0113"),
        (
            "inactive",
            "if (r is Ok) { println(r.error.message) }",
            "L0113",
        ),
        (
            "move",
            "if (r is Err) { consume(r.error.message) }",
            "L0132",
        ),
    ] {
        let source = format!(
            "fun consume(own text: String): Unit {{}}\nfun main(): Unit {{ val r = result(false); {body} }}"
        );
        if name == "inactive" {
            assert_inactive_both(
                &format!("invalid-result-error-string-{name}"),
                types,
                &source,
                body,
                "error",
            );
            continue;
        }
        for output in run_both(
            &format!("invalid-result-error-string-{name}"),
            types,
            &source,
        ) {
            assert!(!output.status.success(), "{output:?}");
            assert!(output.stdout.is_empty(), "{output:?}");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains(code), "{name}: {stderr}");
        }
    }
}

#[test]
fn result_success_value_class_enum_field_is_read_only_on_active_ok_edge() {
    const SOURCE: &str = include_str!("fixtures/c9_plain.ko");
    let (types, main) = SOURCE.split_once("fun main").expect("probe entry");
    let entry = format!("fun main{main}");
    let copyable_carrier = types.replace("Result<Addr, String>", "Result<Addr, Int>");
    let snapshot = entry.replace(
        "println(show(r.success.ip))",
        "val active = r.success; println(show(active.ip))",
    );
    let repeated = entry.replace(
        "println(show(r.success.ip))",
        "println(show(r.success.ip)); println(show(r.success.ip))",
    );
    for (fixture, types, source, expected) in [
        (
            "result-value-class-enum-field",
            types,
            entry.as_str(),
            "v4\n",
        ),
        (
            "result-value-class-enum-copyable-carrier",
            copyable_carrier.as_str(),
            entry.as_str(),
            "v4\n",
        ),
        (
            "result-value-class-enum-snapshot",
            types,
            snapshot.as_str(),
            "v4\n",
        ),
        (
            "result-value-class-enum-repeated",
            types,
            repeated.as_str(),
            "v4\nv4\n",
        ),
    ] {
        for output in run_both(fixture, types, source) {
            assert_eq!(output.status.code(), Some(0), "{output:?}");
            assert_eq!(output.stdout, expected.as_bytes());
            assert!(output.stderr.is_empty(), "{output:?}");
        }
    }

    let inactive = entry.replace("if (r is Ok)", "if (r is Err)");
    assert_inactive_both(
        "result-value-class-enum-inactive",
        types,
        &inactive,
        "if (r is Err) { println(show(r.success.ip)) }",
        "success",
    );
}

#[test]
fn result_error_field_lends_nullable_string_only_in_the_err_arm() {
    let types = r#"
class Failure(val path: String?)
fun result(mode: Int): Result<Int, Failure> {
    if (mode == 0) return Ok(17)
    if (mode == 1) return Err(Failure(null))
    return Err(Failure("file"))
}
"#;
    let source = r#"
fun absent(path: String?): Boolean = path == null
fun show(mode: Int): Unit {
    val r = result(mode)
    if (r is Err) {
        if (absent(r.error.path)) println("none") else println("some")
        if (r.error.path == null) println("again")
    } else println("ok")
}
fun forwarded(own r: Result<Int, Failure>): Unit {
    when (r) {
        is Ok -> println("ok")
        is Err -> {
            if (r.error.path != null && !absent(r.error.path)) println("present")
            else println("missing")
        }
    }
}
fun main(): Unit {
    show(0); show(1); show(2)
    forwarded(result(0)); forwarded(result(1)); forwarded(result(2))
}
"#;
    for output in run_both("nullable-error-field", types, source) {
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(
            output.stdout,
            b"ok\nnone\nagain\nsome\nok\nmissing\npresent\n"
        );
        assert!(output.stderr.is_empty());
    }
    let invalid = r#"
fun absent(path: String?): Boolean = path == null
fun main(): Unit {
    val r = result(0)
    if (r is Ok) { if (absent(r.error.path)) println("invalid") }
}
"#;
    assert_inactive_both(
        "inactive-nullable-error-field",
        types,
        invalid,
        r#"if (r is Ok) { if (absent(r.error.path)) println("invalid") }"#,
        "error",
    );
}
