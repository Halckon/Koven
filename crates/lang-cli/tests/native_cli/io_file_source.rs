//! SPEC-1594：`koven.io.FileSource`、`stdin.readBytes`、标准流信息与 `koven.system.getenv`（Guide 13）。
//!
//! 每个程序在单文件与项目两种入口各构建一次，每次运行前重建独立的数据目录。分块、空文件、
//! 零字节与非 UTF-8 原样交付、跨 UTF-8 边界的一字节分块、超过单次读取上限的大文件、错误分类、
//! EOF 之后仍为 EOF、生命周期与描述符泄漏、stdin 与 readLine 混用、继承偏移的标准流信息、
//! 终端判定和环境变量在此；需要外部观察者的打开后改名与 FIFO 短读在 [`interactive`]。
use std::{
    ffi::OsStr,
    fs,
    os::unix::{ffi::OsStrExt, process::CommandExt},
    path::Path,
    process::{Command, Output, Stdio},
};

use super::{TestDirectory, net_timeout::build_both_entries, run};

#[path = "io_file_source/interactive.rs"]
mod interactive;

/// 共用前缀：错误只打印 kind 与 operation；字节按十进制渲染，空数组为 `[]`，EOF 为 `eof`。
fn program(root: &Path, body: &str) -> String {
    let root = root.to_str().expect("UTF-8 test directory");
    format!(
        r#"
import koven.io.File
import koven.io.FileSource
import koven.io.IoError
import koven.io.IoErrorKind
import koven.io.Directory
import koven.io.stdin
import koven.io.stdout
import koven.io.stderr
import koven.io.StreamInfo
import koven.io.StreamKind
import koven.system.getenv

const val ROOT: String = "{root}"

fun kindName(kind: IoErrorKind): String {{
    if (kind == IoErrorKind.InvalidInput) {{ return "InvalidInput" }}
    if (kind == IoErrorKind.NotFound) {{ return "NotFound" }}
    if (kind == IoErrorKind.PermissionDenied) {{ return "PermissionDenied" }}
    if (kind == IoErrorKind.InvalidEncoding) {{ return "InvalidEncoding" }}
    if (kind == IoErrorKind.LimitExceeded) {{ return "LimitExceeded" }}
    return "Other"
}}

fun describe(err: IoError): String = kindName(err.kind) + " " + err.operation

fun render(bytes: Array<UByte>): String {{
    var out = "["
    var index = 0
    while (index < bytes.size) {{
        if (index > 0) {{ out = out + " " }}
        out = out + "${{bytes[index].toInt()}}"
        index = index + 1
    }}
    return out + "]"
}}

fun optionalChunk(chunk: Array<UByte>?): String {{
    if (chunk == null) {{ return "eof" }}
    return render(chunk)
}}

fun chunkText(result: Result<Array<UByte>?, IoError>): String = when (result) {{
    is Ok -> optionalChunk(result.success)
    is Err -> describe(result.error)
}}
{body}
"#
    )
}

/// 构建两个入口；每次运行前重建 `data` 目录并由 `prepare` 填充，再由 `launch` 运行。
fn for_both_entries(
    body: &str,
    prepare: impl Fn(&Path),
    launch: impl Fn(&Path, &Path) -> Output,
    expected_stdout: &str,
    expected_stderr: &str,
) {
    let directory = TestDirectory::create();
    let data = directory.join("data");
    let entries = build_both_entries(&directory, &program(&data, body));
    for (label, executable) in entries {
        if data.exists() {
            fs::remove_dir_all(&data).unwrap();
        }
        fs::create_dir(&data).unwrap();
        prepare(&data);
        let output = launch(&executable, &data);
        assert_eq!(output.status.code(), Some(0), "{label}: {output:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected_stdout,
            "{label}"
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            expected_stderr,
            "{label}"
        );
    }
}

fn plain(executable: &Path, _: &Path) -> Output {
    Command::new(executable)
        .stdin(Stdio::null())
        .output()
        .expect("program must start")
}

fn with_stdin(stdin: impl Fn(&Path) -> Stdio) -> impl Fn(&Path, &Path) -> Output {
    move |executable, data| {
        Command::new(executable)
            .stdin(stdin(data))
            .output()
            .expect("program must start")
    }
}

