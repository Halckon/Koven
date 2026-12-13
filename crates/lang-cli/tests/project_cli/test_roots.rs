//! 测试源与生产源的公共 CLI 隔离，以及整套内嵌断言的原生合同。
use super::*;
use serde_json::Value;

fn test_manifest(project: &TestProject) -> PathBuf {
    let path = project.manifest(&["src"]);
    let manifest = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("{manifest}test-roots = [\"tests\"]\n")).unwrap();
    path
}

#[test]
fn production_commands_ignore_invalid_tests_but_protect_their_output_directory() {
    let project = TestProject::create("test-root-output");
    let manifest = test_manifest(&project);
    project.write("src/App.ko", "fun app(): Unit {}");
    project.write("tests/nested/Bad.ko", "");
    fs::write(project.join("tests/nested/Bad.ko"), [0xff]).unwrap();
    for (verb, extra) in [("check", vec![]), ("run", vec!["--entry", "app"])] {
        let mut args = vec![
            OsStr::new(verb),
            OsStr::new("--project"),
            manifest.as_os_str(),
        ];
        args.extend(extra.into_iter().map(OsStr::new));
        let output = run(args);
        assert!(output.status.success(), "{output:?}");
    }
    let output = project_build(&manifest, "app", &project.join("app-bin"), None);
    assert!(output.status.success(), "{output:?}");
    let blocked = project.join("tests/nested/Generated.ko");
    let output = project_build(&manifest, "app", &blocked, None);
    assert!(!output.status.success() && !blocked.exists(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("next source discovery"),
        "{output:?}"
    );
    let output = run([
        OsStr::new("test"),
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--list"),
    ]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("not valid UTF-8"),
        "{output:?}"
    );

    project.write(
        "src/App.ko",
        "import koven.test.assertEquals\nfun app(): Unit { assertEquals(1, 1) }",
    );
    let output = run([
        OsStr::new("--message-format=json"),
        OsStr::new("check"),
        OsStr::new("--project"),
        manifest.as_os_str(),
    ]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let diagnostics = String::from_utf8(output.stderr).unwrap();
    assert!(
        diagnostics
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .any(|diagnostic| diagnostic["schema"] == "koven.diagnostic"
                && diagnostic["primary"]["source"] == "src/App.ko"),
        "{diagnostics}"
    );
}

#[test]
fn native_assertions_cover_each_overload_generic_borrow_and_dynamic_failure_message() {
    let project = TestProject::create("native-assertions");
    let manifest = test_manifest(&project);
    project.write("src/App.ko", "internal fun initial(): Int = 7");
    project.write(
        "tests/Suite.ko",
        r#"
import koven.test.fail
import koven.test.assertTrue
import koven.test.assertFalse
import koven.test.assertEquals
import koven.test.assertEqualValues
import koven.test.assertDisplayEquals

class Guard(val id: Int): Display {
    override fun toString(): String = "guard"
    deinit() { println("dropped") }
}
fun testPass(): Unit {
    val guard = Guard(initial())
    assertDisplayEquals("guard", guard)
    assertEquals(7, guard.id)
    assertEquals("cat", "cat")
    assertEquals(71L, 71L)
    assertEquals(true, true)
    assertEquals('界', '界')
    assertTrue(true, "true")
    assertFalse(false, "false")
    assertEqualValues(2, 2, "different")
    println("after ${guard.id}")
}
fun testFail(): Unit { fail("fail ${initial()}") }
fun testTrue(): Unit { assertTrue(false, "true ${initial()}") }
fun testFalse(): Unit { assertFalse(true, "false ${initial()}") }
fun testInt(): Unit { assertEquals(1, initial()) }
fun testLong(): Unit { assertEquals(3L, 4L) }
fun testString(): Unit { assertEquals("left", "right") }
fun testChar(): Unit { assertEquals('甲', '乙') }
fun testBooleanTF(): Unit { assertEquals(true, false) }
fun testBooleanFT(): Unit { assertEquals(false, true) }
fun testValues(): Unit { assertEqualValues(0, initial(), "unequal ${initial()}") }
fun testDisplay(): Unit { assertDisplayEquals("other", Guard(initial())) }
"#,
    );
    let output = run([
        OsStr::new("--message-format=json"),
        OsStr::new("test"),
        OsStr::new("--project"),
        manifest.as_os_str(),
    ]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let events: Vec<Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    for (name, detail) in [
        ("testFail", "fail 7"),
        ("testTrue", "true 7"),
        ("testFalse", "false 7"),
        ("testInt", "expected 1, actual 7"),
        ("testLong", "expected 3, actual 4"),
        ("testString", "expected left, actual right"),
        ("testChar", "expected 甲, actual 乙"),
        ("testBooleanTF", "expected true, actual false"),
        ("testBooleanFT", "expected false, actual true"),
        ("testValues", "unequal 7"),
        ("testDisplay", "expected other, actual guard"),
    ] {
        let event = events
            .iter()
            .find(|event| event["name"] == name)
            .unwrap_or_else(|| panic!("{name}: {text}"));
        assert_eq!(event["outcome"], "aborted", "{event}");
        assert_eq!(event["signal"], libc::SIGABRT, "{event}");
        assert!(
            event["stderr"]
                .as_str()
                .unwrap()
                .contains(&format!("assertion failed: {detail}\n")),
            "{event}"
        );
    }
    let passed = events
        .iter()
        .find(|event| event["name"] == "testPass")
        .unwrap();
    assert_eq!(passed["outcome"], "passed", "{passed}");
    assert_eq!(passed["stdout"], "after 7\ndropped\n", "{passed}");
    let summary = events.last().unwrap();
    assert_eq!(summary["passed"], 1);
    assert_eq!(summary["failed"], 11);
    assert_eq!(summary["not_run"], 0);
}

#[test]
fn workspace_and_dependency_tables_cannot_silently_fall_back_to_a_single_project_test() {
    let project = TestProject::create("test-module-boundary");
    let manifest = test_manifest(&project);
    let base = fs::read_to_string(&manifest).unwrap();
    // A valid member and a discoverable test rule out incidental discovery failures.
    project.write("src/App.ko", "fun app(): Unit {}");
    project.write("tests/App.ko", "fun testApp(): Unit { app() }");
    project.write(
        "member/project.toml",
        &base.replace("cli-project", "library"),
    );
    project.write(
        "member/src/library/Lib.ko",
        "package library\nfun value(): Int = 1",
    );
    project.write("member/tests/Lib.ko", "fun testValue(): Unit {}");
    for (table, value, selector) in [
        ("workspace", "members = [\"member\"]", "--workspace"),
        (
            "dependencies",
            "library = { path = \"member\" }",
            "--project",
        ),
    ] {
        fs::write(&manifest, format!("{base}\n[{table}]\n{value}\n")).unwrap();
        let check = run([
            OsStr::new("check"),
            OsStr::new(selector),
            manifest.as_os_str(),
        ]);
        assert!(check.status.success(), "{check:?}");
        let output = run([
            OsStr::new("test"),
            OsStr::new("--project"),
            manifest.as_os_str(),
            OsStr::new("--list"),
        ]);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(table),
            "{output:?}"
        );
    }
}

#[test]
fn user_tests_can_share_the_display_path_of_an_embedded_assertion_file() {
    let project = TestProject::create("test-source-identity");
    let manifest = project.manifest(&["src"]);
    fs::create_dir(project.join("src")).unwrap();
    let base = fs::read_to_string(&manifest).unwrap();
    fs::write(&manifest, format!("{base}test-roots = [\"koven-std\"]\n")).unwrap();
    project.write(
        "koven-std/koven/test/assert.ko",
        "package koven.test\nfun testCustom(): Unit { assertEquals(7, 7) }",
    );
    let output = run([
        OsStr::new("--message-format=json"),
        OsStr::new("test"),
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--list"),
    ]);
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let listed: Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
    assert_eq!(listed["event"], "listed");
    assert_eq!(listed["name"], "koven.test.testCustom");
    assert_eq!(listed["location"]["path"], "koven-std/koven/test/assert.ko");
}

#[test]
fn state_assertions_borrow_payloads_and_isolate_failures() {
    let project = TestProject::create("state-assertions");
    let manifest = test_manifest(&project);
    project.write("src/App.ko", "class Token(val value: Int) {}");
    project.write(
        "tests/State.ko",
        r#"
import koven.test.assertNull
import koven.test.assertNotNull
import koven.test.assertOk
import koven.test.assertErr
import koven.test.assertEquals

fun present(): Token? = Token(7)
fun missing(): Token? = null
fun good(): Result<Token, Int> = Ok(Token(8))
fun bad(): Result<Token, Int> = Err(9)
fun testA(): Unit { assertNull(present()) }
fun testB(): Unit { assertNotNull(missing()) }
fun testC(): Unit { assertOk(bad()) }
fun testD(): Unit { assertErr(good()) }
fun testReuse(): Unit {
    val value = present()
    assertNotNull(value)
    val empty = missing()
    assertNull(empty)
    assertNull(empty)
    if (value != null) { assertEquals(7, value.value) }
    val success = good()
    assertOk(success)
    assertOk(success)
    val failure = bad()
    assertErr(failure)
    assertErr(failure)
}
"#,
    );
    let output = run([
        OsStr::new("--message-format=json"),
        OsStr::new("test"),
        OsStr::new("--project"),
        manifest.as_os_str(),
    ]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let events: Vec<Value> = std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(events.len(), 6, "{output:?}");
    for (event, expected) in events.iter().zip(["null", "non-null", "Ok", "Err"]) {
        assert_eq!(event["outcome"], "aborted", "{event}");
        assert!(
            event["stderr"]
                .as_str()
                .unwrap()
                .contains(&format!("assertion failed: expected {expected}\n")),
            "{event}"
        );
    }
    assert_eq!(events[4]["outcome"], "passed");
    assert_eq!(events[5]["failed"], 4);
}
