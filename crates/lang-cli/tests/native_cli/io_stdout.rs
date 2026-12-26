use std::{ffi::OsStr, fs, process::Stdio};

use super::{
    TestDirectory, assert_both_native_entries, assert_both_native_streams, bounded_iteration_run,
    run,
};

#[test]
fn stdout_preserves_binary_text_and_println_order_in_both_entries() {
    assert_both_native_entries(
        r#"
import koven.io.stdout

fun body(): String {
    println("evaluated")
    return "中\0é"
}

fun main(): Unit {
    println("before")
    val writeResult = stdout.write(body())
    when (writeResult) {
        is Ok -> {}
        is Err -> error("write must succeed")
    }
    val empty = stdout.write("")
    when (empty) {
        is Ok -> {}
        is Err -> error("empty write must succeed")
    }
    val flushed = stdout.flush()
    when (flushed) {
        is Ok -> {}
        is Err -> error("flush must succeed")
    }
    println("after")
}
"#,
        "before\nevaluated\n中\0éafter\n".as_bytes(),
    );
}

#[test]
fn stdout_returns_an_error_for_broken_pipe_in_both_entries() {
    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).unwrap();
    let source = directory.join("src/main.ko");
    let manifest = directory.join("project.toml");
    fs::write(
        &source,
        r#"
import koven.io.IoError
import koven.io.IoErrorKind
import koven.io.stdout

fun absent(path: String?): Boolean = path == null

fun expected(err: IoError, operation: String): Boolean {
    return err.kind == IoErrorKind.Other && err.operation == operation && absent(err.path)
}

fun main(): Result<Unit, String> {
    val empty = stdout.write("")
    when (empty) {
        is Ok -> {}
        is Err -> return Err("empty write failed")
    }
    val flushed = stdout.flush()
    when (flushed) {
        is Ok -> {}
        is Err -> return Err("flush failed")
    }
    val bytes = Array<UByte>(1) { i -> 255u }
    val zero = stdout.writeBytes(Array<UByte>(0) { i -> 0u })
    if (zero is Err) error("empty byte write failed")
    val raw = stdout.writeBytes(bytes)
    when (raw) {
        is Ok -> error("writeBytes succeeded on a broken pipe")
        is Err -> {
            if (!expected(raw.error, "stdout.writeBytes")) error("wrong byte error metadata")
        }
    }
    if (bytes[0] != 255u) error("failed write changed bytes")
    val written = stdout.write("broken pipe")
    when (written) {
        is Ok -> return Err("broken pipe unexpectedly succeeded")
        is Err -> {
            if (expected(written.error, "stdout.write")) { return Err("observed stdout error") }
            return Err("incorrect stdout error metadata")
        }
    }
}
"#,
    )
    .unwrap();
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"stdout\"\nsource-roots = [\"src\"]\n",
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
        let (reader, writer) = std::io::pipe().expect("stdout pipe");
        drop(reader);

        let result = bounded_iteration_run::run_with_stdout(&executable, Stdio::from(writer));
        assert_eq!(result.status.code(), Some(1), "{entry}: {result:?}");
        assert_eq!(result.stderr, b"error: observed stdout error\n", "{entry}");
    }
}

#[test]
fn standard_streams_borrow_all_byte_values_without_utf8_conversion() {
    let bytes: Vec<u8> = (0..=255).collect();
    assert_both_native_streams(
        r#"
import koven.io.*
fun main(): Result<Unit, IoError> {
    val bytes = Array<UByte>(256) { i -> i.toUByte() }
    stdout.write("before")?
    stdout.writeBytes(bytes)?
    stderr.writeBytes(bytes)?
    stderr.write("after")?
    return stdout.writeBytes(bytes)
}
"#,
        &[b"before".as_slice(), &bytes, &bytes].concat(),
        &[bytes.as_slice(), b"after"].concat(),
    );
}

#[test]
fn byte_only_writes_link_each_stream_and_end_the_shared_loan() {
    let source = r#"
import koven.io.*
fun main(): Result<Unit, IoError> {
    var bytes = Array<UByte>(2) { i -> i.toUByte() }
    STREAM.writeBytes(bytes)?
    bytes[0] = 255u
    return STREAM.writeBytes(bytes)
}
"#;
    let expected = &[0, 1, 255, 1];
    assert_both_native_streams(&source.replace("STREAM", "stdout"), expected, b"");
    assert_both_native_streams(&source.replace("STREAM", "stderr"), b"", expected);
}

#[test]
fn byte_writes_require_the_imported_object_and_unsigned_array() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    for (imports, expression, code) in [
        (
            "",
            "stdout.writeBytes(Array<UByte>(0) { i -> 0u })",
            "L0080",
        ),
        ("import koven.io.*", "stdout.writeBytes(\"text\")", "L0084"),
        (
            "import koven.io.*",
            "stderr.writeBytes(Array<Byte>(2) { i -> i.toByte() })",
            "L0084",
        ),
    ] {
        fs::write(
            &source,
            format!("{imports}\nfun main(): Unit {{ val bad = {expression} }}\n"),
        )
        .unwrap();
        let result = run([OsStr::new("check"), source.as_os_str()]);
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert_eq!(result.status.code(), Some(1), "{expression}: {stderr}");
        assert!(stderr.contains(code), "{expression}: {stderr}");
    }
}