fn sample_files(data: &Path) {
    fs::write(data.join("text.txt"), "hello, world").unwrap();
    fs::write(data.join("empty.txt"), "").unwrap();
    fs::write(data.join("binary.bin"), b"\x00\xff\x80A\x00\n\xc3").unwrap();
    fs::write(data.join("utf8.txt"), "é€").unwrap();
}

/// 分块按原样交付（含 NUL、非法 UTF-8 与一字节切开的多字节字符），短读不是 EOF，EOF 之后仍为
/// EOF；`maxBytes` 为负报 InvalidInput、为 0 返回空数组；目录、缺失、含 NUL 与空路径在打开时报错。
#[test]
fn file_source_reads_raw_chunks_in_both_entries() {
    for_both_entries(
        r#"
fun drain(path: String, max: Int): Result<String, IoError> {
    val source = File.source(path)?
    var out = ""
    while (true) {
        val maybe = source.read(max)?
        val chunk = maybe ?: break
        out = out + render(chunk)
    }
    out = out + " " + chunkText(source.read(max))
    source.close()?
    return Ok(out)
}

fun show(path: String, max: Int): String {
    val r = drain(path, max)
    return when (r) {
        is Ok -> r.success
        is Err -> describe(r.error)
    }
}

fun limits(path: String): Result<Unit, IoError> {
    val source = File.source(path)?
    println(chunkText(source.read(-1)))
    println(chunkText(source.read(0)))
    println(chunkText(source.read(2)))
    source.close()?
    return Ok(Unit)
}

fun main(): Unit {
    println(show(ROOT + "/text.txt", 4))
    println(show(ROOT + "/empty.txt", 4))
    println(show(ROOT + "/binary.bin", 3))
    println(show(ROOT + "/utf8.txt", 1))
    println(show(ROOT + "/text.txt", 1000000))
    println(show(ROOT, 4))
    println(show(ROOT + "/missing.txt", 4))
    println(show(ROOT + "/text.txt\0x", 4))
    println(show("", 4))
    val r = limits(ROOT + "/text.txt")
}
"#,
        sample_files,
        plain,
        "[104 101 108 108][111 44 32 119][111 114 108 100] eof\n eof\n[0 255 128][65 0 10][195] eof\n\
         [195][169][226][130][172] eof\n[104 101 108 108 111 44 32 119 111 114 108 100] eof\n\
         Other File.source\nNotFound File.source\nInvalidInput File.source\nNotFound File.source\n\
         InvalidInput FileSource.read\n[]\n[104 101]\n",
        "",
    );
}

/// 大于单次读取缓冲与历史整读上限的文件分多块读完，字节逐一核对；maxBytes 为 16 MiB 时任何一块都不超过
/// 单次 1 MiB 的读取缓冲（短读）。
#[test]
fn file_source_streams_inputs_larger_than_one_chunk_in_both_entries() {
    let data: Vec<u8> = (0..3 * 1024 * 1024 + 17)
        .map(|index: u32| (index.wrapping_mul(7).wrapping_add(3) % 256) as u8)
        .collect();
    let sum = data.iter().fold(0u64, |sum, byte| {
        (sum * 31 + u64::from(*byte)) % 1_000_000_007
    });
    let expected = format!(
        "total={} sum={sum} manyChunks=true withinChunk=true\n",
        data.len()
    );
    for_both_entries(
        r#"
fun digest(path: String, max: Int): Result<String, IoError> {
    val source = File.source(path)?
    var total = 0L
    var chunks = 0
    var largest = 0
    var sum = 0L
    while (true) {
        val maybe = source.read(max)?
        val chunk = maybe ?: break
        chunks = chunks + 1
        total = total + chunk.size.toLong()
        if (chunk.size > largest) { largest = chunk.size }
        var index = 0
        while (index < chunk.size) {
            sum = (sum * 31L + chunk[index].toLong()) % 1000000007L
            index = index + 1
        }
    }
    source.close()?
    return Ok("total=${total} sum=${sum} manyChunks=${chunks > 1} withinChunk=${largest <= 1048576}")
}

fun main(): Unit {
    val r = digest(ROOT + "/big.bin", 16777216)
    println(when (r) {
        is Ok -> r.success
        is Err -> describe(r.error)
    })
}
"#,
        |root| fs::write(root.join("big.bin"), &data).unwrap(),
        plain,
        &expected,
        "",
    );
}

