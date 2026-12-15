use super::*;

#[test]
fn default_package_uses_the_function_name_and_unicode_scalar_columns() {
    let p = Project::new();
    p.write(
        "tests/Cases.ko",
        "fun testZ(): Unit {}
/*雪*/ internal fun test_Unicode(): Unit {}
fun testAbsent(): Unit
fun test(): Unit {}
fun testament(): Unit {}
class Holder() { fun testMember(): Unit {} }
",
    );
    let rows = events(&p.run(&["--list"]), 0);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["name"], "testZ");
    assert_eq!(rows[1]["name"], "test_Unicode");
    assert_eq!(
        rows[1]["location"],
        serde_json::json!({"path":"tests/Cases.ko","line":2,"column":20})
    );
}

#[test]
fn listing_never_enters_native_artifact_creation() {
    let p = Project::new();
    p.write("tests/List.ko", "fun testList(): Unit {}");
    let manifest = p.0.join("project.toml");
    let mut command = Command::new(env!("CARGO_BIN_EXE_kovenc"));
    // A file cannot hold the object/executable directory. The run through the
    // same real CLI confirms this fixture actually blocks native preparation.
    command
        .env("TMPDIR", &manifest)
        .args(["--message-format=json", "test", "--project"])
        .arg(&manifest);
    let blocked = command.output().unwrap();
    let failed = events(&blocked, 2);
    assert_eq!(failed[0]["status"], "error");
    assert!(String::from_utf8_lossy(&blocked.stderr).contains("cannot reserve test directory"));
    let listed = events(&command.arg("--list").output().unwrap(), 0);
    assert_eq!(listed[0]["name"], "testList");
}

#[test]
fn reports_every_invalid_shape_before_filtering_and_after_language_diagnostics() {
    let p = Project::new();
    p.write(
        "tests/Shapes.ko",
        "class Opaque()
fun testArgs(args: Array<String>): Unit {}
fun <T> testGeneric(): Unit {}
fun testInt(): Int = 1
fun testOpaque(): Result<Unit, Opaque> = Err(Opaque())
fun testArgs(): Unit {}
private fun testPrivate(): Unit {}
",
    );
    let rejected = p.run(&["--list", "--filter", "ignored"]);
    assert_eq!(rejected.status.code(), Some(2), "{rejected:?}");
    assert!(rejected.stdout.is_empty());
    let errors = String::from_utf8(rejected.stderr).unwrap();
    for (line, column, name) in [
        (2, 5, "testArgs"),
        (3, 9, "testGeneric"),
        (4, 5, "testInt"),
        (5, 5, "testOpaque"),
        (7, 13, "testPrivate"),
    ] {
        assert!(
            errors.lines().any(|message| message
                .contains(&format!("tests/Shapes.ko:{line}:{column}:"))
                && message.contains(name)),
            "{errors}"
        );
    }

    // User-defined extensions are rejected by source (SPEC-0966, L0176). This is
    // a language diagnostic even if its name would match the test convention.
    p.write("src/Extension.ko", "fun Int.testExtension(): Unit {}\n");
    let rejected = p.run(&["--list", "--filter", "ignored"]);
    assert_eq!(rejected.status.code(), Some(1), "{rejected:?}");
    assert!(rejected.stdout.is_empty());
    let diagnostic: Value = serde_json::from_slice(&rejected.stderr).unwrap();
    assert_eq!(diagnostic["code"], "L0176");
}

#[test]
fn selected_result_entry_completes_its_nominal_display_before_lowering() {
    let p = Project::new();
    p.write(
        "tests/Result.ko",
        r#"class Trace(val label: String) : Display {
    override fun toString(): String {
        println("format")
        return label.clone()
    }
    deinit() { println("drop") }
}
fun testReturn(): Result<Unit, Trace> = Err(Trace("detail".clone()))
class Other(val code: Int) : Display {
    override fun toString(): String = "other"
}
fun testSecond(): Result<Unit, Other> = Err(Other(2))
fun testUnit(): Unit { println("done") }
"#,
    );
    let rows = events(&p.run(&[]), 1);
    assert_eq!(rows[0]["outcome"], "returned-error");
    assert_eq!(rows[0]["stderr"], "error: detail\n");
    assert_eq!(rows[0]["stdout"], "format\ndrop\n");
    assert_eq!(rows[1]["outcome"], "returned-error");
    assert_eq!(rows[1]["stderr"], "error: other\n");
    assert_eq!(rows[2]["outcome"], "passed");
    assert_eq!(rows[2]["stdout"], "done\n");
}
