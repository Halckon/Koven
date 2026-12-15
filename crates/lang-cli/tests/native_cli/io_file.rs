//! SPEC-0926：koven.io.File 便利文件读写（Guide 13）。
//! 每个程序在单文件与项目两种入口各跑一次；写入先于读取，重复运行结果相同。
use super::{TestDirectory, assert_both_native_streams, run};

/// 把测试目录拼进 Koven 源码；路径只含 ASCII，不需要转义。
fn program(directory: &TestDirectory, body: &str) -> String {
    let root = directory.join("data");
    std::fs::create_dir_all(&root).unwrap();
    let root = root.to_str().expect("UTF-8 test directory").to_owned();
    format!(
        r#"
import koven.io.File
import koven.io.IoError
import koven.io.IoErrorKind

const val ROOT: String = "{root}"

fun kindName(kind: IoErrorKind): String {{
    if (kind == IoErrorKind.InvalidInput) {{ return "InvalidInput" }}
    if (kind == IoErrorKind.NotFound) {{ return "NotFound" }}
    if (kind == IoErrorKind.PermissionDenied) {{ return "PermissionDenied" }}
    if (kind == IoErrorKind.InvalidEncoding) {{ return "InvalidEncoding" }}
    if (kind == IoErrorKind.LimitExceeded) {{ return "LimitExceeded" }}
    if (kind == IoErrorKind.Interrupted) {{ return "Interrupted" }}
    return "Other"
}}

fun describe(err: IoError, path: String): String {{
    val samePath = err.path == path
    return kindName(err.kind) + " " + err.operation + " path=${{samePath}}"
}}

fun readText(path: String, maxBytes: Int): String {{
    val result = File.readText(path, maxBytes)
    return when (result) {{
        is Ok -> "ok[" + result.success + "]"
        is Err -> describe(result.error, path)
    }}
}}

fun readSize(path: String, maxBytes: Int): String {{
    val result = File.readBytes(path, maxBytes)
    return when (result) {{
        is Ok -> "bytes=${{result.success.size}}"
        is Err -> describe(result.error, path)
    }}
}}

fun writeText(path: String, text: String): String {{
    val result = File.writeText(path, text)
    return when (result) {{
        is Ok -> "written"
        is Err -> describe(result.error, path)
    }}
}}
{body}
"#
    )
}

/// 往返、上限边界与截断覆盖：成功路径必须逐字节保持内容，上限等于长度仍合法。
#[test]
fn file_round_trip_limits_and_truncation_in_both_entries() {
    let directory = TestDirectory::create();
    let source = program(
        &directory,
        r#"
fun main(): Unit {
    val text = ROOT + "/a.txt"
    println(writeText(text, "héllo\n"))
    println(readText(text, 100))
    println(readSize(text, 100))
    println(readSize(text, 7))
    println(readText(text, 6))
    println(readSize(text, 6))
    println(writeText(text, "s"))
    println(readText(text, 100))
    val empty = ROOT + "/empty.txt"
    println(writeText(empty, ""))
    println(readText(empty, 0))
    println(readSize(empty, 0))
}
"#,
    );
    assert_both_native_streams(
        &source,
        concat!(
            "written\n",
            "ok[héllo\n]\n",
            "bytes=7\n",
            "bytes=7\n",
            "LimitExceeded File.readText path=true\n",
            "LimitExceeded File.readBytes path=true\n",
            "written\n",
            "ok[s]\n",
            "written\n",
            "ok[]\n",
            "bytes=0\n",
        )
        .as_bytes(),
        b"",
    );
}