/// stdin 无库缓冲：readLine 与 readBytes 按调用顺序交替消费同一字节流；普通文件、管道与空输入
/// 三种来源结果一致（管道一次写完）。
#[test]
fn stdin_bytes_and_lines_interleave_in_both_entries() {
    let input: &[u8] = b"line1\r\nAB\x00Crest\nlast";
    let expected = "InvalidInput stdin.readBytes\n[]\nline=line1\n[65 66 0]\nline=Crest\n\
                    [108 97 115 116]\neof\nline=<eof>\n";
    for_both_entries(
        STDIN_BODY,
        |data| fs::write(data.join("stdin.txt"), input).unwrap(),
        with_stdin(|data| fs::File::open(data.join("stdin.txt")).unwrap().into()),
        expected,
        "",
    );
    let directory = TestDirectory::create();
    let entries = build_both_entries(&directory, &program(&directory.join("data"), STDIN_BODY));
    for (label, executable) in entries {
        let mut child = Command::new(&executable)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("program must start");
        use std::io::Write;
        child.stdin.take().unwrap().write_all(input).unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "{label} pipe"
        );
        let empty = Command::new(&executable)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&empty.stdout),
            "InvalidInput stdin.readBytes\n[]\nline=<eof>\neof\nline=<eof>\neof\neof\nline=<eof>\n",
            "{label} empty"
        );
        // 已关闭的标准输入：宿主 EBADF 归为 Other，不 abort。
        let closed = closed_stdin(&executable);
        assert_eq!(
            String::from_utf8_lossy(&closed.stdout),
            "InvalidInput stdin.readBytes\n[]\nOther stdin.readLine\nOther stdin.readBytes\n\
             Other stdin.readLine\nOther stdin.readBytes\nOther stdin.readBytes\nOther stdin.readLine\n",
            "{label} closed"
        );
    }
}

const STDIN_BODY: &str = r#"
fun optionalLine(line: String?): String {
    if (line == null) { return "line=<eof>" }
    return "line=" + line
}

fun lineText(result: Result<String?, IoError>): String = when (result) {
    is Ok -> optionalLine(result.success)
    is Err -> describe(result.error)
}

fun main(): Unit {
    println(chunkText(stdin.readBytes(-1)))
    println(chunkText(stdin.readBytes(0)))
    println(lineText(stdin.readLine(100)))
    println(chunkText(stdin.readBytes(3)))
    println(lineText(stdin.readLine(100)))
    println(chunkText(stdin.readBytes(100)))
    println(chunkText(stdin.readBytes(100)))
    println(lineText(stdin.readLine(100)))
}
"#;

fn closed_stdin(executable: &Path) -> Output {
    let mut command = Command::new(executable);
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    // SAFETY: close(2) is async-signal-safe; it only closes the child's inherited stdin.
    unsafe {
        command.pre_exec(|| {
            libc::close(0);
            Ok(())
        });
    }
    command.output().expect("program must start")
}

const INFO_BODY: &str = r#"
fun streamKindName(kind: StreamKind): String = when (kind) {
    StreamKind.File -> "File"
    StreamKind.Directory -> "Directory"
    StreamKind.Pipe -> "Pipe"
    StreamKind.Terminal -> "Terminal"
    StreamKind.CharacterDevice -> "CharacterDevice"
    StreamKind.Socket -> "Socket"
    StreamKind.Other -> "Other"
}

fun field(value: Long?): String {
    if (value == null) { return "-" }
    return "${value}"
}

fun infoText(result: Result<StreamInfo, IoError>): String = when (result) {
    is Ok -> streamKindName(result.success.kind) + " size=" + field(result.success.size) + " position=" + field(result.success.position) + " block=${result.success.blockSize != null}"
    is Err -> describe(result.error)
}

fun say(text: String): Unit {
    val written = stderr.write(text)
}

