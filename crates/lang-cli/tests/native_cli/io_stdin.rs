//! SPEC-0942：`koven.io.stdin.readLine`（Guide 13 标准流与便利文件）。
//! 每个程序在单文件与项目两种入口各跑一次，stdin 由测试一次写入后关闭。
use std::{
    ffi::OsStr,
    fs,
    io::Write,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use super::{TestDirectory, run};

/// 公共 helper：`step(maxBytes)` 读一行并打印，返回是否应继续读取。
fn program(main_body: &str) -> String {
    format!(
        r#"
import koven.io.stdin
import koven.io.IoError
import koven.io.IoErrorKind

fun kindName(kind: IoErrorKind): String {{
    if (kind == IoErrorKind.InvalidInput) {{ return "InvalidInput" }}
    if (kind == IoErrorKind.InvalidEncoding) {{ return "InvalidEncoding" }}
    if (kind == IoErrorKind.LimitExceeded) {{ return "LimitExceeded" }}
    if (kind == IoErrorKind.Interrupted) {{ return "Interrupted" }}
    return "Other"
}}

// 直接对标准库调用用 `?` 在 main 上是既有 refine 缺口（同 `File.readText(...)?`），
// 因此经普通函数原样返回真实库结果后再传播。
fun readLine(maxBytes: Int): Result<String?, IoError> = stdin.readLine(maxBytes)

fun show(maxBytes: Int): Result<Boolean, IoError> {{
    val line = readLine(maxBytes)?
    if (line == null) {{
        println("eof")
        return Ok(false)
    }}
    println("[" + line + "]")
    return Ok(true)
}}

fun describe(err: IoError): String {{
    val pathless = err.path == null
    return kindName(err.kind) + " " + err.operation + " pathless=${{pathless}}"
}}

fun step(maxBytes: Int): Boolean {{
    val result = show(maxBytes)
    return when (result) {{
        is Ok -> result.success
        is Err -> {{
            println(describe(result.error))
            true
        }}
    }}
}}

fun main() {{
{main_body}
}}
"#
    )
}

/// 在两种入口下构建，喂入 `input` 后关闭 stdin，断言退出码 0 与 stdout 逐字节相等。
fn assert_stdin_run(source_text: &str, input: &[u8], stdout: &[u8]) {
    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).unwrap();
    let source = directory.join("src/main.ko");
    fs::write(&source, source_text).unwrap();
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"stdin-entry\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();
    for label in ["single", "project"] {
        let executable = directory.join(label);
        let built = if label == "single" {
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
        assert_eq!(built.status.code(), Some(0), "{label}: {built:?}");

        let mut child = Command::new(&executable)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("stdin program starts");
        // 一次写完后 drop 写端，程序随后读到 EOF。
        child.stdin.take().unwrap().write_all(input).unwrap();
        let start = Instant::now();
        while child.try_wait().unwrap().is_none() {
            if start.elapsed() >= Duration::from_secs(10) {
                child.kill().unwrap();
                panic!("{label}: stdin program exceeded 10 seconds");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(0), "{label}: {output:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(stdout),
            "{label}: {output:?}"
        );
        assert!(output.stderr.is_empty(), "{label}: {output:?}");
    }
}

const READ_ALL: &str = "    var more = step(64)\n    while (more) { more = step(64) }";

/// LF 与 CRLF 都去掉终止符；空行为空 String；行内孤立 CR 保留；EOF 前的剩余字节仍是一行。
#[test]
fn read_line_strips_terminators_and_returns_null_only_at_eof() {
    assert_stdin_run(
        &program(READ_ALL),
        b"alpha\r\n\nx\ry\ngamma",
        b"[alpha]\n[]\n[x\ry]\n[gamma]\neof\n",
    );
}

/// 空输入第一次读取即为 null；EOF 后再读仍为 null。
#[test]
fn read_line_on_empty_input_returns_null_repeatedly() {
    assert_stdin_run(&program("    step(8)\n    step(8)"), b"", b"eof\neof\n");
}

/// 上限只计终止符之前的原始字节：CRLF 的 CR 不计；超过上限报 LimitExceeded，不返回截断行。
#[test]
fn read_line_limit_counts_bytes_before_the_terminator() {
    assert_stdin_run(
        &program("    step(5)\n    step(5)"),
        b"alpha\r\nlonger\n",
        b"[alpha]\nLimitExceeded stdin.readLine pathless=true\n",
    );
    // EOF 前的孤立 CR 不是终止符，计入内容。
    assert_stdin_run(
        &program("    step(2)"),
        b"ab\r",
        b"LimitExceeded stdin.readLine pathless=true\n",
    );
    assert_stdin_run(&program("    step(0)\n    step(0)"), b"\n", b"[]\neof\n");
}

/// 负上限报 InvalidInput 且不读取 stdin；行内容不是严格 UTF-8 报 InvalidEncoding。
#[test]
fn read_line_rejects_negative_limit_and_invalid_utf8() {
    assert_stdin_run(
        &program("    step(-1)\n    step(8)"),
        b"kept\n",
        b"InvalidInput stdin.readLine pathless=true\n[kept]\n",
    );
    assert_stdin_run(
        &program("    step(8)"),
        b"\xff\xfe\nnext\n",
        b"InvalidEncoding stdin.readLine pathless=true\n",
    );
}
