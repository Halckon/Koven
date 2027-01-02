//! SPEC-1597：`IoError.reason` 的宿主原因与 `stdin.awaitBytes`（Guide 13 错误原因、非阻塞标准输入）。
//!
//! 每个程序在单文件与项目两种入口各构建一次。路径例子由宿主真实的软链、循环链接与超长名称产生
//! 原因，不按路径名称猜测；非阻塞例子由测试驱动配置管道的 O_NONBLOCK，被测程序本身不做转接。
use std::{
    fs,
    io::Write,
    os::{
        fd::{FromRawFd, OwnedFd},
        unix::{fs::symlink, process::CommandExt},
    },
    path::Path,
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

use super::{TestDirectory, net_timeout::build_both_entries};

const PRELUDE: &str = r#"
import koven.io.Directory
import koven.io.File
import koven.io.FileSink
import koven.io.IoError
import koven.io.IoErrorKind
import koven.io.IoErrorReason
import koven.io.stdin
import koven.io.stdout
import koven.io.stderr
import koven.io.StreamInfo

fun kindName(kind: IoErrorKind): String = when (kind) {
    IoErrorKind.InvalidInput -> "InvalidInput"
    IoErrorKind.NotFound -> "NotFound"
    IoErrorKind.PermissionDenied -> "PermissionDenied"
    IoErrorKind.InvalidEncoding -> "InvalidEncoding"
    IoErrorKind.LimitExceeded -> "LimitExceeded"
    IoErrorKind.Interrupted -> "Interrupted"
    IoErrorKind.Other -> "Other"
}

fun reasonName(reason: IoErrorReason): String = when (reason) {
    IoErrorReason.Unspecified -> "Unspecified"
    IoErrorReason.NotFound -> "NotFound"
    IoErrorReason.NotADirectory -> "NotADirectory"
    IoErrorReason.LinkLoop -> "LinkLoop"
    IoErrorReason.NameTooLong -> "NameTooLong"
    IoErrorReason.WouldBlock -> "WouldBlock"
    IoErrorReason.BadHandle -> "BadHandle"
    IoErrorReason.NotSeekable -> "NotSeekable"
    IoErrorReason.AlreadyExists -> "AlreadyExists"
    IoErrorReason.IsDirectory -> "IsDirectory"
    IoErrorReason.NoSpace -> "NoSpace"
    IoErrorReason.ReadOnlyFilesystem -> "ReadOnlyFilesystem"
    IoErrorReason.CrossDevice -> "CrossDevice"
    IoErrorReason.DirectoryNotEmpty -> "DirectoryNotEmpty"
    IoErrorReason.BrokenPipe -> "BrokenPipe"
}

fun describe(err: IoError): String = err.operation + " " + kindName(err.kind) + " " + reasonName(err.reason)

fun unitText(result: Result<Unit, IoError>): String = when (result) {
    is Ok -> "ok"
    is Err -> describe(result.error)
}

fun chunkText(result: Result<Array<UByte>?, IoError>): String = when (result) {
    is Ok -> if (result.success == null) "eof" else "bytes"
    is Err -> describe(result.error)
}
"#;

fn program(root: &Path, body: &str) -> String {
    let root = root.to_str().expect("UTF-8 test directory");
    format!("{PRELUDE}\nconst val ROOT: String = \"{root}\"\n{body}")
}

/// 构建两个入口，每个入口用 `launch` 运行一次并核对退出码、stdout 与 stderr。
fn for_both_entries(
    body: &str,
    prepare: impl Fn(&Path),
    launch: impl Fn(&Path) -> Output,
    expected_code: i32,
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
        let output = launch(&executable);
        assert_eq!(
            output.status.code(),
            Some(expected_code),
            "{label}: {output:?}"
        );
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

fn plain(executable: &Path) -> Output {
    Command::new(executable)
        .stdin(Stdio::null())
        .output()
        .expect("program must start")
}

fn path_fixture(data: &Path) {
    fs::write(data.join("plain"), "hi\n").unwrap();
    symlink("plain", data.join("file-link")).unwrap();
    symlink("loop-b", data.join("loop-a")).unwrap();
    symlink("loop-a", data.join("loop-b")).unwrap();
    symlink("x".repeat(300), data.join("long-link")).unwrap();
    fs::create_dir(data.join("dir")).unwrap();
}

/// 经由指向普通文件的软链再取子路径是 ENOTDIR（仍归 NotFound），真正缺失是 ENOENT；循环链接与
/// 指向超长名称的链接保留 Other 分类并给出 LinkLoop、NameTooLong；目录仍是 Other 且原因 Unspecified。
/// 不跟随末段链接的 linkMetadata 对循环与超长链接本身成功。
#[test]
fn path_failures_carry_host_reasons_in_both_entries() {
    for_both_entries(
        r#"
fun probe(name: String) {
    val path = ROOT + "/" + name
    val text = File.readText(path, 1024)
    val readLine = when (text) {
        is Ok -> "ok"
        is Err -> describe(text.error)
    }
    val meta = File.metadata(path)
    val metaLine = when (meta) {
        is Ok -> "ok"
        is Err -> describe(meta.error)
    }
    val link = File.linkMetadata(path)
    val linkLine = when (link) {
        is Ok -> "ok"
        is Err -> describe(link.error)
    }
    val source = File.source(path)
    val sourceLine = when (source) {
        is Ok -> "ok"
        is Err -> describe(source.error)
    }
    val listing = Directory.list(path, 10)
    val listLine = when (listing) {
        is Ok -> "ok"
        is Err -> describe(listing.error)
    }
    println(name + ": " + readLine + " | " + metaLine + " | " + linkLine + " | " + sourceLine + " | " + listLine)
}

fun main() {
    probe("file-link/child")
    probe("missing/child")
    probe("loop-a")
    probe("long-link")
    probe("dir")
    println(unitText(File.writeText(ROOT + "/file-link/child", "x")))
    println(unitText(Directory.createAll(ROOT + "/file-link/child/deeper")))
    println(unitText(Directory.create(ROOT + "/file-link/child")))
    println(unitText(File.sync(ROOT + "/loop-a")))
}
"#,
        path_fixture,
        plain,
        0,
        "file-link/child: File.readText NotFound NotADirectory | File.metadata NotFound NotADirectory | \
         File.linkMetadata NotFound NotADirectory | File.source NotFound NotADirectory | \
         Directory.list NotFound NotADirectory\n\
         missing/child: File.readText NotFound NotFound | File.metadata NotFound NotFound | \
         File.linkMetadata NotFound NotFound | File.source NotFound NotFound | Directory.list NotFound NotFound\n\
         loop-a: File.readText Other LinkLoop | File.metadata Other LinkLoop | ok | File.source Other LinkLoop | \
         Directory.list Other LinkLoop\n\
         long-link: File.readText Other NameTooLong | File.metadata Other NameTooLong | ok | \
         File.source Other NameTooLong | Directory.list Other NameTooLong\n\
         dir: File.readText Other IsDirectory | ok | ok | File.source Other IsDirectory | ok\n\
         File.writeText NotFound NotADirectory\n\
         Directory.createAll Other AlreadyExists\n\
         Directory.create NotFound NotADirectory\n\
         File.sync Other LinkLoop\n",
        "",
    );
}

/// 库自身检查产生的错误原因为 Unspecified；用户可以五参构造 IoError，Display 不含原因。
#[test]
fn library_checks_and_user_errors_keep_unspecified_reason_in_both_entries() {
    for_both_entries(
        r#"
fun main() {
    println(unitText(File.writeText(ROOT + "/a\0b", "x")))
    val tooBig = File.readBytes(ROOT + "/big", 1)
    when (tooBig) {
        is Ok -> println("ok")
        is Err -> println(describe(tooBig.error))
    }
    println(unitText(Directory.create(ROOT + "/big")))
    val manual = IoError(IoErrorKind.Other, "manual", null, "message", IoErrorReason.WouldBlock)
    println(describe(manual) + " " + manual.toString())
}
"#,
        |data| fs::write(data.join("big"), "abc").unwrap(),
        plain,
        0,
        "File.writeText InvalidInput Unspecified\nFile.readBytes LimitExceeded Unspecified\n\
         Directory.create Other AlreadyExists\nmanual Other WouldBlock manual: message\n",
        "",
    );
}

const COUNT_BODY: &str = r#"
fun count(): Result<String, IoError> {
    var total = 0
    var words = 0
    var inWord = false
    while (true) {
        val maybe = stdin.awaitBytes(7)?
        val bytes = maybe ?: break
        var index = 0
        while (index < bytes.size) {
            val c = bytes[index].toInt()
            total = total + 1
            val space = c == 32 || c == 10 || c == 9
            if (!space && !inWord) { words = words + 1 }
            inWord = !space
            index = index + 1
        }
    }
    return Ok("bytes=${total} words=${words}")
}

fun main(): Result<Unit, IoError> {
    val line = count()?
    println(line)
    return Ok(Unit)
}
"#;

/// 一段写入：先等待，再写入数据；`None` 表示关闭写端。
type Step = (u64, Option<&'static [u8]>);

/// close-on-exec 的管道：子进程只经 dup2 得到其中一端，不会意外持有另一端而等不到 EOF。
fn pipe() -> (OwnedFd, OwnedFd) {
    use std::os::fd::AsRawFd;
    let mut fds = [0; 2];
    // SAFETY: pipe(2) fills two fresh descriptors that we immediately own.
    assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
    let ends = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
    for fd in [&ends.0, &ends.1] {
        // SAFETY: fcntl on a descriptor we own.
        assert_eq!(
            unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) },
            0
        );
    }
    ends
}

fn nonblocking_pipe() -> (OwnedFd, OwnedFd) {
    let (read, write) = pipe();
    set_nonblocking(&read);
    (read, write)
}

fn set_nonblocking(fd: &OwnedFd) {
    use std::os::fd::AsRawFd;
    // SAFETY: fcntl on a descriptor we own.
    unsafe {
        let flags = libc::fcntl(fd.as_raw_fd(), libc::F_GETFL);
        assert!(flags >= 0);
        assert_eq!(
            libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK),
            0
        );
    }
}

