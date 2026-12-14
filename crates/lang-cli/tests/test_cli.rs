//! User-facing project tests, through the shipped CLI and native executable.
#[path = "test_cli/discovery.rs"]
mod discovery;
#[path = "test_cli/example.rs"]
mod example;
#[path = "test_cli/supervision.rs"]
mod supervision;

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

use serde_json::Value;

const MANIFEST: &str = "schema = \"koven.project\"\nversion = 1\n[project]\nname = \"counter\"\nlanguage-version = \"1\"\nsource-roots = [\"src\"]\ntest-roots = [\"tests\"]\n";
static NEXT: AtomicU64 = AtomicU64::new(0);

struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "koven-test-cli-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let p = Self(root);
        p.write("project.toml", MANIFEST);
        p.write(
            "src/counter/model.ko",
            "package counter\ninternal fun count(): Int = 7\n",
        );
        p.write("tests/counter/sample.ko", "package counter\n");
        p
    }
    fn write(&self, relative: &str, text: &str) {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fn run(&self, extra: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_kovenc"))
            .args(["--message-format=json", "test", "--project"])
            .arg(self.0.join("project.toml"))
            .args(extra)
            .output()
            .unwrap()
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn events(output: &Output, code: i32) -> Vec<Value> {
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .map(|line| {
            let event: Value = serde_json::from_str(line).unwrap();
            assert_eq!(event["schema"], "koven.test-event");
            assert_eq!(event["version"], 1);
            event
        })
        .collect()
}
#[test]
fn listing_filters_test_roots_and_executes_the_exact_declaration() {
    let p = Project::new();
    p.write("src/counter/overload.ko","package counter\nfun testA(args: Array<String>): Unit { println(\"wrong\") }\nfun testProduction(): Unit {}");
    p.write("tests/counter/sample.ko","package counter\nfun testB(): Unit {}\ninternal fun testA(): Unit { println(\"${count()}\") }\nfun testament(): Unit {}");
    let list = events(&p.run(&["--list"]), 0);
    assert_eq!(list.len(), 3);
    assert_eq!(list[0]["name"], "counter.testA");
    assert_eq!(
        list[0]["location"],
        serde_json::json!({"path":"tests/counter/sample.ko","line":3,"column":14})
    );
    assert_eq!(list[1]["name"], "counter.testB");
    assert_eq!(list[2]["not_run"], 2);
    let run = events(&p.run(&["--filter", "testA"]), 0);
    assert_eq!(run[0]["stdout"], "7\n");
    assert_eq!(run[1]["filtered_out"], 1);
    assert_eq!(run[1]["passed"], 1);
}
#[test]
fn empty_selection_and_invalid_unselected_candidates_are_distinct() {
    let p = Project::new();
    assert_eq!(events(&p.run(&[]), 1)[0]["status"], "no-tests");
    assert_eq!(events(&p.run(&["--list"]), 0)[0]["status"], "listed");
    p.write(
        "tests/counter/sample.ko",
        "package counter\nprivate fun testHidden(): Unit {}\nfun testOkay(): Unit {}",
    );
    let bad = p.run(&["--filter", "testOkay", "--list"]);
    assert_eq!(bad.status.code(), Some(2), "{bad:?}");
    assert!(bad.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&bad.stderr).contains("testHidden"),
        "{bad:?}"
    );
}
#[test]
fn abort_and_returned_error_are_isolated_and_do_not_swallow_later_tests() {
    let p = Project::new();
    p.write("tests/counter/sample.ko", "package counter\nimport koven.test.assertEquals\nfun testAbort(): Unit { assertEquals(1, count()) }\nfun testErr(): Result<Unit, String> { return Err(\"error detail\") }\nfun testPass(): Unit { assertEquals(7, count()) }");
    let rows = events(&p.run(&[]), 1);
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0]["outcome"], "aborted");
    assert_eq!(rows[0]["signal"], libc::SIGABRT);
    assert!(
        rows[0]["stderr"]
            .as_str()
            .unwrap()
            .contains("expected 1, actual 7")
    );
    assert_eq!(rows[1]["outcome"], "returned-error");
    assert_eq!(rows[1]["stderr"], "error: error detail\n");
    assert_eq!(rows[2]["outcome"], "passed");
    assert_eq!(rows[3]["failed"], 2);
    assert_eq!(rows[3]["not_run"], 0);
}

#[test]
fn nonempty_filters_are_literal_and_usage_errors_produce_no_events() {
    let p = Project::new();
    assert_eq!(
        events(&p.run(&["--filter", "--literal", "--list"]), 0)[0]["status"],
        "listed"
    );
    for arguments in [
        &["--test-timeout", "0"][..],
        &["--list", "--list"],
        &["--filter", ""],
        &["--test-timeout", "-1"],
        &["--test-timeout", "18446744073709551616"],
        &["--unknown"],
    ] {
        let output = p.run(arguments);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(
            output.stdout.is_empty() && String::from_utf8_lossy(&output.stderr).contains("usage:")
        );
    }
}

