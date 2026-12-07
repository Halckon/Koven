use std::{ffi::OsStr, fs, process::Stdio};

use super::{TestDirectory, assert_both_native_entries, bounded_iteration_run, run};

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

fun expected(err: IoError): Boolean {
    return err.kind == IoErrorKind.Other && err.operation == "stdout.write" && absent(err.path)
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
    val written = stdout.write("broken pipe")
    when (written) {
        is Ok -> return Err("broken pipe unexpectedly succeeded")
        is Err -> {
            if (expected(written.error)) { return Err("observed stdout error") }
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
