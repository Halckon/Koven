//! Native fixtures for the per-case deadline, bounded capture and cancellation.

use super::{tests::SIGNAL_TEST, *};
use std::os::unix::process::ExitStatusExt;

fn shell(control: &RunControl, script: &str, timeout: Duration) -> TestRunOutcome {
    control
        .capture_test(Command::new("/bin/sh").args(["-c", script]), timeout)
        .unwrap()
}

#[test]
fn test_exec_uses_requested_cwd_and_an_empty_stdin() {
    let _serial = SIGNAL_TEST.lock().unwrap();
    let control = RunControl::install().unwrap();
    for (executable, expected) in [("/bin/pwd", &b"/\n"[..]), ("/bin/cat", &b""[..])] {
        let TestRunOutcome::Completed {
            output, timed_out, ..
        } = control
            .test_output(
                Path::new(executable),
                Path::new("/"),
                Duration::from_secs(5),
                Path::new("/nonexistent-koven-exit-marker"),
            )
            .unwrap()
        else {
            panic!("expected a completed test")
        };
        assert!(!timed_out);
        assert!(output.status.success());
        assert_eq!(output.stdout, expected);
    }
    assert!(
        control
            .test_output(
                Path::new("/does-not-exist"),
                Path::new("/"),
                Duration::from_secs(5),
                Path::new("/nonexistent-koven-exit-marker"),
            )
            .is_err()
    );
}

#[test]
fn dual_stream_flood_drains_past_each_prefix_without_changing_exit_status() {
    let _serial = SIGNAL_TEST.lock().unwrap();
    let control = RunControl::install().unwrap();
    let script = "(printf out; dd if=/dev/zero bs=65536 count=8 2>/dev/null) & out=$!\n\
                  (printf err; dd if=/dev/zero bs=65536 count=8 2>/dev/null) >&2 & err=$!\n\
                  wait \"$out\" && wait \"$err\" && exit 7; exit 8";
    let TestRunOutcome::Completed {
        output,
        timed_out,
        stdout_truncated,
        stderr_truncated,
        ..
    } = shell(&control, script, Duration::from_secs(5))
    else {
        panic!("expected a completed test")
    };
    assert!(!timed_out);
    assert!(stdout_truncated && stderr_truncated);
    assert_eq!((output.stdout.len(), output.stderr.len()), (65536, 65536));
    assert_eq!(
        (&output.stdout[..3], &output.stderr[..3]),
        (&b"out"[..], &b"err"[..])
    );
    assert_eq!(output.status.code(), Some(7));

    let RunOutcome::Completed(unlimited) = control
        .output(Path::new("/bin/sh"), &["-c".into(), script.into()])
        .unwrap()
    else {
        panic!("expected ordinary run to complete")
    };
    assert_eq!(
        (unlimited.stdout.len(), unlimited.stderr.len()),
        (524291, 524291)
    );
}

#[test]
fn one_byte_overflow_is_independent_and_preserves_actual_signal() {
    let _serial = SIGNAL_TEST.lock().unwrap();
    let control = RunControl::install().unwrap();
    let TestRunOutcome::Completed {
        output,
        timed_out,
        stdout_truncated,
        stderr_truncated,
        ..
    } = shell(
        &control,
        "dd if=/dev/zero bs=65536 count=1 2>/dev/null
        (dd if=/dev/zero bs=65536 count=1 2>/dev/null; printf x) >&2; kill -TERM \"$$\"",
        Duration::from_secs(5),
    )
    else {
        panic!("expected a completed test")
    };
    assert!(!timed_out && !stdout_truncated && stderr_truncated);
    assert_eq!(output.stdout, vec![0; 65536]);
    assert_eq!(output.stderr, vec![0; 65536]);
    assert_eq!(output.status.signal(), Some(libc::SIGTERM));
}

#[test]
fn timeout_reaches_a_pipe_owning_descendant_after_the_leader_exits() {
    let _serial = SIGNAL_TEST.lock().unwrap();
    let control = RunControl::install().unwrap();
    let start = Instant::now();
    let TestRunOutcome::Completed {
        output, timed_out, ..
    } = shell(
        &control,
        "sleep 8 & printf '%s' \"$!\"; exit 13",
        Duration::from_millis(300),
    )
    else {
        panic!("expected a completed test")
    };
    assert!(timed_out);
    assert!(start.elapsed() < Duration::from_secs(6));
    assert_eq!(output.status.code(), Some(13));
    let pid: i32 = String::from_utf8(output.stdout).unwrap().parse().unwrap();
    assert!(!super::closed_pipe_tests::descendant_still_live(pid));

    let TestRunOutcome::Completed {
        output, timed_out, ..
    } = shell(&control, "exec sleep 8", Duration::from_millis(100))
    else {
        panic!("timeout must allow a later case to start")
    };
    assert!(timed_out);
    assert_eq!(output.status.signal(), Some(libc::SIGKILL));
}

#[test]
fn external_interrupt_returns_cancellation_and_blocks_the_next_case() {
    let _serial = SIGNAL_TEST.lock().unwrap();
    let control = RunControl::install().unwrap();
    assert!(matches!(
        shell(
            &control,
            "kill -TERM \"$PPID\"; exec sleep 8",
            Duration::from_secs(5)
        ),
        TestRunOutcome::Cancelled(libc::SIGTERM)
    ));
    assert!(matches!(
        control
            .test_output(
                Path::new("/does-not-exist"),
                Path::new("/"),
                Duration::from_secs(5),
                Path::new("/nonexistent-koven-exit-marker"),
            )
            .unwrap(),
        TestRunOutcome::Cancelled(libc::SIGTERM)
    ));
}

/// SPEC-0969：只有子进程在私有路径上留下标记才记为主动退出；退出码 0 与非零都不影响该判定，
/// 没有留下标记的退出 0 仍是普通完成。
#[test]
fn exit_marker_is_reported_independently_of_the_exit_status() {
    use std::os::unix::fs::PermissionsExt;
    let _serial = SIGNAL_TEST.lock().unwrap();
    let control = RunControl::install().unwrap();
    let directory = std::env::temp_dir().join(format!("koven-exit-marker-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let marker = directory.join("exited");
    let script = directory.join("case.sh");
    let variable = lang_codegen::TEST_EXIT_MARKER_VARIABLE;
    for (body, expected_exited, expected_code) in [
        (format!("touch \"${variable}\"; exit 0"), true, 0),
        (format!("touch \"${variable}\"; exit 3"), true, 3),
        ("exit 0".to_owned(), false, 0),
    ] {
        let _ = std::fs::remove_file(&marker);
        std::fs::write(&script, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
        let TestRunOutcome::Completed { output, exited, .. } = control
            .test_output(&script, Path::new("/"), Duration::from_secs(5), &marker)
            .unwrap()
        else {
            panic!("expected a completed test")
        };
        assert_eq!(exited, expected_exited, "{body}");
        assert_eq!(output.status.code(), Some(expected_code), "{body}");
    }
    std::fs::remove_dir_all(&directory).unwrap();
}