#[test]
fn later_cases_use_the_discovered_snapshot_and_ignore_forged_error_output() {
    let project = Project::new();
    project.write(
        "tests/counter/sample.ko",
        r#"package counter
import koven.io.File
import koven.io.stderr

fun testChange(): Unit {
    val changed = File.writeText("src/counter/model.ko", "invalid source")
    val written = stderr.write("error: forged")
}

fun testObserve(): Unit { println("${count()}") }
"#,
    );
    let output = project.run(&[]);
    let rows = events(&output, 0);
    assert!(output.stderr.is_empty());
    assert_eq!(
        fs::read_to_string(project.0.join("src/counter/model.ko")).unwrap(),
        "invalid source"
    );
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["name"], "counter.testChange");
    assert_eq!(rows[0]["stderr"], "error: forged");
    assert_eq!(rows[0]["outcome"], "passed");
    assert!(rows[1]["duration_ms"].is_u64());
    assert_eq!(
        rows[1],
        serde_json::json!({
            "schema": "koven.test-event", "version": 1, "event": "test",
            "name": "counter.testObserve",
            "location": {"path": "tests/counter/sample.ko", "line": 10, "column": 5},
            "outcome": "passed", "duration_ms": rows[1]["duration_ms"],
            "exit_code": 0, "signal": null, "timeout_seconds": null,
            "stdout": "7\n", "stderr": "", "stdout_truncated": false, "stderr_truncated": false
        })
    );
    assert_eq!(
        rows[2],
        serde_json::json!({
            "schema": "koven.test-event", "version": 1, "event": "summary",
            "mode": "run", "status": "passed", "selected": 2, "filtered_out": 0,
            "passed": 2, "failed": 0, "not_run": 0
        })
    );
}

#[test]
fn json_reports_truncation_only_for_the_stream_exceeding_the_byte_limit() {
    let project = Project::new();
    project.write(
        "tests/counter/sample.ko",
        r#"package counter
import koven.io.stdout
import koven.io.stderr

fun testStreams(): Unit {
    var i = 0
    while (i < 4096) {
        val out = stdout.write("0123456789abcdef")
        val err = stderr.write("fedcba9876543210")
        i = i + 1
    }
    val excess = stderr.write("!")
}
"#,
    );
    let output = project.run(&[]);
    let rows = events(&output, 0);
    assert!(output.stderr.is_empty());
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["stdout_truncated"], false);
    assert_eq!(rows[0]["stderr_truncated"], true);
    assert_eq!(rows[0]["stdout"], "0123456789abcdef".repeat(4096));
    assert_eq!(rows[0]["stderr"], "fedcba9876543210".repeat(4096));
    assert_eq!(rows[1]["passed"], 1);
}

#[test]
fn timeout_has_its_own_outcome_and_later_test_still_executes() {
    let p = Project::new();
    p.write("tests/counter/sample.ko","package counter\nfun testForever(): Unit { while (true) { } }\nfun testLater(): Unit { while (true) {} }");
    let run = events(&p.run(&["--test-timeout", "1"]), 1);
    assert_eq!(run.len(), 3);
    assert_eq!(run[0]["outcome"], "timeout");
    assert_eq!(run[0]["timeout_seconds"], 1);
    assert_eq!(run[0]["signal"], libc::SIGKILL);
    assert_eq!(run[1]["name"], "counter.testLater");
    assert_eq!(run[1]["outcome"], "timeout");
    assert_eq!(run[2]["failed"], 2);
    assert_eq!(run[2]["not_run"], 0);
}

#[test]
fn test_timings_require_an_instrumented_build_and_explicit_opt_in() {
    let p = Project::new();
    p.write(
        "tests/counter/sample.ko",
        "package counter\nfun testA(): Unit {}\nfun testB(): Unit {}\n",
    );
    let ordinary = Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .env_remove("KOVENC_TEST_TIMINGS")
        .args(["--message-format=json", "test", "--list", "--project"])
        .arg(p.0.join("project.toml"))
        .output()
        .unwrap();
    assert_eq!(events(&ordinary, 0).len(), 3);
    assert!(ordinary.stderr.is_empty(), "{ordinary:?}");
    for list in [true, false] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_kovenc"));
        cmd.env("KOVENC_TEST_TIMINGS", "1")
            .args(["--message-format=json", "test", "--project"])
            .arg(p.0.join("project.toml"));
        if list {
            cmd.arg("--list");
        }
        let output = cmd.output().unwrap();
        assert_eq!(events(&output, 0).len(), 3);
        if cfg!(feature = "test-timings") {
            let data: Value = serde_json::from_slice(&output.stderr).unwrap();
            assert_eq!(data["schema"], "koven.test-timings/1");
            let stages = &data["stages"];
            for key in ["prepare", "discover"] {
                assert_eq!(stages[key]["count"], 1);
            }
            assert_eq!(stages["recheck"]["count"], 0);
            assert_eq!(stages["recheck"]["ns"], 0);
            for key in ["entry", "emit", "link", "run"] {
                assert_eq!(stages[key]["count"], if list { 0 } else { 2 }, "{key}");
                assert!(stages[key]["ns"].is_u64());
            }
        } else {
            assert!(output.stderr.is_empty());
        }
    }
}
