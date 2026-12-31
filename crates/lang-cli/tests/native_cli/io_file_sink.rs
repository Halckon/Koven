//! SPEC-1593：`koven.io.FileSink` 文件输出流（Guide 13）。
//!
//! 每个程序在单文件与项目两种入口各跑一次，每次运行前重建独立的数据目录。覆盖交接
//! “首批必须通过的行为”中可在本机自动化的部分：NUL 路径、独立偏移与别名、及时报错、
//! 输出分区与 `RLIMIT_FSIZE`、生命周期与描述符泄漏、`/dev/full`；需要外部观察者的
//! 立即打开与改名、FIFO 单读者与断管在 [`interactive`]。权限用例在 root 下无法构造时跳过。
use std::{
    ffi::OsStr,
    fs,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use super::{TestDirectory, net_timeout::build_both_entries, run};

#[path = "io_file_sink/interactive.rs"]
mod interactive;

/// 共用前缀：错误只打印 kind 与 operation，读取结果加方括号以显出空内容。
fn program(root: &Path, body: &str) -> String {
    let root = root.to_str().expect("UTF-8 test directory");
    format!(
        r#"
import koven.io.File
import koven.io.FileSink
import koven.io.IoError
import koven.io.IoErrorKind
import koven.io.Directory
import koven.io.stdin

const val ROOT: String = "{root}"

fun kindName(kind: IoErrorKind): String {{
    if (kind == IoErrorKind.InvalidInput) {{ return "InvalidInput" }}
    if (kind == IoErrorKind.NotFound) {{ return "NotFound" }}
    if (kind == IoErrorKind.PermissionDenied) {{ return "PermissionDenied" }}
    if (kind == IoErrorKind.LimitExceeded) {{ return "LimitExceeded" }}
    return "Other"
}}

fun describe(err: IoError): String = kindName(err.kind) + " " + err.operation

fun report(result: Result<Unit, IoError>): String = when (result) {{
    is Ok -> "ok"
    is Err -> describe(result.error)
}}

// 等测试端写入一行后继续；用于让外部观察者在两步之间检查文件。
fun pause(): Unit {{
    val line = stdin.readLine(64)
}}

fun read(path: String): String {{
    val r = File.readText(path, 1000000)
    return when (r) {{
        is Ok -> "[" + r.success + "]"
        is Err -> describe(r.error)
    }}
}}
{body}
"#
    )
}

/// 构建两个入口；每次运行前由 `prepare` 重建 `data` 目录，再由 `launch` 运行并检查。
fn for_both_entries(
    body: &str,
    prepare: impl Fn(&Path),
    launch: impl Fn(&str, &Path, &Path) -> Output,
    stdout: &str,
    check: impl Fn(&str, &Path),
) {
    let directory = TestDirectory::create();
    let data = directory.join("data");
    let entries = build_both_entries(&directory, &program(&data, body));
    for (label, executable) in entries {
        if data.exists() {
            make_writable(&data);
            fs::remove_dir_all(&data).unwrap();
        }
        fs::create_dir(&data).unwrap();
        prepare(&data);
        let output = launch(label, &executable, &data);
        assert_eq!(output.status.code(), Some(0), "{label}: {output:?}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), stdout, "{label}");
        assert!(output.stderr.is_empty(), "{label}: {output:?}");
        check(label, &data);
    }
    make_writable(&data);
}

/// 权限用例留下的只读目录会阻止 `TestDirectory` 清理，先恢复写权限。
fn make_writable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    for entry in fs::read_dir(path).into_iter().flatten().flatten() {
        let meta = fs::symlink_metadata(entry.path()).unwrap();
        if meta.is_dir() {
            fs::set_permissions(entry.path(), fs::Permissions::from_mode(0o755)).unwrap();
            make_writable(&entry.path());
        }
    }
}

fn plain(_: &str, executable: &Path, _: &Path) -> Output {
    Command::new(executable)
        .output()
        .expect("program must start")
}

fn text(path: PathBuf) -> String {
    String::from_utf8(fs::read(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"))).unwrap()
}

fn no_check(_: &str, _: &Path) {}

/// 内嵌 NUL 在访问宿主前报 InvalidInput，错误保留含 NUL 与后缀的完整原路径；哨兵逐字节不变。
#[test]
fn nul_paths_are_rejected_before_the_host_in_both_entries() {
    for_both_entries(
        r#"
fun main(): Unit {
    val path = ROOT + "/sentinel.txt\0tail"
    for (append in arrayOf(false, true)) {
        val result = File.sink(path, append)
        println(when (result) {
            is Ok -> "opened"
            is Err -> describe(result.error) + " path=${result.error.path == path}"
        })
    }
}
"#,
        |data| fs::write(data.join("sentinel.txt"), "keep").unwrap(),
        plain,
        "InvalidInput File.sink path=true\nInvalidInput File.sink path=true\n",
        |label, data| assert_eq!(text(data.join("sentinel.txt")), "keep", "{label}"),
    );
}

/// 两个截断写者各自从 0 写（`XYcd!`），flush 不再次截断；同一文件经重复路径、`./`、软链接与
/// 硬链接打开的追加写者按调用先后完整追加。
#[test]
fn independent_offsets_and_aliased_appenders_in_both_entries() {
    for_both_entries(
        r#"
fun twoWriters(first: String, second: String): Result<Unit, IoError> {
    val a = File.sink(first, false)?
    val b = File.sink(second, false)?
    a.write("abcd")?
    b.write("XY")?
    a.write("!")?
    a.flush()?
    b.flush()?
    a.close()?
    b.close()?
    return Ok(Unit)
}

fun appenders(): Result<Unit, IoError> {
    val a = File.sink(ROOT + "/g.txt", true)?
    val b = File.sink(ROOT + "/./g.txt", true)?
    val c = File.sink(ROOT + "/g.link", true)?
    val d = File.sink(ROOT + "/g.hard", true)?
    val e = File.sink(ROOT + "/g.txt", true)?
    a.write("1")?
    b.write("2")?
    c.write("3")?
    d.write("4")?
    e.write("5")?
    a.writeBytes(Array<UByte>(1, { index -> 54u }))?
    a.flush()?
    e.flush()?
    return Ok(Unit)
}

fun main(): Unit {
    println(report(twoWriters(ROOT + "/f.txt", ROOT + "/f.txt")))
    println(read(ROOT + "/f.txt"))
    println(report(twoWriters(ROOT + "/h.link", ROOT + "/h.hard")))
    println(read(ROOT + "/h.txt"))
    println(report(appenders()))
    println(read(ROOT + "/g.txt"))
}
"#,
        |data| {
            fs::write(data.join("f.txt"), "").unwrap();
            fs::write(data.join("g.txt"), "").unwrap();
            fs::write(data.join("h.txt"), "zzzzzzzz").unwrap();
            for name in ["g", "h"] {
                std::os::unix::fs::symlink(
                    format!("{name}.txt"),
                    data.join(format!("{name}.link")),
                )
                .unwrap();
                fs::hard_link(
                    data.join(format!("{name}.txt")),
                    data.join(format!("{name}.hard")),
                )
                .unwrap();
            }
        },
        plain,
        "ok\n[XYcd!]\nok\n[XYcd!]\nok\n[123456]\n",
        no_check,
    );
}

const ATTEMPT: &str = r#"
// 打开失败经 `?` 立即返回，后续标记不执行。
fun attempt(path: String): Result<Unit, IoError> {
    val s = File.sink(path, false)?
    println("MARKER")
    s.close()?
    return Ok(Unit)
}
"#;

/// root 也能构造的打开失败：缺父目录、循环链接、过长文件名、目录占位都在 `File.sink` 返回 Err，
/// 后续标记不执行，已存在的另一个输出文件不变。
#[test]
fn open_failures_are_reported_by_sink_in_both_entries() {
    let body = format!(
        r#"{ATTEMPT}
fun longName(): String {{
    var name = ROOT + "/"
    var i = 0
    while (i < 300) {{
        name = name + "n"
        i = i + 1
    }}
    return name
}}

fun main(): Unit {{
    println(report(attempt(ROOT + "/missing/out.txt")))
    println(report(attempt(ROOT + "/loop")))
    println(report(attempt(longName())))
    println(report(attempt(ROOT + "/occupied")))
    println(report(attempt("")))
}}
"#
    );
    for_both_entries(
        &body,
        |data| {
            std::os::unix::fs::symlink("loop", data.join("loop")).unwrap();
            fs::create_dir(data.join("occupied")).unwrap();
            fs::write(data.join("other.txt"), "keep").unwrap();
        },
        plain,
        "NotFound File.sink\nOther File.sink\nOther File.sink\nOther File.sink\nNotFound File.sink\n",
        |label, data| {
            assert_eq!(text(data.join("other.txt")), "keep", "{label}");
            assert!(!data.join("missing").exists(), "{label}");
            assert!(data.join("occupied").is_dir(), "{label}");
        },
    );
}

/// 不可写父目录、只读文件、指向只读目标的软链接与只读 FIFO 都在打开时报 PermissionDenied；
/// FIFO 失败后本会打印标记与除零的语句都不执行。当前进程能写只读文件（如 root）时跳过。
#[test]
fn permission_failures_are_timely_in_both_entries() {
    use std::os::unix::fs::PermissionsExt;
    let probe = TestDirectory::create();
    let file = probe.join("probe");
    fs::write(&file, "").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o444)).unwrap();
    if fs::OpenOptions::new().write(true).open(&file).is_ok() {
        eprintln!("skipped: this process can write a mode-444 file");
        return;
    }
    let body = format!(
        r#"{ATTEMPT}
fun fifoAttempt(path: String, zero: Int): Result<Unit, IoError> {{
    val s = File.sink(path, true)?
    println("MARKER")
    println("${{1 / zero}}")
    s.close()?
    return Ok(Unit)
}}

fun main(): Unit {{
    println(report(attempt(ROOT + "/locked/out.txt")))
    println(report(attempt(ROOT + "/readonly.txt")))
    println(report(attempt(ROOT + "/readonly.link")))
    println(report(fifoAttempt(ROOT + "/readonly.fifo", 0)))
}}
"#
    );
    for_both_entries(
        &body,
        |data| {
            fs::create_dir(data.join("locked")).unwrap();
            fs::set_permissions(data.join("locked"), fs::Permissions::from_mode(0o555)).unwrap();
            fs::write(data.join("readonly.txt"), "ro").unwrap();
            fs::set_permissions(data.join("readonly.txt"), fs::Permissions::from_mode(0o444))
                .unwrap();
            std::os::unix::fs::symlink("readonly.txt", data.join("readonly.link")).unwrap();
            interactive::make_fifo(&data.join("readonly.fifo"), 0o444);
        },
        plain,
        "PermissionDenied File.sink\nPermissionDenied File.sink\nPermissionDenied File.sink\nPermissionDenied File.sink\n",
        |label, data| {
            assert_eq!(text(data.join("readonly.txt")), "ro", "{label}");
            assert!(!data.join("locked/out.txt").exists(), "{label}");
        },
    );
}

const PARTITION: &str = r#"
fun target(key: String): String {
    if (key == "X") { return ROOT + "/missing/X.csv" }
    return ROOT + "/" + key + ".csv"
}

fun writeTo(sinks: MutableMap<String, FileSink>, key: String, row: String): Result<Unit, IoError> {
    borrow val sink = sinks.requireValue(key)
    return sink.write(row)
}

// 每个键在首次出现时打开（截断）并写表头；Map 借用视图直接写入。
fun writeRow(inout sinks: MutableMap<String, FileSink>, key: String, row: String): Result<Unit, IoError> {
    if (key !in sinks) {
        val sink = File.sink(target(key), false)?
        sink.write("header\n")?
        sinks.put(key.clone(), sink)
    }
    writeTo(sinks, key, row)?
    return Ok(Unit)
}

fun partition(keys: Array<String>, rows: Array<String>): Result<Unit, IoError> {
    var sinks: MutableMap<String, FileSink> = mutableMapOf()
    var i = 0
    while (i < keys.size) {
        writeRow(&sinks, keys[i], rows[i])?
        i = i + 1
    }
    return Ok(Unit)
}
"#;

/// 输入列 A、X、A、B，X 目标不可打开：A 只有表头与第一条，B 的哨兵不变。
#[test]
fn output_partition_stops_at_the_first_unwritable_target_in_both_entries() {
    let body = format!(
        r#"{PARTITION}
fun main(): Unit {{
    println(report(partition(arrayOf("A", "X", "A", "B"), arrayOf("a1\n", "x1\n", "a2\n", "b1\n"))))
    println(read(ROOT + "/A.csv"))
    println(read(ROOT + "/B.csv"))
}}
"#
    );
    for_both_entries(
        &body,
        |data| fs::write(data.join("B.csv"), "sentinel\n").unwrap(),
        plain,
        "NotFound File.sink\n[header\na1\n]\n[sentinel\n]\n",
        no_check,
    );
}

/// `RLIMIT_FSIZE = 16 KiB`：首次大写入只留下允许的前缀并报 LimitExceeded（SIGXFSZ 不终止进程），
/// 不提前清空 B、不新建 C。
#[test]
fn file_size_limit_keeps_only_the_allowed_prefix_in_both_entries() {
    let body = format!(
        r#"{PARTITION}
fun big(size: Int): String {{
    var text = ""
    var i = 0
    while (i < size) {{
        text = text + "0123456789abcdef"
        i = i + 16
    }}
    return text
}}

fun main(): Unit {{
    println(report(partition(arrayOf("A", "B", "C"), arrayOf(big(20000), "b2\n", "c1\n"))))
}}
"#
    );
    for_both_entries(
        &body,
        |data| fs::write(data.join("B.csv"), "sentinel\n").unwrap(),
        |_, executable, _| {
            let mut command = Command::new(executable);
            // SAFETY: setrlimit is async-signal-safe and only touches the child process.
            unsafe {
                command.pre_exec(|| {
                    let limit = libc::rlimit {
                        rlim_cur: 16 * 1024,
                        rlim_max: 16 * 1024,
                    };
                    if libc::setrlimit(libc::RLIMIT_FSIZE, &limit) != 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
            command.output().expect("program must start")
        },
        "LimitExceeded FileSink.write\n",
        |label, data| {
            let a = fs::read(data.join("A.csv")).unwrap();
            assert_eq!(a.len(), 16 * 1024, "{label}");
            assert!(a.starts_with(b"header\n0123456789abcdef"), "{label}");
            assert_eq!(text(data.join("B.csv")), "sentinel\n", "{label}");
            assert!(!data.join("C.csv").exists(), "{label}");
        },
    );
}

/// 立即返回、`?` 提前返回、移入容器、覆盖、正常结束与关闭后同号复用：描述符集合在结束时
/// 回到起点，复用的描述符写到新文件。
#[test]
fn lifecycle_paths_release_every_descriptor_in_both_entries() {
    if !Path::new("/proc/self/fd").is_dir() {
        eprintln!("skipped: /proc/self/fd is not available");
        return;
    }
    for_both_entries(
        r#"
fun openFds(): Int {
    val r = Directory.list("/proc/self/fd", 1000)
    return when (r) {
        is Ok -> r.success.size
        is Err -> -1
    }
}

fun opened(path: String): Result<FileSink, IoError> = File.sink(path, true)

fun openedThenDropped(path: String): String {
    val r = opened(path)
    return when (r) {
        is Ok -> "opened"
        is Err -> describe(r.error)
    }
}

fun early(path: String, fail: Boolean): Result<Unit, IoError> {
    val s = File.sink(path, true)?
    s.write("e")?
    if (fail) {
        File.sink(ROOT + "/missing/x", false)?
    }
    s.write("f")?
    return Ok(Unit)
}

fun moved(path: String): Result<Unit, IoError> {
    val a = File.sink(path, true)?
    val b = File.sink(path, true)?
    var list: MutableList<FileSink> = mutableListOf()
    list.add(a)
    list.add(b)
    return Ok(Unit)
}

fun overwrite(path: String): Result<Unit, IoError> {
    var s = File.sink(path, true)?
    s.write("1")?
    s = File.sink(path, true)?
    s.write("2")?
    s.close()?
    return Ok(Unit)
}

fun reuse(path: String, other: String): Result<Unit, IoError> {
    val a = File.sink(path, true)?
    a.close()?
    val b = File.sink(other, true)?
    b.write("reused")?
    b.close()?
    return Ok(Unit)
}

fun main(): Unit {
    val base = openFds()
    val path = ROOT + "/life.txt"
    println(openedThenDropped(path))
    println(report(early(path, true)))
    println(report(early(path, false)))
    println(report(moved(path)))
    println(report(overwrite(path)))
    println(report(reuse(path, ROOT + "/other.txt")))
    println(read(path))
    println(read(ROOT + "/other.txt"))
    println("leaked=${openFds() - base}")
}
"#,
        |_| {},
        plain,
        "opened\nNotFound File.sink\nok\nok\nok\nok\n[eef12]\n[reused]\nleaked=0\n",
        no_check,
    );
}

/// `/dev/full` 上写入报 Other（ENOSPC），程序继续；`/dev/null` 正常接受截断模式打开。
#[test]
fn device_targets_report_real_write_failures_in_both_entries() {
    if !Path::new("/dev/full").exists() {
        eprintln!("skipped: /dev/full is not available");
        return;
    }
    for_both_entries(
        r#"
fun feed(path: String, text: String): Result<Unit, IoError> {
    val s = File.sink(path, false)?
    s.write(text)?
    println("wrote")
    s.close()?
    return Ok(Unit)
}

fun main(): Unit {
    println(report(feed("/dev/full", "x")))
    println(report(feed("/dev/null", "z")))
    println("after")
}
"#,
        |_| {},
        plain,
        "Other FileSink.write\nwrote\nok\nafter\n",
        no_check,
    );
}

/// 关闭后使用与重复关闭报 L0131，活动借用期间关闭报 L0135；用户源码不能命名 `FileHandle`、
/// 解构或读取 `FileSink` 的私有字段、直接调用文件原语。
#[test]
fn file_sink_lifetime_and_privacy_are_checked_at_compile_time() {
    let directory = TestDirectory::create();
    let cases = [
        ("s.close()?\n    s.write(\"x\")?", "error[L0131]"),
        ("s.close()?\n    s.close()?", "error[L0131]"),
        (
            "borrow val view = s\n    s.close()?\n    view.write(\"x\")?",
            "error[L0135]",
        ),
        ("val (h, p) = s", "error[L0080]"),
        ("println(s.path)", "error[L0080]"),
        ("val h: FileHandle? = null", "error[L0080]"),
        ("val n = fileSinkOpen(\"x\", 0)", "error[L0164]"),
    ];
    for (index, (statements, code)) in cases.iter().enumerate() {
        let body = format!(
            "fun f(path: String): Result<Unit, IoError> {{\n    val s = File.sink(path, false)?\n    {statements}\n    return Ok(Unit)\n}}\nfun main(): Unit {{}}\n"
        );
        let source = directory.join(&format!("case{index}.ko"));
        fs::write(&source, program(&directory.join("data"), &body)).unwrap();
        let checked = run([OsStr::new("check"), source.as_os_str()]);
        let stderr = String::from_utf8_lossy(&checked.stderr);
        assert_eq!(checked.status.code(), Some(1), "{statements}: {checked:?}");
        assert!(stderr.contains(code), "{statements}: {stderr}");
    }
}

/// D18：`FileSink` 不满足 Transferable，移入线程闭包报 L0139，作为线程结果报 L0141。
#[test]
fn file_sinks_cannot_cross_threads() {
    let directory = TestDirectory::create();
    for (body, code) in [
        ("val t = thread(move { s.write(\"x\") })", "error[L0139]"),
        ("val t = thread(move { s })", "error[L0141]"),
    ] {
        let source = directory.join("thread.ko");
        fs::write(
            &source,
            format!(
                "import koven.io.File\nimport koven.io.IoError\nimport koven.concurrent.thread\n\nfun f(path: String): Result<Unit, IoError> {{\n    val s = File.sink(path, false)?\n    {body}\n    return Ok(Unit)\n}}\nfun main(): Unit {{}}\n"
            ),
        )
        .unwrap();
        let checked = run([OsStr::new("check"), source.as_os_str()]);
        let stderr = String::from_utf8_lossy(&checked.stderr);
        assert_eq!(checked.status.code(), Some(1), "{body}: {checked:?}");
        assert!(stderr.contains(code), "{body}: {stderr}");
    }
}
