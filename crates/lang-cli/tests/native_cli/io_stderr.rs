//! SPEC-0878：无库缓冲的 stderr，与 stdout 合同对称。
use std::{ffi::OsStr, fs, process::Stdio};

use super::{TestDirectory, assert_both_native_streams, bounded_iteration_run, run};

#[test]
fn stderr_preserves_binary_text_and_each_stream_order_in_both_entries() {
    assert_both_native_streams(
        r#"
import koven.io.stderr
import koven.io.stdout

fun body(): String {
    println("evaluated")
    return "中\0é"
}

fun main(): Unit {
    println("before")
    val first = stderr.write("first|")
    when (first) {
        is Ok -> {}
        is Err -> error("stderr write must succeed")
    }
    val written = stderr.write(body())
    when (written) {
        is Ok -> {}
        is Err -> error("stderr write must succeed")
    }
    val empty = stderr.write("")
    when (empty) {
        is Ok -> {}
        is Err -> error("empty write must succeed")
    }
    val flushed = stderr.flush()
    when (flushed) {
        is Ok -> {}
        is Err -> error("flush must succeed")
    }
    val out = stdout.write("out|")
    when (out) {
        is Ok -> {}
        is Err -> error("stdout write must succeed")
    }
    println("after")
}
"#,
        "before\nevaluated\nout|after\n".as_bytes(),
        "first|中\0é".as_bytes(),
    );
}

#[test]
fn stderr_returns_an_error_for_broken_pipe_in_both_entries() {
    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).unwrap();
    let source = directory.join("src/main.ko");
    let manifest = directory.join("project.toml");
    // stderr 已断开，结果改由 stdout 报告；main 正常返回说明断管后程序继续运行。
    fs::write(
        &source,
        r#"
import koven.io.IoError
import koven.io.IoErrorKind
import koven.io.stderr

fun absent(path: String?): Boolean = path == null

fun expected(err: IoError, operation: String): Boolean {
    return err.kind == IoErrorKind.Other && err.operation == operation && absent(err.path)
}

fun main(): Unit {
    val empty = stderr.write("")
    when (empty) {
        is Ok -> {}
        is Err -> println("empty write failed")
    }
    val bytes = Array<UByte>(1) { i -> 255u }
    val zero = stderr.writeBytes(Array<UByte>(0) { i -> 0u })
    if (zero is Err) error("empty byte write failed")
    val raw = stderr.writeBytes(bytes)
    when (raw) {
        is Ok -> error("writeBytes succeeded on a broken pipe")
        is Err -> {
            if (!expected(raw.error, "stderr.writeBytes")) error("wrong byte error metadata")
        }
    }
    if (bytes[0] != 255u) error("failed write changed bytes")
    val written = stderr.write("broken pipe")
    when (written) {
        is Ok -> println("broken pipe unexpectedly succeeded")
        is Err -> {
            if (expected(written.error, "stderr.write")) {
                println("observed stderr error")
            } else {
                println("incorrect stderr error metadata")
            }
        }
    }
    println("continued")
}
"#,
    )
    .unwrap();
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"stderr\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();

    for entry in ["single", "project"] {
        let executable = directory.join(entry);
        let built = if entry == "single" {
            run([
                OsStr::new("build"),
                source.as_os_str(),
                OsStr::new("-o"),
                executable.as_os_str(),
            ])
        } else {
            run([
                OsStr::new("build"),
                OsStr::new("--project"),
                manifest.as_os_str(),
                OsStr::new("--entry"),
                OsStr::new("main"),
                OsStr::new("-o"),
                executable.as_os_str(),
            ])
        };
        assert!(built.status.success(), "{entry}: {built:?}");
        let (reader, writer) = std::io::pipe().expect("stderr pipe");
        drop(reader);

        let result = bounded_iteration_run::run_with_streams(
            &executable,
            Stdio::piped(),
            Stdio::from(writer),
        );
        assert_eq!(result.status.code(), Some(0), "{entry}: {result:?}");
        assert_eq!(
            result.stdout, b"observed stderr error\ncontinued\n",
            "{entry}"
        );
    }
}
