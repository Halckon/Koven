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

fn member_graph() -> TestProject {
    let tree = TestProject::create("test-member-graph");
    tree.write(
        "project.toml",
        "schema='koven.project'\nversion=1\n[workspace]\nmembers=['app','lib','leaf']\n",
    );
    // The app's test root has the same spelling as the library's production root.
    // Neither a missing test directory nor invalid test bytes in dependencies are inputs.
    for (name, roots) in [
        (
            "app",
            "source-roots=['src']\ntest-roots=['tests']\n[dependencies]\nlib={path='../lib'}",
        ),
        (
            "lib",
            "source-roots=['tests']\ntest-roots=['broken']\n[dependencies]\nleaf={path='../leaf'}",
        ),
        ("leaf", "source-roots=['base']\ntest-roots=['src']"),
    ] {
        tree.write(
            &format!("{name}/project.toml"),
            &format!("schema='koven.project'\nversion=1\n[project]\nname='{name}'\nlanguage-version='1'\n{roots}\n"),
        );
    }
    tree.write(
        "leaf/base/leaf/Base.ko",
        "package leaf\npublic fun base(): Int = 6",
    );
    tree.write("lib/broken/Bad.ko", "");
    fs::write(tree.join("lib/broken/Bad.ko"), [0xff]).unwrap();
    tree.write(
        "lib/tests/lib/Lib.ko",
        "package lib\nimport leaf.base\npublic fun value(): Int = base()\ninternal fun secret(): Int = 0\nfun testDecoy(): Unit {}",
    );
    tree.write(
        "app/src/app/App.ko",
        "package app\ninternal fun localValue(): Int = 1\nfun testProduction(): Unit {}",
    );
    tree.write(
        "app/tests/app/Suite.ko",
        r#"package app
import lib.value
import koven.io.File
import koven.test.assertEquals
fun testMember(): Unit {
    assertEquals(7, value() + localValue())
    val written = File.writeText("marker.txt", "member")
}
fun testOther(): Unit {}"#,
    );
    tree
}

fn member_test(tree: &TestProject, selector: &[&str], options: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .current_dir(tree.path())
        .args(["--message-format=json", "test"])
        .args(selector)
        .args(options)
        .output()
        .unwrap()
}

const APP: &[&str] = &["--workspace", "project.toml", "--member", "app"];