fn run_with_writer(executable: &Path, steps: &[Step]) -> Output {
    let (read, write) = nonblocking_pipe();
    let mut child = Command::new(executable)
        .stdin(Stdio::from(read))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("program must start");
    let mut writer = Some(fs::File::from(write));
    for (delay, data) in steps {
        thread::sleep(Duration::from_millis(*delay));
        match data {
            Some(bytes) => writer.as_mut().unwrap().write_all(bytes).unwrap(),
            None => drop(writer.take()),
        }
    }
    drop(writer);
    // 有界等待：输出很短，不会写满管道；超时即杀掉子进程并失败，不会挂住测试。
    let started = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed() > Duration::from_secs(20) {
            child.kill().unwrap();
            panic!("program did not finish: {:?}", child.wait_with_output());
        }
        thread::sleep(Duration::from_millis(20));
    }
    child.wait_with_output().expect("program must finish")
}

/// 非阻塞管道上的五种写入节奏（交接清单 countwords 非阻塞五例）：写端先空等再关闭、空等后写入、
/// 初始部分数据、UTF-8 标量跨两次写入、多次停顿。awaitBytes 等到数据或 EOF，结果与阻塞管道一致。
#[test]
fn await_bytes_waits_on_nonblocking_stdin_in_both_entries() {
    let cases: [(&[Step], &str); 5] = [
        (&[(300, None)], "bytes=0 words=0\n"),
        (
            &[(300, Some(b"hello world\n")), (50, None)],
            "bytes=12 words=2\n",
        ),
        (
            &[
                (0, Some(b"alpha be")),
                (300, Some(b"ta gamma\n")),
                (100, None),
            ],
            "bytes=17 words=3\n",
        ),
        (
            &[
                (0, Some(b"h\xc3")),
                (300, Some(b"\xa9llo w\xc3\xb6rld\n")),
                (50, None),
            ],
            "bytes=14 words=2\n",
        ),
        (
            &[
                (50, Some(b"a ")),
                (150, Some(b"b ")),
                (150, Some(b"c")),
                (150, Some(b"d\n")),
                (50, None),
            ],
            "bytes=7 words=3\n",
        ),
    ];
    let directory = TestDirectory::create();
    let entries = build_both_entries(&directory, &program(&directory.join("data"), COUNT_BODY));
    for (label, executable) in &entries {
        for (steps, expected) in cases {
            let output = run_with_writer(executable, steps);
            assert_eq!(output.status.code(), Some(0), "{label}: {output:?}");
            assert_eq!(String::from_utf8_lossy(&output.stdout), expected, "{label}");
            assert!(output.stderr.is_empty(), "{label}: {output:?}");
        }
        // 阻塞管道上与 readBytes 行为相同。
        let output = Command::new(executable)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .and_then(|mut child| {
                child.stdin.take().unwrap().write_all(b"one two three\n")?;
                child.wait_with_output()
            })
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "bytes=14 words=3\n",
            "{label}"
        );
    }
}

