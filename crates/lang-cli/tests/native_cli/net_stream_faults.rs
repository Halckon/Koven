//! NET1 第 2 步：`TcpStream` 读写在受控宿主故障下的行为（Guide v0.87，SPEC-0971 §5）。
//!
//! 测试时用 `cc` 把 LD_PRELOAD 垫片编译进临时目录。垫片只包装 Koven 程序实际链接的 `send`／`recv`
//! （动态链接 libc，`nm -D` 只见这两个收发符号），并只对 socket 描述符按环境变量注入故障：
//!
//! - `SHIM_SEND_MAX=n`：每次 send 最多交给宿主 n 字节（短写）。
//! - `SHIM_SEND_BUDGET=n`：累计放行 n 字节后，send 不再调用宿主：`SHIM_SEND_FAULT` 未设或为 0 时
//!   返回 0（零进度），否则返回 -1 并置 errno 为该值。
//! - `SHIM_RECV_PASS=k`、`SHIM_RECV_FAULT=errno`：前 k 次 recv 照常，之后返回 -1 并置 errno，不触碰
//!   调用方缓冲区。
//! - `SHIM_LOG=path`：每次调用追加一行 `send <请求长度> <返回值> <flags> [errno]` 或
//!   `recv <请求长度> <返回值> [errno]`，测试据此确认垫片确已插入且没有空转。
//! - `SHIM_CALL_LIMIT`（默认 10000）：调用次数超限即以 97 退出，把空转变成确定的失败。
//!
//! 对端是测试进程里的宿主 socket（不受 LD_PRELOAD 影响），按字节校验真正到达的内容。
use std::{
    ffi::OsStr,
    fs,
    io::{Read, Write},
    net::TcpListener as HostListener,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use super::{TestDirectory, run};

const SHIM_SOURCE: &str = r#"
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <unistd.h>

static long long sent_total;
static long long send_calls;
static long long recv_calls;

static long long setting(const char *name, long long fallback) {
    const char *text = getenv(name);
    return text == NULL || *text == '\0' ? fallback : atoll(text);
}

static int is_socket(int fd) {
    struct stat st;
    return fstat(fd, &st) == 0 && S_ISSOCK(st.st_mode);
}

static void note(const char *format, ...) {
    const char *path = getenv("SHIM_LOG");
    if (path == NULL) return;
    char line[160];
    va_list args;
    va_start(args, format);
    int size = vsnprintf(line, sizeof line, format, args);
    va_end(args);
    if (size <= 0) return;
    if ((size_t)size >= sizeof line) size = (int)sizeof line - 1;
    int fd = open(path, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0600);
    if (fd < 0) return;
    (void)!write(fd, line, (size_t)size);
    close(fd);
}

static void guard(long long calls) {
    if (calls > setting("SHIM_CALL_LIMIT", 10000)) {
        note("spin\n");
        _exit(97);
    }
}

ssize_t send(int fd, const void *buf, size_t len, int flags) {
    static ssize_t (*real)(int, const void *, size_t, int);
    if (real == NULL) real = (ssize_t (*)(int, const void *, size_t, int))dlsym(RTLD_NEXT, "send");
    if (!is_socket(fd)) return real(fd, buf, len, flags);
    guard(++send_calls);
    size_t allowed = len;
    long long most = setting("SHIM_SEND_MAX", 0);
    if (most > 0 && (long long)allowed > most) allowed = (size_t)most;
    long long budget = setting("SHIM_SEND_BUDGET", -1);
    if (budget >= 0) {
        long long left = budget - sent_total;
        if (left <= 0) {
            long long fault = setting("SHIM_SEND_FAULT", 0);
            if (fault == 0) {
                note("send %zu 0 %#x\n", len, flags);
                return 0;
            }
            note("send %zu -1 %#x %lld\n", len, flags, fault);
            errno = (int)fault;
            return -1;
        }
        if ((long long)allowed > left) allowed = (size_t)left;
    }
    ssize_t result = real(fd, buf, allowed, flags);
    int saved = errno;
    if (result > 0) sent_total += result;
    note("send %zu %zd %#x\n", len, result, flags);
    errno = saved;
    return result;
}

ssize_t recv(int fd, void *buf, size_t len, int flags) {
    static ssize_t (*real)(int, void *, size_t, int);
    if (real == NULL) real = (ssize_t (*)(int, void *, size_t, int))dlsym(RTLD_NEXT, "recv");
    if (!is_socket(fd)) return real(fd, buf, len, flags);
    guard(++recv_calls);
    long long fault = setting("SHIM_RECV_FAULT", 0);
    if (fault != 0 && recv_calls > setting("SHIM_RECV_PASS", 0)) {
        note("recv %zu -1 %lld\n", len, fault);
        errno = (int)fault;
        return -1;
    }
    ssize_t result = real(fd, buf, len, flags);
    int saved = errno;
    note("recv %zu %zd\n", len, result);
    errno = saved;
    return result;
}
"#;

const PRELUDE: &str = r#"
import koven.net.*

fun done(): Unit {}

fun kindName(error: NetError): String = when (error.kind) {
    NetErrorKind.Other -> "other"
    NetErrorKind.BrokenPipe -> "broken-pipe"
    NetErrorKind.ConnectionReset -> "reset"
    else -> "unexpected"
}

fun describe(error: NetError): String = kindName(error) + " " + error.operation
"#;

/// 写方程序：先 `write` 一次，再对同一块 `writeAll`，各自打印结果；块内容为 `index % 251`。
const WRITER: &str = r#"
fun send(): Result<Unit, NetError> {
    val stream = TcpStream.connect(SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), PORTu))?
    val block = Array<UByte>(SIZE, { index -> (index % 251).toUByte() })
    val once = stream.write(block)
    when (once) {
        is Ok -> println("wrote " + "${once.success}")
        is Err -> println(describe(once.error))
    }
    val all = stream.writeAll(block)
    when (all) {
        is Ok -> println("wrote all")
        is Err -> println(describe(all.error))
    }
    return Ok(done())
}

