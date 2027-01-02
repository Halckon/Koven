//! SYS-PROC：`Process.status(program, args)` 与 `ExitStatus` 验收。
use std::{ffi::OsStr, fs};

use super::{TestDirectory, assert_both_native_entries, run};

#[test]
fn process_status_reports_exit_codes_signals_and_errors() {
    let source = r#"
import koven.system.Process
import koven.system.ExitStatus
import koven.io.IoError
import koven.io.IoErrorKind

fun checkOk(label: String, result: Result<ExitStatus, IoError>, wantCode: Int, wantSuccess: Boolean): Unit {
    when (result) {
        is Ok -> {
            val code = result.success.code ?: -1
            if (code != wantCode) { error(label + ": bad code") }
            if (result.success.signal != null) { error(label + ": unexpected signal") }
            if (result.success.isSuccess() != wantSuccess) { error(label + ": bad isSuccess") }
        }
        is Err -> error(label + ": unexpected err " + result.error.description)
    }
}

fun main(): Unit {
    val okArgs = arrayOf<String>()
    checkOk("true", Process.status("/usr/bin/true", okArgs), 0, true)

    val falseArgs = arrayOf<String>()
    checkOk("false", Process.status("/usr/bin/false", falseArgs), 1, false)

    val shArgs = arrayOf<String>("-c", "exit 42")
    checkOk("sh42", Process.status("/bin/sh", shArgs), 42, false)

    val sigArgs = arrayOf<String>("-c", "kill -TERM $$")
    val sigResult = Process.status("/bin/sh", sigArgs)
    when (sigResult) {
        is Ok -> {
            if (sigResult.success.code != null) { error("sig: expected null code") }
            val sig = sigResult.success.signal ?: -1
            if (sig != 15) { error("sig: expected 15") }
            if (sigResult.success.isSuccess()) { error("sig: must not be success") }
        }
        is Err -> error("sig: unexpected err " + sigResult.error.description)
    }

    val pathArgs = arrayOf<String>("-c", "exit 7")
    checkOk("path", Process.status("sh", pathArgs), 7, false)

    val emptyArgs = arrayOf<String>()
    val emptyResult = Process.status("", emptyArgs)
    when (emptyResult) {
        is Ok -> error("empty: expected Err")
        is Err -> {
            if (emptyResult.error.kind != IoErrorKind.InvalidInput) { error("empty: expected InvalidInput") }
        }
    }

    val nulArgs = arrayOf<String>("a\0b")
    val nulResult = Process.status("/bin/sh", nulArgs)
    when (nulResult) {
        is Ok -> error("nul: expected Err")
        is Err -> {
            if (nulResult.error.kind != IoErrorKind.InvalidInput) { error("nul: expected InvalidInput") }
        }
    }

    val missingArgs = arrayOf<String>()
    val missingResult = Process.status("/nonexistent/koven-no-such-program-xyz", missingArgs)
    when (missingResult) {
        is Ok -> error("missing: expected Err")
        is Err -> {
            if (missingResult.error.kind != IoErrorKind.NotFound) { error("missing: expected NotFound") }
        }
    }

    println("sys_process ok")
}
"#;
    assert_both_native_entries(source, b"sys_process ok\n");
}

#[test]
fn process_status_primitive_is_private_to_the_standard_library() {
    let directory = TestDirectory::create();
    let source = directory.join("private_proc.ko");
    fs::write(
        &source,
        "import koven.system.Process\nfun main(): Unit { val bytes = arrayOf<UByte>(0u); val r = processStatus(1, bytes) }\n",
    )
    .unwrap();
    let checked = run([OsStr::new("check"), source.as_os_str()]);
    let stderr = String::from_utf8_lossy(&checked.stderr);
    assert_eq!(checked.status.code(), Some(1), "{checked:?}");
    assert!(stderr.contains("error[L0164]"), "{stderr}");
}