fun main(): Unit {
    say("stdin " + infoText(stdin.info()) + " tty=${stdin.isTerminal()}\n")
    say("stdout " + infoText(stdout.info()) + " tty=${stdout.isTerminal()}\n")
    say("stderr " + infoText(stderr.info()) + " tty=${stderr.isTerminal()}\n")
}
"#;

/// 标准流信息：继承偏移的普通文件 stdin 报总大小与当前位置（不是剩余字节），管道无大小与位置，
/// 目录与字符设备如实分类，已关闭的流报 Other；没有终端时三条流都不是终端。
#[test]
fn standard_stream_info_reports_inherited_descriptors_in_both_entries() {
    let directory = TestDirectory::create();
    let data = directory.join("data");
    fs::create_dir(&data).unwrap();
    fs::write(data.join("text.txt"), "hello, world").unwrap();
    let entries = build_both_entries(&directory, &program(&data, INFO_BODY));
    for (label, executable) in entries {
        use std::io::{Seek, SeekFrom};
        let mut input = fs::File::open(data.join("text.txt")).unwrap();
        input.seek(SeekFrom::Start(5)).unwrap();
        let output = fs::File::create(data.join("out.txt")).unwrap();
        let ran = Command::new(&executable)
            .stdin(input)
            .stdout(output)
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        let report = String::from_utf8_lossy(&ran.stderr);
        let lines: Vec<&str> = report.lines().collect();
        assert_eq!(
            lines[0], "stdin File size=12 position=5 block=true tty=false",
            "{label}"
        );
        assert_eq!(
            lines[1], "stdout File size=0 position=0 block=true tty=false",
            "{label}"
        );
        assert!(
            lines[2].starts_with("stderr Pipe size=- position=- "),
            "{label}: {report}"
        );

        let piped = Command::new(&executable)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .output()
            .unwrap();
        let report = String::from_utf8_lossy(&piped.stderr);
        assert!(
            report.starts_with("stdin Pipe size=- position=- block=true tty=false\n"),
            "{label}: {report}"
        );
        assert!(
            report.contains("stdout CharacterDevice size=- position=- "),
            "{label}: {report}"
        );

        let directory_input = fs::File::open(&data).unwrap();
        let listed = Command::new(&executable)
            .stdin(directory_input)
            .stdout(Stdio::null())
            .output()
            .unwrap();
        let report = String::from_utf8_lossy(&listed.stderr);
        assert!(
            report.starts_with("stdin Directory size=- position=- "),
            "{label}: {report}"
        );

        let closed = closed_stdin(&executable);
        let report = String::from_utf8_lossy(&closed.stderr);
        assert!(
            report.starts_with("stdin Other stdin.info tty=false\n"),
            "{label}: {report}"
        );

        // socketpair 的一端作 stdin：Socket，无大小与位置。
        let (socket, _peer) = std::os::unix::net::UnixStream::pair().unwrap();
        let socketed = Command::new(&executable)
            .stdin(std::os::fd::OwnedFd::from(socket))
            .stdout(Stdio::null())
            .output()
            .unwrap();
        let report = String::from_utf8_lossy(&socketed.stderr);
        assert!(
            report.starts_with("stdin Socket size=- position=- "),
            "{label}: {report}"
        );
    }
}