fun main(): Unit {
    val r = send()
    if (r is Ok) { println("ok") } else { println("err") }
}
"#;

const BLOCK: usize = 1000;
const NOSIGNAL: libc::c_int = libc::MSG_NOSIGNAL;

static NEXT_SHIM: AtomicU64 = AtomicU64::new(0);

/// 编译好的垫片；所在目录路径不含空格或冒号（LD_PRELOAD 以二者分隔条目）。
struct Shim {
    directory: PathBuf,
    library: PathBuf,
}

impl Shim {
    /// `cc` 不可用时返回 None（调用方跳过）；可用但编译失败则断言失败。
    fn compile() -> Option<Self> {
        if Command::new("cc").arg("--version").output().is_err() {
            eprintln!("skipping: `cc` is unavailable, cannot build the LD_PRELOAD shim");
            return None;
        }
        let directory = std::env::temp_dir().join(format!(
            "koven-net-fault-shim-{}-{}",
            std::process::id(),
            NEXT_SHIM.fetch_add(1, Ordering::Relaxed)
        ));
        let text = directory.to_str().expect("temp path must be UTF-8");
        assert!(!text.contains([' ', ':']), "LD_PRELOAD cannot name {text}");
        fs::create_dir(&directory).expect("shim directory must be creatable");
        let source = directory.join("shim.c");
        fs::write(&source, SHIM_SOURCE).unwrap();
        let library = directory.join("shim.so");
        let compiled = Command::new("cc")
            .args(["-shared", "-fPIC", "-O2", "-Wall", "-Wextra", "-o"])
            .arg(&library)
            .arg(&source)
            .arg("-ldl")
            .output()
            .expect("cc must start");
        assert!(compiled.status.success(), "{compiled:?}");
        Some(Self { directory, library })
    }

    /// 以垫片运行程序，返回输出与垫片日志行；超时即杀掉子进程并失败（防止空转挂住测试）。
    fn run(&self, executable: &Path, settings: &[(&str, &str)]) -> (Output, Vec<String>) {
        let log = self.directory.join(format!(
            "calls-{}.log",
            NEXT_SHIM.fetch_add(1, Ordering::Relaxed)
        ));
        let mut command = Command::new(executable);
        command
            .env("LD_PRELOAD", &self.library)
            .env("SHIM_LOG", &log)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (name, value) in settings {
            command.env(name, value);
        }
        let mut child = command.spawn().expect("program must start");
        let timeout = Duration::from_secs(60);
        let start = Instant::now();
        while child.try_wait().expect("child status").is_none() {
            if start.elapsed() >= timeout {
                child.kill().expect("stop only this timed out child");
                let output = child.wait_with_output().expect("reap timed out child");
                panic!("{} exceeded {timeout:?}: {output:?}", executable.display());
            }
            thread::sleep(Duration::from_millis(10));
        }
        let output = child.wait_with_output().expect("reap program");
        let calls = fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect();
        (output, calls)
    }
}

impl Drop for Shim {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.directory).expect("owned shim directory must be removable");
    }
}

/// 构建单文件程序；返回的目录须活到运行结束。
fn build(source_text: &str) -> (TestDirectory, PathBuf) {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(&source, source_text).unwrap();
    let executable = directory.join("main");
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "{built:?}");
    (directory, executable)
}

