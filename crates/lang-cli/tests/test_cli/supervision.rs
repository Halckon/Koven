//! SIGTERM during a native case must preserve earlier events and clean its artifacts.

use super::{Project, events};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[test]
fn interrupted_case_keeps_prior_event_skips_next_case_and_cleans_tmpdir() {
    let project = Project::new();
    project.write(
        "tests/counter/sample.ko",
        r#"package counter
import koven.io.File

fun testACompleted(): Unit { println("first") }

fun testBRunning(): Unit {
    val ready = File.writeText("running", "ready")
    while (true) {
        val manifest = File.readText("project.toml", 4096)
        when (manifest) {
            is Ok -> {}
            is Err -> return
        }
    }
}

fun testCMustNotStart(): Unit {
    val unexpected = File.writeText("unexpected", "started")
}
"#,
    );
    let tmp = project.0.join("tmp");
    fs::create_dir(&tmp).unwrap();
    // The host linker may also write to TMPDIR (e.g. xcrun_db on macOS).
    let unrelated = tmp.join("host-cache");
    fs::write(&unrelated, "keep").unwrap();
    let run_entries = || {
        fs::read_dir(&tmp)
            .unwrap()
            .map(|entry| entry.unwrap())
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("koven-"))
    };
    let mut cli = Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .args([
            "--message-format=json",
            "test",
            "--project",
            "project.toml",
            "--test-timeout",
            "120",
        ])
        .env("TMPDIR", &tmp)
        .current_dir(&project.0)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    // The second case creates the marker only after native code starts. Removing
    // the fixture manifest also lets it exit if the supervisor itself regresses.
    let marker = project.0.join("running");
    let by = Instant::now() + Duration::from_secs(120);
    while !marker.is_file() && cli.try_wait().unwrap().is_none() && Instant::now() < by {
        thread::sleep(Duration::from_millis(20));
    }
    let ready = marker.is_file();
    let staging: Vec<_> = run_entries()
        .map(|entry| {
            (
                entry.path().join("test").is_file(),
                entry.metadata().unwrap().permissions().mode() & 0o777,
            )
        })
        .collect();
    if cli.try_wait().unwrap().is_none() {
        let delivered = Command::new("kill")
            .arg("-TERM")
            .arg(cli.id().to_string())
            .status()
            .unwrap();
        assert!(delivered.success());
    }
    let by = Instant::now() + Duration::from_secs(20);
    while cli.try_wait().unwrap().is_none() && Instant::now() < by {
        thread::sleep(Duration::from_millis(20));
    }
    if cli.try_wait().unwrap().is_none() {
        cli.kill().unwrap();
    }
    let output = cli.wait_with_output().unwrap();
    assert!(ready, "native second case did not start: {output:?}");
    assert_eq!(
        staging,
        [(true, 0o700)],
        "expected the active case's private directory"
    );
    let rows = events(&output, 128 + libc::SIGTERM);
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(rows[0]["event"], "test");
    assert_eq!(rows[0]["name"], "counter.testACompleted");
    assert_eq!(rows[0]["outcome"], "passed");
    assert_eq!(rows[0]["stdout"], "first\n");
    assert_eq!(
        rows[1],
        serde_json::json!({
            "schema": "koven.test-event", "version": 1, "event": "summary",
            "mode": "run", "status": "interrupted", "selected": 3, "filtered_out": 0,
            "passed": 1, "failed": 0, "not_run": 2
        })
    );
    assert!(
        !project.0.join("unexpected").exists(),
        "third native case ran"
    );
    assert_eq!(
        run_entries().count(),
        0,
        "private artifacts survived CLI exit"
    );
    assert_eq!(fs::read_to_string(unrelated).unwrap(), "keep");
}

/// SPEC-0969：测试中调用 `exitProcess` 记为 exited，不看退出码：`exitProcess(0)` 不算通过，
/// `exitProcess(1)` 也不冒充 Result 入口的 returned-error；正常返回仍为 passed。
#[test]
fn exit_process_is_exited_regardless_of_status() {
    let p = Project::new();
    p.write(
        "tests/counter/sample.ko",
        "package counter\nimport koven.system.exitProcess\nfun testExitOne(): Result<Unit, String> { exitProcess(1) }\nfun testExitZero(): Unit {\n    println(\"before\")\n    exitProcess(0)\n}\nfun testPass(): Unit {}\nfun testReturnedError(): Result<Unit, String> { return Err(\"plain\") }",
    );
    let rows = events(&p.run(&[]), 1);
    assert_eq!(rows.len(), 5, "{rows:?}");
    assert_eq!(rows[0]["outcome"], "exited");
    assert_eq!(rows[0]["exit_code"], 1);
    assert_eq!(rows[1]["outcome"], "exited");
    assert_eq!(rows[1]["exit_code"], 0);
    assert_eq!(rows[1]["stdout"], "before\n");
    assert_eq!(rows[2]["outcome"], "passed");
    assert_eq!(rows[3]["outcome"], "returned-error");
    assert_eq!(rows[4]["failed"], 3);
    assert_eq!(rows[4]["passed"], 1);
    let human = Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .args(["test", "--project"])
        .arg(p.0.join("project.toml"))
        .args(["--filter", "testExitZero"])
        .output()
        .unwrap();
    assert_eq!(human.status.code(), Some(1), "{human:?}");
    assert!(
        String::from_utf8_lossy(&human.stdout).contains("FAILED (exited,"),
        "{human:?}"
    );
}