/// 伪终端上三条流都是 Terminal 且 isTerminal 为真；判定只看宿主 isatty，不看 TERM 等环境变量。
#[test]
fn a_pseudo_terminal_is_reported_as_a_terminal_in_both_entries() {
    let directory = TestDirectory::create();
    let entries = build_both_entries(&directory, &program(&directory.join("data"), INFO_BODY));
    for (label, executable) in entries {
        let mut leader = 0;
        let mut follower = 0;
        // SAFETY: openpty writes two descriptors; null name/termios/winsize are permitted.
        let status = unsafe {
            libc::openpty(
                &mut leader,
                &mut follower,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(status, 0, "openpty: {}", std::io::Error::last_os_error());
        use std::os::fd::{FromRawFd, OwnedFd};
        // SAFETY: openpty returned fresh descriptors owned by this test.
        let (leader, follower) =
            unsafe { (OwnedFd::from_raw_fd(leader), OwnedFd::from_raw_fd(follower)) };
        let child = Command::new(&executable)
            .env_remove("TERM")
            .stdin(follower.try_clone().unwrap())
            .stdout(follower.try_clone().unwrap())
            .stderr(follower)
            .spawn()
            .unwrap();
        let mut leader = fs::File::from(leader);
        // 子进程运行期间就读取：Darwin 在最后一个 follower 关闭后丢弃未读内容，退出后再读只得到 EOF。
        // 读到三行即停；全部关闭后 Linux 报 EIO、Darwin 报 EOF，都结束读取。
        let reader = std::thread::spawn(move || {
            use std::io::Read;
            let mut seen = Vec::new();
            let mut buffer = [0u8; 4096];
            while seen.iter().filter(|byte| **byte == b'\n').count() < 3 {
                match leader.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => seen.extend_from_slice(&buffer[..count]),
                }
            }
            seen
        });
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(0), "{label}");
        let seen = reader.join().unwrap();
        let report = String::from_utf8_lossy(&seen).replace('\r', "");
        for stream in ["stdin", "stdout", "stderr"] {
            assert!(
                report.contains(&format!(
                    "{stream} Terminal size=- position=- block=true tty=true\n"
                )),
                "{label}: {report}"
            );
        }
    }
}

/// 不存在为 null、空值为空 String；多字节 UTF-8 原样返回，非 UTF-8 报 InvalidEncoding；空名、含 `=`
/// 或 NUL 的名字在访问宿主前报 InvalidInput；错误的 path 为 null。
#[test]
fn getenv_distinguishes_missing_empty_and_invalid_values_in_both_entries() {
    for_both_entries(
        r#"
fun optionalValue(value: String?): String {
    if (value == null) { return "absent" }
    return "[" + value + "]"
}

fun envText(name: String): String {
    val r = getenv(name)
    return when (r) {
        is Ok -> optionalValue(r.success)
        is Err -> describe(r.error) + " path=${r.error.path == null}"
    }
}

fun main(): Unit {
    println(envText("KOVEN_SET"))
    println(envText("KOVEN_EMPTY"))
    println(envText("KOVEN_UNSET"))
    println(envText("KOVEN_UTF8"))
    println(envText("KOVEN_BAD"))
    println(envText(""))
    println(envText("A=B"))
    println(envText("KOVEN_SET\0"))
}
"#,
        |_| {},
        |executable, _| {
            Command::new(executable)
                .env_remove("KOVEN_UNSET")
                .env("KOVEN_SET", "value")
                .env("KOVEN_EMPTY", "")
                .env("KOVEN_UTF8", "é€")
                .env("KOVEN_BAD", OsStr::from_bytes(b"\xff"))
                .output()
                .unwrap()
        },
        "[value]\n[]\nabsent\n[é€]\nInvalidEncoding getenv path=true\nInvalidInput getenv path=true\n\
         InvalidInput getenv path=true\nInvalidInput getenv path=true\n",
        "",
    );
}

/// 立即返回、`?` 提前返回、移入容器与覆盖都恰好关闭一次；同一路径的两个读流各有独立位置；
/// 结束时 `/proc/self/fd` 数量回到起点。
#[test]
fn file_source_lifecycle_releases_every_descriptor_in_both_entries() {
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

fun report(result: Result<Unit, IoError>): String = when (result) {
    is Ok -> "ok"
    is Err -> describe(result.error)
}

fun opened(path: String): Result<FileSource, IoError> = File.source(path)

fun openedThenDropped(path: String): String {
    val r = opened(path)
    return when (r) {
        is Ok -> "opened"
        is Err -> describe(r.error)
    }
}

fun early(path: String, fail: Boolean): Result<Unit, IoError> {
    val s = File.source(path)?
    val first = s.read(1)?
    if (fail) {
        File.source(ROOT + "/missing")?
    }
    s.close()?
    return Ok(Unit)
}

fun moved(path: String): Result<Unit, IoError> {
    val a = File.source(path)?
    val b = File.source(path)?
    var list: MutableList<FileSource> = mutableListOf()
    list.add(a)
    list.add(b)
    return Ok(Unit)
}

fun independent(path: String): Result<String, IoError> {
    val a = File.source(path)?
    val b = File.source(path)?
    val x = a.read(5)?
    val y = b.read(2)?
    val z = a.read(2)?
    a.close()?
    b.close()?
    return Ok(optionalChunk(x) + optionalChunk(y) + optionalChunk(z))
}

fun overwrite(path: String): Result<Unit, IoError> {
    var s = File.source(path)?
    s = File.source(path)?
    s.close()?
    return Ok(Unit)
}

fun main(): Unit {
    val base = openFds()
    val path = ROOT + "/text.txt"
    println(openedThenDropped(path))
    println(report(early(path, true)))
    println(report(early(path, false)))
    println(report(moved(path)))
    println(report(overwrite(path)))
    val r = independent(path)
    println(when (r) {
        is Ok -> r.success
        is Err -> describe(r.error)
    })
    println("leaked=${openFds() - base}")
}
"#,
        sample_files,
        plain,
        "opened\nNotFound File.source\nok\nok\nok\n[104 101 108 108 111][104 101][44 32]\nleaked=0\n",
        "",
    );
}