/// 错误分类与检查顺序：NUL 与负上限先于宿主访问，宿主失败按 errno 分类，非法 UTF-8 不被替换。
#[test]
fn file_errors_follow_the_classification_contract_in_both_entries() {
    let directory = TestDirectory::create();
    let source = program(
        &directory,
        r#"
fun main(): Unit {
    println(readText(ROOT + "/missing.txt", 10))
    println(writeText(ROOT + "/missing-dir/x.txt", "x"))
    println(readText(ROOT + "/bad\0name", 10))
    println(writeText(ROOT + "/bad\0name", "x"))
    println(readText(ROOT + "/missing.txt", -1))
    println(readText(ROOT, 10))
    val binary = ROOT + "/binary.bin"
    val bytes = Array<UByte>(2, { index -> if (index == 0) 255u else 0u })
    val written = File.writeBytes(binary, bytes)
    when (written) {
        is Ok -> println("written")
        is Err -> println(describe(written.error, binary))
    }
    println(readSize(binary, 10))
    println(readText(binary, 10))
}
"#,
    );
    assert_both_native_streams(
        &source,
        concat!(
            "NotFound File.readText path=true\n",
            "NotFound File.writeText path=true\n",
            "InvalidInput File.readText path=true\n",
            "InvalidInput File.writeText path=true\n",
            "InvalidInput File.readText path=true\n",
            "Other File.readText path=true\n",
            "written\n",
            "bytes=2\n",
            "InvalidEncoding File.readText path=true\n",
        )
        .as_bytes(),
        b"",
    );
}

/// 超过初始缓冲的文件走倍增路径：上限恰为文件大小时成功，少一字节即 LimitExceeded。
#[test]
fn file_reads_grow_past_the_initial_buffer_in_both_entries() {
    let directory = TestDirectory::create();
    let source = program(
        &directory,
        r#"
fun main(): Unit {
    val large = ROOT + "/large.bin"
    println(readSize(large, 200000))
    println(readSize(large, 199999))
    println(readSize(large, 2147483647))
}
"#,
    );
    std::fs::write(directory.join("data/large.bin"), vec![b'a'; 200_000]).unwrap();
    assert_both_native_streams(
        &source,
        b"bytes=200000\nLimitExceeded File.readBytes path=true\nbytes=200000\n",
        b"",
    );
}

/// 宿主拒绝访问时为 PermissionDenied；当前进程本身能读该文件（如 root）时无法构造该场景，跳过。
#[test]
#[cfg(unix)]
fn file_permission_denied_is_classified_in_both_entries() {
    use std::os::unix::fs::PermissionsExt;
    let directory = TestDirectory::create();
    let source = program(
        &directory,
        r#"
fun main(): Unit {
    println(readText(ROOT + "/secret.txt", 10))
}
"#,
    );
    let secret = directory.join("data/secret.txt");
    std::fs::write(&secret, "secret").unwrap();
    std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&secret).is_ok() {
        eprintln!("skipped: this process can read a mode-000 file");
        return;
    }
    assert_both_native_streams(&source, b"PermissionDenied File.readText path=true\n", b"");
}

/// 句柄原语只授权给宿主加载的 `koven/io/file.ko`；用户源码直接调用被 L0164 拒绝。
#[test]
fn user_sources_cannot_call_file_primitives() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    std::fs::write(
        &source,
        "fun main(): Unit {\n    val h = fileLoad(\"x\", 10)\n    println(\"${fileLoadedSize(h)}\")\n}\n",
    )
    .unwrap();
    let checked = run([std::ffi::OsStr::new("check"), source.as_os_str()]);
    assert!(!checked.status.success());
    let stderr = String::from_utf8(checked.stderr).unwrap();
    assert_eq!(stderr.matches("error[L0164]").count(), 2, "{stderr}");
}

/// SPEC-0947：`File.*` 这类 object 成员调用结果直接作 `?` 操作数。
/// 成功边继续执行；错误边把原 `IoError` 原样交给调用方的 `is Err` 分支。
const TRY_ON_FILE_CALLS: &str = r#"
fun done(): Unit {}

fun copyText(from: String, to: String): Result<Unit, IoError> {
    val text = File.readText(from, 64)?
    File.writeText(to, text + "!")?
    println("copied")
    return Ok(done())
}