const WAIT_BODY: &str = r#"
fun main(): Result<Unit, IoError> {
    println(chunkText(stdin.readBytes(4)))
    println(chunkText(stdin.awaitBytes(-1)))
    println(chunkText(stdin.awaitBytes(0)))
    println(chunkText(stdin.awaitBytes(4)))
    println(chunkText(stdin.awaitBytes(4)))
    return Ok(Unit)
}
"#;

/// 子进程的 stdout 按行送进通道，父进程以有界超时逐行等待，从而与子进程显式同步。
fn line_reader(stdout: std::process::ChildStdout) -> std::sync::mpsc::Receiver<String> {
    use std::io::BufRead;
    let (sender, receiver) = std::sync::mpsc::channel();
    thread::spawn(move || {
        for line in std::io::BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    receiver
}

fn next_line(lines: &std::sync::mpsc::Receiver<String>, label: &str) -> String {
    lines
        .recv_timeout(Duration::from_secs(10))
        .unwrap_or_else(|error| panic!("{label}: no line from child: {error}"))
}

/// 非阻塞空管道上：父进程先收到 readBytes 的 Other/WouldBlock（此时尚未写入任何字节，结果确定），
/// 以及 awaitBytes 负、零上限的结果；之后子进程停在 awaitBytes 等待。父进程确认它 1.5 秒后仍存活、
/// 且这段时间 CPU 远少于墙钟（不空转），再写入数据并关闭写端，核对其余输出、退出码与 stderr。
#[test]
fn await_bytes_waits_without_spinning_in_both_entries() {
    let directory = TestDirectory::create();
    let entries = build_both_entries(&directory, &program(&directory.join("data"), WAIT_BODY));
    for (label, executable) in &entries {
        let (read, write) = nonblocking_pipe();
        let mut child = Command::new(executable)
            .stdin(Stdio::from(read))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("program must start");
        let lines = line_reader(child.stdout.take().unwrap());
        assert_eq!(
            next_line(&lines, label),
            "stdin.readBytes Other WouldBlock",
            "{label}"
        );
        assert_eq!(
            next_line(&lines, label),
            "stdin.awaitBytes InvalidInput Unspecified",
            "{label}"
        );
        assert_eq!(next_line(&lines, label), "bytes", "{label}");
        let waited = Instant::now();
        thread::sleep(Duration::from_millis(1500));
        assert!(
            child.try_wait().unwrap().is_none(),
            "{label}: exited while waiting"
        );
        assert!(
            lines.try_recv().is_err(),
            "{label}: returned before any input"
        );
        let mut writer = fs::File::from(write);
        writer.write_all(b"abc").unwrap();
        assert_eq!(next_line(&lines, label), "bytes", "{label}");
        drop(writer);
        assert_eq!(next_line(&lines, label), "eof", "{label}");
        let (status, usage) = wait_with_usage(child.id() as libc::pid_t, label);
        let mut stderr = String::new();
        std::io::Read::read_to_string(&mut child.stderr.take().unwrap(), &mut stderr).unwrap();
        std::mem::forget(child);
        assert!(
            libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0,
            "{label}: {status}"
        );
        assert_eq!(stderr, "", "{label}");
        let cpu = Duration::from_secs((usage.ru_utime.tv_sec + usage.ru_stime.tv_sec) as u64)
            + Duration::from_micros((usage.ru_utime.tv_usec + usage.ru_stime.tv_usec) as u64);
        assert!(waited.elapsed() >= Duration::from_millis(1500));
        assert!(
            cpu < Duration::from_millis(500),
            "{label}: busy wait, cpu {cpu:?}"
        );
    }
}

/// 以 `WNOHANG` 轮询 `wait4` 收尸并取资源用量，至多等 [`EXIT_TIMEOUT`]；超时即 SIGKILL、收尸并让测试
/// 失败，异常程序不会挂住 CI。
fn wait_with_usage(pid: libc::pid_t, label: &str) -> (libc::c_int, libc::rusage) {
    let deadline = Instant::now() + EXIT_TIMEOUT;
    let mut status = 0;
    // SAFETY: an all-zero rusage is a valid out-parameter for wait4.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    loop {
        // SAFETY: pid is this test's unreaped child; status and usage are valid out-parameters.
        let reaped = unsafe { libc::wait4(pid, &mut status, libc::WNOHANG, &mut usage) };
        if reaped == pid {
            return (status, usage);
        }
        assert_eq!(reaped, 0, "{label}: wait4 failed");
        if Instant::now() >= deadline {
            // SAFETY: the child is not yet reaped, so pid still names it.
            unsafe {
                libc::kill(pid, libc::SIGKILL);
                libc::wait4(pid, &mut status, 0, &mut usage);
            }
            panic!("{label}: program did not exit within {EXIT_TIMEOUT:?}; killed");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

/// 最终收尸的上限；正常程序在写端关闭后立刻退出。
const EXIT_TIMEOUT: Duration = Duration::from_secs(10);

/// 永久句柄错误不等待、不空转：标准输入是管道写端时读报 BadHandle；标准输入已关闭时读与 info 都报
/// BadHandle。
#[test]
fn permanent_handle_errors_are_returned_in_both_entries() {
    let body = r#"
fun main() {
    println(chunkText(stdin.readBytes(4)))
    println(chunkText(stdin.awaitBytes(4)))
    val info = stdin.info()
    when (info) {
        is Ok -> println("info ok")
        is Err -> println(describe(info.error))
    }
}
"#;
    let directory = TestDirectory::create();
    let entries = build_both_entries(&directory, &program(&directory.join("data"), body));
    for (label, executable) in &entries {
        let (_read, write) = nonblocking_pipe();
        let output = Command::new(executable)
            .stdin(Stdio::from(write))
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "stdin.readBytes Other BadHandle\nstdin.awaitBytes Other BadHandle\ninfo ok\n",
            "{label}: write end"
        );
        let mut command = Command::new(executable);
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        // SAFETY: close(2) is async-signal-safe; it only closes the child's inherited stdin.
        unsafe {
            command.pre_exec(|| {
                libc::close(0);
                Ok(())
            });
        }
        let output = command.output().unwrap();
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "stdin.readBytes Other BadHandle\nstdin.awaitBytes Other BadHandle\nstdin.info Other BadHandle\n",
            "{label}: closed"
        );
    }
}

/// 标准输出写到写满的非阻塞管道报 Other/WouldBlock；标准输出已关闭报 Other/BadHandle。原因经 stderr 报告。
#[test]
fn standard_output_write_reasons_in_both_entries() {
    let body = r#"
fun main() {
    val result = stdout.write("x")
    val reported = stderr.write(unitText(result) + "\n")
}
"#;
    let directory = TestDirectory::create();
    let entries = build_both_entries(&directory, &program(&directory.join("data"), body));
    for (label, executable) in &entries {
        let (read, write) = pipe();
        set_nonblocking(&write);
        let mut full = fs::File::from(write);
        let block = [0u8; 4096];
        while full.write(&block).is_ok() {}
        while full.write(&block[..1]).is_ok() {}
        let output = Command::new(executable)
            .stdout(Stdio::from(full))
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        drop(read);
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            "stdout.write Other WouldBlock\n",
            "{label}: full pipe"
        );
        let mut command = Command::new(executable);
        command.stderr(Stdio::piped());
        // SAFETY: close(2) is async-signal-safe; it only closes the child's inherited stdout.
        unsafe {
            command.pre_exec(|| {
                libc::close(1);
                Ok(())
            });
        }
        let output = command.output().unwrap();
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            "stdout.write Other BadHandle\n",
            "{label}: closed"
        );
    }
}