/// 关闭后使用与重复关闭报 L0131，活动借用期间关闭报 L0135；用户源码不能解构或读取 `FileSource`
/// 的私有字段、命名 `FileHandle`、直接调用六个新增宿主原语或句柄解码原语。
#[test]
fn file_source_lifetime_and_privacy_are_checked_at_compile_time() {
    let directory = TestDirectory::create();
    let cases = [
        ("s.close()?\n    val x = s.read(1)?", "error[L0131]"),
        ("s.close()?\n    s.close()?", "error[L0131]"),
        (
            "borrow val view = s\n    s.close()?\n    val x = view.read(1)?",
            "error[L0135]",
        ),
        ("val (h, p) = s", "error[L0080]"),
        ("println(s.path)", "error[L0080]"),
        ("val h: FileHandle? = null", "error[L0080]"),
        ("val n = fileSourceOpen(path)", "error[L0164]"),
        ("val n = fileSourceRead(s, 1)", "error[L0164]"),
        ("val n = fileLoadedSize(0L)", "error[L0164]"),
        ("val n = stdinReadBytes(1)", "error[L0164]"),
        ("val n = streamInfo(0)", "error[L0164]"),
        ("val n = streamIsTerminal(0)", "error[L0164]"),
        ("val n = environmentRead(path)", "error[L0164]"),
    ];
    for (index, (statements, code)) in cases.iter().enumerate() {
        let body = format!(
            "fun f(path: String): Result<Unit, IoError> {{\n    val s = File.source(path)?\n    {statements}\n    return Ok(Unit)\n}}\nfun main(): Unit {{}}\n"
        );
        let source = directory.join(&format!("case{index}.ko"));
        fs::write(&source, program(&directory.join("data"), &body)).unwrap();
        let checked = run([OsStr::new("check"), source.as_os_str()]);
        let stderr = String::from_utf8_lossy(&checked.stderr);
        assert_eq!(checked.status.code(), Some(1), "{statements}: {checked:?}");
        assert!(stderr.contains(code), "{statements}: {stderr}");
    }
}

/// 宿主读取失败（Linux 上 `/proc/self/mem` 在未映射的偏移 0 处 read 报 EIO）按宿主原因表归为 Other，
/// `path` 为打开时的原路径；失败不消费读流，之后仍可正常关闭。
#[test]
fn file_source_read_failures_keep_the_source_closable_in_both_entries() {
    if !Path::new("/proc/self/mem").exists() {
        eprintln!("skipped: /proc/self/mem is not available");
        return;
    }
    for_both_entries(
        r#"
fun optionalPath(path: String?): String {
    if (path == null) { return "path=-" }
    return "path=" + path
}

fun probe(path: String): Result<Unit, IoError> {
    val source = File.source(path)?
    val r = source.read(16)
    println(when (r) {
        is Ok -> "read"
        is Err -> describe(r.error) + " " + optionalPath(r.error.path)
    })
    source.close()?
    println("closed")
    return Ok(Unit)
}

fun main(): Unit {
    val r = probe("/proc/self/mem")
}
"#,
        |_| {},
        plain,
        "Other FileSource.read path=/proc/self/mem\nclosed\n",
        "",
    );
}