#[test]
fn member_tests_keep_unread_dependency_test_roots_protected_in_production() {
    let tree = member_graph();
    let manifest = tree.join("app/project.toml");
    tree.write("app/src/app/Main.ko", "package app\nfun main(): Unit {}");
    let check = run([
        OsStr::new("check"),
        OsStr::new("--project"),
        manifest.as_os_str(),
    ]);
    assert!(check.status.success(), "{check:?}");
    let blocked = tree.join("lib/broken/Generated.ko");
    let output = project_build(&manifest, "app.main", &blocked, None);
    assert!(!output.status.success() && !blocked.exists(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("next source discovery"),
        "{output:?}"
    );
}

#[test]
fn member_tests_select_only_owned_tests_and_run_from_the_selected_project() {
    let tree = member_graph();
    for selector in [APP, &["--project", "app/project.toml"]] {
        for list in [true, false] {
            let options: &[&str] = if list {
                &["--list"]
            } else {
                &["--filter", "app.testMember"]
            };
            let output = member_test(&tree, selector, options);
            assert!(
                output.status.success() && output.stderr.is_empty(),
                "{output:?}"
            );
            let rows: Vec<Value> = std::str::from_utf8(&output.stdout)
                .unwrap()
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
            assert_eq!(rows.len(), if list { 3 } else { 2 }, "{rows:?}");
            for row in &rows {
                assert_eq!(row["schema"], "koven.test-event");
                assert_eq!(row["version"], 1);
            }
            assert_eq!(rows[0]["name"], "app.testMember");
            assert_eq!(
                rows[0]["location"],
                serde_json::json!({"path":"tests/app/Suite.ko","line":5,"column":5})
            );
            let summary = rows.last().unwrap();
            assert_eq!(summary["event"], "summary");
            if list {
                assert_eq!(rows[0]["event"], "listed");
                assert_eq!(rows[1]["name"], "app.testOther");
                assert_eq!(summary["selected"], 2);
                assert!(!tree.join("app/marker.txt").exists());
            } else {
                assert_eq!(rows[0]["event"], "test");
                assert_eq!(rows[0]["outcome"], "passed");
                assert_eq!(summary["passed"], 1);
                assert_eq!(summary["filtered_out"], 1);
                let marker = tree.join("app/marker.txt");
                assert_eq!(fs::read_to_string(&marker).unwrap(), "member");
                fs::remove_file(marker).unwrap();
            }
        }
    }
}

#[test]
fn member_tests_keep_graph_visibility_and_qualified_diagnostic_paths() {
    let tree = member_graph();
    for (target, code) in [("lib.secret", "L0149"), ("leaf.base", "L0174")] {
        tree.write(
            "app/tests/app/Suite.ko",
            &format!("package app\nimport {target}\nfun testBad(): Unit {{}}"),
        );
        let output = member_test(&tree, APP, &["--list"]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty());
        assert!(
            std::str::from_utf8(&output.stderr)
                .unwrap()
                .lines()
                .map(|line| serde_json::from_str::<Value>(line).unwrap())
                .any(|d| d["code"] == code && d["primary"]["source"] == "app:tests/app/Suite.ko"),
            "{output:?}"
        );
    }
}

#[test]
fn member_tests_require_an_unambiguous_selection_and_allow_a_mixed_root() {
    let tree = member_graph();
    for selector in [
        &["--project", "project.toml"][..],
        &["--workspace", "project.toml"],
        &["--workspace", "project.toml", "--member", "absent"],
        &["--project", "app/project.toml", "--member", "app"],
        &[
            "--workspace",
            "project.toml",
            "--member",
            "app",
            "--member",
            "lib",
        ],
        &[
            "--workspace",
            "project.toml",
            "--member",
            "app",
            "--project",
            "app/project.toml",
        ],
    ] {
        let output = member_test(&tree, selector, &["--list"]);
        assert_eq!(output.status.code(), Some(2), "{selector:?} {output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
    }

    let manifest = test_manifest(&tree);
    let base = fs::read_to_string(&manifest).unwrap();
    fs::write(manifest, format!("{base}\n[workspace]\nmembers=['app']\n")).unwrap();
    tree.write("src/Main.ko", "fun root(): Unit {}");
    tree.write("tests/Suite.ko", "fun testRoot(): Unit { root() }");
    for selector in [
        &["--project", "project.toml"][..],
        &["--workspace", "project.toml", "--member", "cli-project"],
    ] {
        let output = member_test(&tree, selector, &["--list"]);
        assert!(output.status.success(), "{output:?}");
        let text = std::str::from_utf8(&output.stdout).unwrap();
        assert_eq!(text.lines().count(), 2, "{text}");
        assert_eq!(
            serde_json::from_str::<Value>(text.lines().next().unwrap()).unwrap()["name"],
            "testRoot"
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

#[test]
fn not_equals_and_default_bool_assertions_cover_pass_and_failure_messages() {
    let project = TestProject::create("not-equals-assertions");
    let manifest = test_manifest(&project);
    project.write("src/App.ko", "internal fun value(): Int = 7");
    project.write(
        "tests/NotEquals.ko",
        r#"
import koven.test.assertNotEquals
import koven.test.assertNotEqualValues
import koven.test.assertTrue
import koven.test.assertFalse

fun testPass(): Unit {
    assertNotEquals(1, 2)
    assertNotEquals("a", "b")
    assertNotEquals(10L, 20L)
    assertNotEquals(true, false)
    assertNotEquals('a', 'b')
    assertTrue(true)
    assertFalse(false)
    assertNotEqualValues(1, value(), "must differ")
}
fun testIntEq(): Unit { assertNotEquals(7, value()) }
fun testLongEq(): Unit { assertNotEquals(3L, 3L) }
fun testStringEq(): Unit { assertNotEquals("same", "same") }
fun testCharEq(): Unit { assertNotEquals('甲', '甲') }
fun testBoolTrueEq(): Unit { assertNotEquals(true, true) }
fun testBoolFalseEq(): Unit { assertNotEquals(false, false) }
fun testDefaultTrue(): Unit { assertTrue(false) }
fun testDefaultFalse(): Unit { assertFalse(true) }
fun testValuesEq(): Unit { assertNotEqualValues(7, value(), "equal 7") }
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
        ("testIntEq", "unexpected equal Int: 7"),
        ("testLongEq", "unexpected equal Long: 3"),
        ("testStringEq", "unexpected equal String: same"),
        ("testCharEq", "unexpected equal Char: 甲"),
        ("testBoolTrueEq", "unexpected true"),
        ("testBoolFalseEq", "unexpected false"),
        ("testDefaultTrue", "expected true"),
        ("testDefaultFalse", "expected false"),
        ("testValuesEq", "equal 7"),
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
    let summary = events.last().unwrap();
    assert_eq!(summary["passed"], 1);
    assert_eq!(summary["failed"], 9);
}