/// 构建写方程序，连接到返回的宿主监听器。
fn writer() -> (HostListener, TestDirectory, PathBuf) {
    let host = HostListener::bind("127.0.0.1:0").expect("host loopback must be available");
    let port = host.local_addr().unwrap().port();
    let source = format!("{PRELUDE}{WRITER}")
        .replace("PORT", &port.to_string())
        .replace("SIZE", &BLOCK.to_string());
    let (directory, executable) = build(&source);
    (host, directory, executable)
}

/// 宿主接受一条连接并读到 EOF（程序在作用域结束时关闭流）。
fn collect(host: &HostListener) -> JoinHandle<Vec<u8>> {
    let host = host.try_clone().expect("host listener must clone");
    thread::spawn(move || {
        let (mut stream, _) = host.accept().expect("program must connect");
        let mut received = Vec::new();
        stream.read_to_end(&mut received).expect("read to EOF");
        received
    })
}

fn block() -> Vec<u8> {
    (0..BLOCK).map(|index| (index % 251) as u8).collect()
}

fn sent(requested: usize, returned: usize) -> String {
    format!("send {requested} {returned} {NOSIGNAL:#x}")
}

/// 以给定设置运行写方程序，返回 stdout、垫片日志与宿主收到的字节。
fn run_writer(
    shim: &Shim,
    host: &HostListener,
    executable: &Path,
    settings: &[(&str, &str)],
) -> (String, Vec<String>, Vec<u8>) {
    let reader = collect(host);
    let (output, calls) = shim.run(executable, settings);
    let received = reader.join().expect("host reader thread");
    assert_eq!(output.status.code(), Some(0), "{output:?} {calls:?}");
    (
        String::from_utf8(output.stdout).expect("UTF-8 stdout"),
        calls,
        received,
    )
}

#[test]
fn short_writes_report_the_host_count_and_write_all_resubmits_each_remaining_suffix() {
    // 宿主每次最多接受 7 字节：write 返回宿主报告的 7；writeAll 每次只提交剩余后缀（1000、993、…、6），
    // 持续推进到全部送达。宿主按序收到 block[..7] 与完整 block，每次 send 带 MSG_NOSIGNAL。
    let Some(shim) = Shim::compile() else { return };
    let (host, _directory, executable) = writer();
    let (stdout, calls, received) =
        run_writer(&shim, &host, &executable, &[("SHIM_SEND_MAX", "7")]);
    assert_eq!(stdout, "wrote 7\nwrote all\nok\n", "{calls:?}");
    let mut expected_calls = vec![sent(BLOCK, 7)];
    let mut remaining = BLOCK;
    while remaining > 0 {
        let step = remaining.min(7);
        expected_calls.push(sent(remaining, step));
        remaining -= step;
    }
    assert_eq!(calls, expected_calls);
    let block = block();
    let mut expected = block[..7].to_vec();
    expected.extend_from_slice(&block);
    assert_eq!(received, expected);
}

#[test]
fn zero_progress_from_the_host_fails_write_and_write_all_without_retrying() {
    // 宿主 send 返回 0：write 与 writeAll 各调用一次宿主后得到 Err(Other)，不空转；没有字节送达。
    let Some(shim) = Shim::compile() else { return };
    let (host, _directory, executable) = writer();
    let (stdout, calls, received) =
        run_writer(&shim, &host, &executable, &[("SHIM_SEND_BUDGET", "0")]);
    assert_eq!(
        stdout, "other TcpStream.write\nother TcpStream.writeAll\nok\n",
        "{calls:?}"
    );
    assert_eq!(calls, [sent(BLOCK, 0), sent(BLOCK, 0)]);
    assert!(received.is_empty(), "{received:?}");

    // 先有进度再零进度：write 短写 7 字节；writeAll 推进 3 字节后宿主返回 0，得到 Err(Other)，
    // 不再重试。宿主恰好收到这 10 字节。
    let (stdout, calls, received) = run_writer(
        &shim,
        &host,
        &executable,
        &[("SHIM_SEND_BUDGET", "10"), ("SHIM_SEND_MAX", "7")],
    );
    assert_eq!(
        stdout, "wrote 7\nother TcpStream.writeAll\nok\n",
        "{calls:?}"
    );
    assert_eq!(calls, [sent(BLOCK, 7), sent(BLOCK, 3), sent(BLOCK - 3, 0)]);
    let block = block();
    assert_eq!(received, [&block[..7], &block[..3]].concat());
}

