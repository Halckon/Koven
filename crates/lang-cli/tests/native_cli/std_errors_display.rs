use std::{ffi::OsStr, fs, process::Command};

use super::{TestDirectory, assert_both_native_entries, run};

fn assert_result_main_err_stderr(source_text: &str, expected_stderr: &str) {
    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).unwrap();
    let source = directory.join("src/main.ko");
    let manifest = directory.join("project.toml");
    fs::write(&source, source_text).unwrap();
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"err_display\"\nsource-roots = [\"src\"]\n",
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
        assert!(
            built.status.success(),
            "build ({entry}) failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&built.stdout),
            String::from_utf8_lossy(&built.stderr),
        );
        let output = Command::new(&executable).output().unwrap();
        assert_eq!(output.status.code(), Some(1), "entry={entry}");
        assert!(output.stdout.is_empty(), "entry={entry}");
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            expected_stderr,
            "entry={entry}"
        );
    }
}

#[test]
fn std_errors_implement_display_and_format_deterministically() {
    assert_both_native_entries(
        r#"
import koven.io.IoError
import koven.io.IoErrorKind
import koven.io.IoErrorReason
import koven.text.ParseError
import koven.text.TextError

fun <T : Display> render(value: T): String = value.toString()

fun main(): Unit {
    val ioNoPath = IoError(IoErrorKind.Other, "stdout.write", null, "broken pipe", IoErrorReason.Unspecified)
    val ioWithPath = IoError(IoErrorKind.InvalidInput, "Path.join", "bad/child", "invalid child", IoErrorReason.Unspecified)
    println(render(ioNoPath))
    println(render(ioWithPath))
    println(render(TextError.InvalidUtf8(3)))
    println(render(TextError.InvalidRange))
    println(render(TextError.NotScalarBoundary))
    println(render(TextError.EmptySeparator))
    println(render(ParseError.InvalidDigit(2)))
    println(render(ParseError.MissingDigits))
    println(render(ParseError.OutOfRange))
}
"#,
        concat!(
            "stdout.write: broken pipe\n",
            "Path.join: invalid child\n",
            "invalid UTF-8 at byte 3\n",
            "invalid byte range\n",
            "byte offset is not on a scalar boundary\n",
            "separator must not be empty\n",
            "invalid digit at byte 2\n",
            "missing digits\n",
            "integer out of range\n",
        )
        .as_bytes(),
    );
}

#[test]
fn main_result_accepts_io_error_directly() {
    let empty_dir = TestDirectory::create();
    let missing = empty_dir.join("missing.txt");
    let missing = missing.to_str().expect("UTF-8 test path");
    let source = format!(
        r#"
import koven.io.File
import koven.io.IoError

fun done(): Unit {{}}

// 直接对 `File.readText(...)` 用 `?` 在 refine 仍报 UnsupportedNode（main 上既有缺口），
// 因此经普通函数原样返回真实库结果，再在 main 中用 `?` 传播。
fun load(path: String): Result<String, IoError> = File.readText(path, 64)

fun main(): Result<Unit, IoError> {{
    val text = load("{missing}")?
    println(text)
    return Ok(done())
}}
"#
    );
    assert_result_main_err_stderr(
        &source,
        "error: File.readText: file or parent directory not found\n",
    );
}

#[test]
fn main_result_accepts_text_error_directly() {
    assert_result_main_err_stderr(
        r#"
import koven.text.TextError
import koven.text.sliceBytes

fun done(): Unit {}

fun main(): Result<Unit, TextError> {
    val part = "abc".sliceBytes(2, 1)?
    println(part)
    return Ok(done())
}
"#,
        "error: invalid byte range\n",
    );
}

#[test]
fn main_result_accepts_parse_error_directly() {
    assert_result_main_err_stderr(
        r#"
import koven.text.ParseError
import koven.text.parseInt

fun done(): Unit {}

fun main(): Result<Unit, ParseError> {
    val n = parseInt("12x")?
    println("${n}")
    return Ok(done())
}
"#,
        "error: invalid digit at byte 2\n",
    );
}