fun report(from: String, to: String): Unit {
    val result = copyText(from, to)
    when (result) {
        is Ok -> println(readText(to, 64))
        is Err -> println("err " + describe(result.error, from))
    }
}

fun main(): Unit {
    val source = ROOT + "/source.txt"
    println(writeText(source, "hi"))
    report(source, ROOT + "/copy.txt")
    report(ROOT + "/missing.txt", ROOT + "/never.txt")
    val written = copyText(source, ROOT + "/missing-dir/x.txt")
    when (written) {
        is Ok -> println("unexpected")
        is Err -> println("err " + describe(written.error, ROOT + "/missing-dir/x.txt"))
    }
}
"#;

const TRY_ON_FILE_CALLS_OUTPUT: &str = concat!(
    "written\n",
    "copied\n",
    "ok[hi!]\n",
    "err NotFound File.readText path=true\n",
    "err NotFound File.writeText path=true\n",
);

#[test]
fn try_on_file_calls_propagates_io_errors_in_both_entries() {
    let directory = TestDirectory::create();
    let source = program(&directory, TRY_ON_FILE_CALLS);
    assert_both_native_streams(&source, TRY_ON_FILE_CALLS_OUTPUT.as_bytes(), b"");
}

/// 同一程序放进 `package app` 项目，以 `app.main` 入口构建运行，输出不变。
#[test]
fn try_on_file_calls_propagates_io_errors_in_a_packaged_project() {
    let directory = TestDirectory::create();
    let source = program(&directory, TRY_ON_FILE_CALLS);
    let root = directory.join("project");
    std::fs::create_dir_all(root.join("src/app")).unwrap();
    std::fs::write(
        root.join("src/app/Main.ko"),
        format!("package app\n{source}"),
    )
    .unwrap();
    let manifest = root.join("project.toml");
    std::fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"try-file\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();
    let executed = run([
        std::ffi::OsStr::new("run"),
        std::ffi::OsStr::new("--project"),
        manifest.as_os_str(),
        std::ffi::OsStr::new("--entry"),
        std::ffi::OsStr::new("app.main"),
    ]);
    assert_eq!(executed.status.code(), Some(0), "{executed:?}");
    assert!(executed.stderr.is_empty(), "{executed:?}");
    assert_eq!(
        String::from_utf8(executed.stdout).unwrap(),
        TRY_ON_FILE_CALLS_OUTPUT
    );
}

/// 路径字面量每轮都要借用。即使每轮只累积 16 字节，2 万次也会耗尽 256 KiB 栈。
#[cfg(unix)]
#[test]
fn file_read_text_in_a_loop_does_not_grow_the_stack() {
    use std::{
        ffi::OsStr,
        fs,
        process::{Command, Stdio},
    };

    let directory = TestDirectory::create();
    let source = directory.join("loop.ko");
    fs::write(directory.join("project.toml"), "ready").unwrap();
    fs::write(
        &source,
        r#"import koven.io.File

fun main(): Unit {
    var i = 0
    while (i < 20000) {
        val manifest = File.readText("project.toml", 4096)
        when (manifest) {
            is Ok -> {
                if (manifest.success != "ready") { return }
            }
            is Err -> return
        }
        i = i + 1
    }
    println("done")
}
"#,
    )
    .unwrap();
    let executable = directory.join("loop");
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    assert!(built.status.success(), "{built:?}");
    let executed = super::bounded_iteration_run::run_command(
        Command::new("/bin/sh")
            .args(["-c", "ulimit -s 256 && exec \"$0\""])
            .arg(&executable)
            .current_dir(&directory.0)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    );
    assert!(executed.status.success(), "{executed:?}");
    assert_eq!(executed.stdout, b"done\n");
    assert!(executed.stderr.is_empty(), "{executed:?}");
}