#[test]
fn an_error_after_partial_progress_fails_write_all_with_the_host_kind() {
    // 宿主每次接受 4 字节、累计 10 字节后以 errno 失败：write 短写 4；writeAll 推进 4、2 字节后
    // 得到对应种类的 Err，operation 为 TcpStream.writeAll；失败后不再调用宿主，已交出的前缀恰好送达。
    let Some(shim) = Shim::compile() else { return };
    let (host, _directory, executable) = writer();
    let block = block();
    for (errno, kind) in [
        (libc::EPIPE, "broken-pipe"),
        (libc::ECONNRESET, "reset"),
        (libc::ETIMEDOUT, "other"),
    ] {
        let fault = errno.to_string();
        let (stdout, calls, received) = run_writer(
            &shim,
            &host,
            &executable,
            &[
                ("SHIM_SEND_BUDGET", "10"),
                ("SHIM_SEND_MAX", "4"),
                ("SHIM_SEND_FAULT", &fault),
            ],
        );
        assert_eq!(
            stdout,
            format!("wrote 4\n{kind} TcpStream.writeAll\nok\n"),
            "errno {errno}: {calls:?}"
        );
        assert_eq!(
            calls,
            [
                sent(BLOCK, 4),
                sent(BLOCK, 4),
                sent(BLOCK - 4, 2),
                format!("send {} -1 {NOSIGNAL:#x} {errno}", BLOCK - 6),
            ],
            "errno {errno}"
        );
        assert_eq!(
            received,
            [&block[..4], &block[..6]].concat(),
            "errno {errno}"
        );
    }
}

#[test]
fn a_failed_read_leaves_every_element_of_the_buffer_unchanged() {
    // 16 元素数组先填互不相同的哨兵；第一次 read 照常读到宿主发来的前 n（1..=4）字节；第二次 recv
    // 被注入失败：read 得到对应种类的 Err，数组仍与第一次读后完全一致（前 n 个为数据，其余为哨兵）。
    let Some(shim) = Shim::compile() else { return };
    let host = HostListener::bind("127.0.0.1:0").expect("host loopback must be available");
    let port = host.local_addr().unwrap().port();
    let source = format!(
        "{PRELUDE}{}",
        r#"
fun sentinel(index: Int): UByte = ((index * 37 + 11) % 256).toUByte()

fun receive(): Result<Unit, NetError> {
    val stream = TcpStream.connect(SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), PORTu))?
    val ping = arrayOf<UByte>(112u, 105u, 110u, 103u)
    var buffer = Array<UByte>(16, { index -> sentinel(index) })
    val n = stream.read(&buffer)?
    if (n >= 1 && n <= 4) { println("first read") } else { println("first read out of range") }
    val failed = stream.read(&buffer)
    when (failed) {
        is Ok -> println("unexpected success")
        is Err -> println(describe(failed.error))
    }
    var changed = 0
    var index = 0
    while (index < 16) {
        if (index < n) {
            if (buffer[index] != ping[index]) { changed = changed + 1 }
        } else {
            if (buffer[index] != sentinel(index)) { changed = changed + 1 }
        }
        index = index + 1
    }
    println("changed " + "${changed}")
    return Ok(done())
}

fun main(): Unit {
    val r = receive()
    if (r is Ok) { println("ok") } else { println("err") }
}
"#
    )
    .replace("PORT", &port.to_string());
    let (_directory, executable) = build(&source);
    for (errno, kind) in [(libc::ECONNRESET, "reset"), (libc::EIO, "other")] {
        let peer = host.try_clone().expect("host listener must clone");
        let sender = thread::spawn(move || {
            let (mut stream, _) = peer.accept().expect("program must connect");
            stream.write_all(b"ping").expect("host send");
            let mut rest = Vec::new();
            stream.read_to_end(&mut rest).expect("read to EOF");
        });
        let fault = errno.to_string();
        let (output, calls) = shim.run(
            &executable,
            &[("SHIM_RECV_PASS", "1"), ("SHIM_RECV_FAULT", &fault)],
        );
        sender.join().expect("host sender thread");
        assert_eq!(output.status.code(), Some(0), "{output:?} {calls:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            format!("first read\n{kind} TcpStream.read\nchanged 0\nok\n"),
            "errno {errno}: {calls:?}"
        );
        assert_eq!(calls.len(), 2, "{calls:?}");
        let first: Vec<&str> = calls[0].split(' ').collect();
        assert!(
            matches!(first.as_slice(), ["recv", "16", n] if (1..=4).contains(&n.parse::<i32>().unwrap())),
            "{calls:?}"
        );
        assert_eq!(calls[1], format!("recv 16 -1 {errno}"));
    }
}