/// 三个标准流的 info() 在该流已关闭时都报 Other/BadHandle（stdin 已在上一测试覆盖）。
#[test]
fn standard_stream_info_reports_bad_handle_when_closed_in_both_entries() {
    let body = r#"
fun infoText(result: Result<StreamInfo, IoError>): String = when (result) {
    is Ok -> "ok"
    is Err -> describe(result.error)
}

fun main() {
    val reported = stderr.write(infoText(stdout.info()) + "\n")
    val shown = stdout.write(infoText(stderr.info()) + "\n")
}
"#;
    let directory = TestDirectory::create();
    let entries = build_both_entries(&directory, &program(&directory.join("data"), body));
    for (label, executable) in &entries {
        for (closed, expected_out, expected_err) in [
            (1, "", "stdout.info Other BadHandle\n"),
            (2, "stderr.info Other BadHandle\n", ""),
        ] {
            let mut command = Command::new(executable);
            command.stdout(Stdio::piped()).stderr(Stdio::piped());
            // SAFETY: close(2) is async-signal-safe; it only closes one inherited standard stream.
            unsafe {
                command.pre_exec(move || {
                    libc::close(closed);
                    Ok(())
                });
            }
            let output = command.output().unwrap();
            assert_eq!(output.status.code(), Some(0), "{label}: {output:?}");
            assert_eq!(
                String::from_utf8_lossy(&output.stdout),
                expected_out,
                "{label}"
            );
            assert_eq!(
                String::from_utf8_lossy(&output.stderr),
                expected_err,
                "{label}"
            );
        }
    }
}

/// 对目录调用 File.writeText 与 File.sink 应返回 Other/IsDirectory。
#[test]
fn directory_write_and_sink_report_is_directory_reason_in_both_entries() {
    for_both_entries(
        r#"
fun sinkText(result: Result<FileSink, IoError>): String = when (result) {
    is Ok -> "ok"
    is Err -> describe(result.error)
}

fun main() {
    println(unitText(File.writeText(ROOT + "/dir", "x")))
    println(sinkText(File.sink(ROOT + "/dir", false)))
}
"#,
        |data| fs::create_dir(data.join("dir")).unwrap(),
        plain,
        0,
        "File.writeText Other IsDirectory\nFile.sink Other IsDirectory\n",
        "",
    );
}
