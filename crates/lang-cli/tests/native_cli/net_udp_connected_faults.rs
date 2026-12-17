//! SPEC-1031（NET3）：区间重载与 `ConnectedUdpSocket` 在受控宿主故障下的行为（Linux）。
//!
//! 测试时用 `cc` 把 LD_PRELOAD 垫片编译进临时目录（`preload_shim`）。垫片包装 Koven 程序实际链接的收发
//! 符号 `send`、`recv`、`sendto`、`recvmsg`，只对 socket 描述符生效，每次调用在 `SHIM_LOG` 追加
//! `<符号> <请求长度> <返回值> [errno]`。注入按环境变量对第 `FROM` 次起连续 `CALLS` 次（均默认 1）生效：
//!
//! - `SHIM_SEND_FAULT=errno`：`send` 不调用宿主，返回 -1 并置 errno（EINTR 即「宿主未发送」）。
//! - `SHIM_SEND_MAX=n`：`send` 只把前 n 字节交给宿主（短发送）。
//! - `SHIM_RECVMSG_FAULT=errno`：`recvmsg` 不调用宿主，返回 -1 并置 errno，不触碰任何缓冲区。
//! - `SHIM_CALL_LIMIT`（默认 10000）：调用次数超限即以 97 退出。
//!
//! 每个程序都构建单文件与项目两个入口，逐个注入。
use std::{
    ffi::OsStr,
    fs,
    io::ErrorKind,
    net::UdpSocket as HostSocket,
    path::{Path, PathBuf},
    time::Duration,
};

use super::{TestDirectory, preload_shim::Shim, run};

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

static long long send_calls;
static long long recvmsg_calls;
static long long other_calls;

static long long setting(const char *name, long long fallback) {
    const char *text = getenv(name);
    return text == NULL || *text == '\0' ? fallback : atoll(text);
}

static int is_socket(int fd) {
    struct stat st;
    return fstat(fd, &st) == 0 && S_ISSOCK(st.st_mode);
}

static int injected(long long call, const char *from, const char *calls) {
    long long first = setting(from, 1);
    return call >= first && call < first + setting(calls, 1);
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

static void logged(const char *name, size_t len, ssize_t result, int saved) {
    if (result < 0) {
        note("%s %zu -1 %d\n", name, len, saved);
    } else {
        note("%s %zu %zd\n", name, len, result);
    }
}

ssize_t send(int fd, const void *buf, size_t len, int flags) {
    static ssize_t (*real)(int, const void *, size_t, int);
    if (real == NULL) real = (ssize_t (*)(int, const void *, size_t, int))dlsym(RTLD_NEXT, "send");
    if (!is_socket(fd)) return real(fd, buf, len, flags);
    guard(++send_calls);
    size_t allowed = len;
    if (injected(send_calls, "SHIM_SEND_FROM", "SHIM_SEND_CALLS")) {
        long long fault = setting("SHIM_SEND_FAULT", 0);
        if (fault != 0) {
            note("send %zu -1 %lld\n", len, fault);
            errno = (int)fault;
            return -1;
        }
        long long most = setting("SHIM_SEND_MAX", -1);
        if (most >= 0 && (long long)allowed > most) allowed = (size_t)most;
    }
    ssize_t result = real(fd, buf, allowed, flags);
    int saved = errno;
    logged("send", len, result, saved);
    errno = saved;
    return result;
}

ssize_t recv(int fd, void *buf, size_t len, int flags) {
    static ssize_t (*real)(int, void *, size_t, int);
    if (real == NULL) real = (ssize_t (*)(int, void *, size_t, int))dlsym(RTLD_NEXT, "recv");
    if (!is_socket(fd)) return real(fd, buf, len, flags);
    guard(++other_calls);
    ssize_t result = real(fd, buf, len, flags);
    int saved = errno;
    logged("recv", len, result, saved);
    errno = saved;
    return result;
}

ssize_t sendto(int fd, const void *buf, size_t len, int flags, const struct sockaddr *to,
               socklen_t tolen) {
    static ssize_t (*real)(int, const void *, size_t, int, const struct sockaddr *, socklen_t);
    if (real == NULL)
        real = (ssize_t (*)(int, const void *, size_t, int, const struct sockaddr *, socklen_t))
            dlsym(RTLD_NEXT, "sendto");
    if (!is_socket(fd)) return real(fd, buf, len, flags, to, tolen);
    guard(++other_calls);
    ssize_t result = real(fd, buf, len, flags, to, tolen);
    int saved = errno;
    logged("sendto", len, result, saved);
    errno = saved;
    return result;
}

ssize_t recvmsg(int fd, struct msghdr *msg, int flags) {
    static ssize_t (*real)(int, struct msghdr *, int);
    if (real == NULL) real = (ssize_t (*)(int, struct msghdr *, int))dlsym(RTLD_NEXT, "recvmsg");
    if (!is_socket(fd)) return real(fd, msg, flags);
    guard(++recvmsg_calls);
    size_t len = msg->msg_iovlen > 0 ? msg->msg_iov[0].iov_len : 0;
    long long fault = setting("SHIM_RECVMSG_FAULT", 0);
    if (fault != 0 && injected(recvmsg_calls, "SHIM_RECVMSG_FROM", "SHIM_RECVMSG_CALLS")) {
        note("recvmsg %zu -1 %lld\n", len, fault);
        errno = (int)fault;
        return -1;
    }
    ssize_t result = real(fd, msg, flags);
    int saved = errno;
    logged("recvmsg", len, result, saved);
    errno = saved;
    return result;
}
"#;

const PRELUDE: &str = r#"
import koven.net.*

fun done(): Unit {}

fun loopback(): SocketAddr = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u)

fun sentinel(size: Int): Array<UByte> = Array<UByte>(size, { index -> 99u })

fun counting(size: Int): Array<UByte> = Array<UByte>(size, { index -> (index + 1).toUByte() })

fun kindName(error: NetError): String = when (error.kind) {
    NetErrorKind.InvalidInput -> "invalid"
    NetErrorKind.ConnectionRefused -> "refused"
    NetErrorKind.Other -> "other"
    else -> "unexpected"
}

fun describe(error: NetError): String = kindName(error) + " " + error.operation + " " + error.description

fun report(r: Result<Unit, NetError>): String = when (r) {
    is Ok -> "ok"
    is Err -> describe(r.error)
}

fun countText(n: Int): String = "ok " + "${n}"

fun counted(r: Result<Int, NetError>): String = when (r) {
    is Ok -> countText(r.success)
    is Err -> describe(r.error)
}

fun received(r: Result<Datagram, NetError>): String = when (r) {
    is Ok -> "received"
    is Err -> describe(r.error)
}

fun bytes(buffer: Array<UByte>): String {
    var text = ""
    var index = 0
    while (index < buffer.size) {
        text = text + " " + "${buffer[index]}"
        index = index + 1
    }
    return text
}
"#;

/// 每个区间重载的三种越界形状都不调用宿主：日志里只有随后那一次合法调用。
const BOUNDS: &str = r#"
fun bounds(): Result<Unit, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    val stream = TcpStream.connect(addr)?
    val server = listener.accept()?
    val udp = UdpSocket.bind(loopback())?
    val to = udp.localAddr()?
    val client = ConnectedUdpSocket.connect(to)?
    val data = counting(4)
    var buffer = sentinel(4)
    println(counted(stream.write(data, -1, 1)) + " / " + counted(stream.write(data, 2, 1)) + " / " + counted(stream.write(data, 0, 5)))
    println(report(stream.writeAll(data, -1, 1)) + " / " + report(stream.writeAll(data, 2, 1)) + " / " + report(stream.writeAll(data, 0, 5)))
    println(counted(server.read(&buffer, -1, 1)) + " / " + counted(server.read(&buffer, 2, 1)) + " / " + counted(server.read(&buffer, 0, 5)))
    println(report(udp.sendTo(data, -1, 1, to)) + " / " + report(udp.sendTo(data, 2, 1, to)) + " / " + report(udp.sendTo(data, 0, 5, to)))
    println(report(client.send(data, -1, 1)) + " / " + report(client.send(data, 2, 1)) + " / " + report(client.send(data, 0, 5)))
    println(counted(stream.write(data, 4, 4)) + " " + report(stream.writeAll(data, 1, 1)) + " " + counted(server.read(&buffer, 3, 3)))
    println("marker " + counted(stream.write(data, 1, 3)))
    client.close()?
    udp.close()?
    server.close()?
    stream.close()?
    listener.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(bounds()))
}
"#;

/// 已连接发送方：向宿主 socket 发一个 `SIZE` 字节报文（内容 1..=SIZE，以区间 [1, SIZE + 1) 发送），再发
/// 1 字节标记报文 200。
const SENDER: &str = r#"
fun send(): Result<Unit, NetError> {
    val socket = ConnectedUdpSocket.connect(SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), PORTu))?
    println(report(socket.send(Array<UByte>(SIZE + 2, { index -> index.toUByte() }), 1, SIZE + 1)))
    println(report(socket.send(Array<UByte>(1, { index -> 200u }))))
    socket.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(send()))
}
"#;

/// 已连接接收方：对端先发出 [1,2,3]、[42,42]、[7]，客户端用同一个 8 元素哨兵数组接收三次。
const RECEIVER: &str = r#"
fun receive(): Result<Unit, NetError> {
    val server = UdpSocket.bind(loopback())?
    val at = server.localAddr()?
    val client = ConnectedUdpSocket.connect(at)?
    val local = client.localAddr()?
    server.sendTo(counting(3), local)?
    server.sendTo(Array<UByte>(2, { index -> 42u }), local)?
    server.sendTo(Array<UByte>(1, { index -> 7u }), local)?
    var buffer = sentinel(8)
    println("one " + received(client.receive(&buffer)) + " |" + bytes(buffer))
    println("two " + received(client.receive(&buffer)) + " |" + bytes(buffer))
    println("three " + received(client.receive(&buffer)) + " |" + bytes(buffer))
    client.close()?
    server.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(receive()))
}
"#;

const SIZE: usize = 100;
const MARKER: u8 = 200;
const MANIFEST: &str = "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"native-entry\"\nsource-roots = [\"src\"]\n";

/// 构建单文件与项目两个入口；返回的目录须活到运行结束。
fn build_entries(source_text: &str) -> (TestDirectory, [(&'static str, PathBuf); 2]) {
    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).unwrap();
    let source = directory.join("src/main.ko");
    fs::write(&source, source_text).unwrap();
    let manifest = directory.join("project.toml");
    fs::write(&manifest, MANIFEST).unwrap();
    let single = directory.join("single");
    let project = directory.join("project");
    for (label, built) in [
        (
            "single",
            run([
                OsStr::new("build"),
                source.as_os_str(),
                OsStr::new("-o"),
                single.as_os_str(),
            ]),
        ),
        (
            "project",
            run([
                OsStr::new("build"),
                OsStr::new("--project"),
                manifest.as_os_str(),
                OsStr::new("--entry"),
                OsStr::new("main"),
                OsStr::new("-o"),
                project.as_os_str(),
            ]),
        ),
    ] {
        assert_eq!(built.status.code(), Some(0), "{label}: {built:?}");
        assert!(
            built.stdout.is_empty() && built.stderr.is_empty(),
            "{label}: {built:?}"
        );
    }
    (directory, [("single", single), ("project", project)])
}

fn run_shimmed(shim: &Shim, executable: &Path, settings: &[(&str, &str)]) -> (String, Vec<String>) {
    let (output, calls) = shim.run(executable, settings);
    assert_eq!(output.status.code(), Some(0), "{output:?} {calls:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    (
        String::from_utf8(output.stdout).expect("UTF-8 stdout"),
        calls,
    )
}

/// 宿主接收方：读到标记报文为止，返回标记之前的全部报文；随后队列必须为空。
fn drain_until_marker(host: &HostSocket) -> Vec<Vec<u8>> {
    host.set_nonblocking(false).unwrap();
    host.set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut before = Vec::new();
    let mut buffer = [0u8; 2048];
    loop {
        let (count, _) = host
            .recv_from(&mut buffer)
            .expect("the program's marker datagram must arrive");
        if buffer[..count] == [MARKER] {
            break;
        }
        before.push(buffer[..count].to_vec());
    }
    host.set_nonblocking(true).unwrap();
    let stray = host.recv_from(&mut buffer);
    assert!(
        matches!(&stray, Err(error) if error.kind() == ErrorKind::WouldBlock),
        "no datagram may follow the marker: {stray:?}"
    );
    before
}

fn counting(size: usize) -> Vec<u8> {
    (1..=size).map(|value| value as u8).collect()
}

fn sender() -> (HostSocket, TestDirectory, [(&'static str, PathBuf); 2]) {
    let host = HostSocket::bind("127.0.0.1:0").expect("host loopback must be available");
    let port = host.local_addr().unwrap().port();
    let source = format!("{PRELUDE}{SENDER}")
        .replace("PORT", &port.to_string())
        .replace("SIZE", &SIZE.to_string());
    let (directory, entries) = build_entries(&source);
    (host, directory, entries)
}

#[test]
fn out_of_bounds_ranges_never_reach_the_host_on_both_entries() {
    let Some(shim) = Shim::compile("net-range-fault", SHIM_SOURCE) else {
        return;
    };
    let (_directory, entries) = build_entries(&format!("{PRELUDE}{BOUNDS}"));
    let write = "invalid TcpStream.write invalid byte range";
    let write_all = "invalid TcpStream.writeAll invalid byte range";
    let read = "invalid TcpStream.read invalid byte range";
    let send_to = "invalid UdpSocket.sendTo invalid byte range";
    let send = "invalid ConnectedUdpSocket.send invalid byte range";
    let expected = format!(
        "{write} / {write} / {write}\n{write_all} / {write_all} / {write_all}\n\
         {read} / {read} / {read}\n{send_to} / {send_to} / {send_to}\n{send} / {send} / {send}\n\
         ok 0 ok ok 0\nmarker ok 2\nok\n"
    );
    for (entry, executable) in &entries {
        let (stdout, calls) = run_shimmed(&shim, executable, &[]);
        assert_eq!(stdout, expected, "{entry}: {calls:?}");
        // 15 个越界调用与 3 个空区间都不调用宿主；唯一的收发调用是标记写入。
        assert_eq!(calls, ["send 2 2"], "{entry}");
    }
}

#[test]
fn connected_send_retries_interrupts_and_never_completes_a_short_send_on_both_entries() {
    // EINTR 1 次与连续 3 次：重试同一整报，宿主恰好收到一个完整报文（区间内容）。宿主只接受 7 或 0 字节：
    // send 得 Err(Other)，只调用一次、不补发，宿主收到的恰是那 7／0 字节的报文。
    let Some(shim) = Shim::compile("net-connected-fault", SHIM_SOURCE) else {
        return;
    };
    let (host, _directory, entries) = sender();
    let interrupted = libc::EINTR.to_string();
    for (entry, executable) in &entries {
        for times in [1usize, 3] {
            let count = times.to_string();
            let (stdout, calls) = run_shimmed(
                &shim,
                executable,
                &[
                    ("SHIM_SEND_FAULT", &interrupted),
                    ("SHIM_SEND_CALLS", &count),
                ],
            );
            assert_eq!(stdout, "ok\nok\nok\n", "{entry} x{times}: {calls:?}");
            let mut expected = vec![format!("send {SIZE} -1 {}", libc::EINTR); times];
            expected.push(format!("send {SIZE} {SIZE}"));
            expected.push("send 1 1".to_owned());
            assert_eq!(calls, expected, "{entry} x{times}");
            assert_eq!(drain_until_marker(&host), [counting(SIZE)], "{entry}");
        }
        for most in [7usize, 0] {
            let limit = most.to_string();
            let (stdout, calls) = run_shimmed(&shim, executable, &[("SHIM_SEND_MAX", &limit)]);
            assert_eq!(
                stdout, "other ConnectedUdpSocket.send network operation failed\nok\nok\n",
                "{entry} max {most}: {calls:?}"
            );
            assert_eq!(
                calls,
                [format!("send {SIZE} {most}"), "send 1 1".to_owned()],
                "{entry} max {most}"
            );
            assert_eq!(drain_until_marker(&host), [counting(most)], "{entry}");
        }
    }
}

#[test]
fn connected_send_errors_map_to_their_kinds_without_retrying_on_both_entries() {
    // ECONNREFUSED（挂起的不可达报告）为 ConnectionRefused；EMSGSIZE 为 InvalidInput「datagram too
    // large」；ENOBUFS 为 Other。都只调用宿主一次，宿主只收到随后的标记报文。
    let Some(shim) = Shim::compile("net-connected-fault", SHIM_SOURCE) else {
        return;
    };
    let (host, _directory, entries) = sender();
    let cases = [
        (
            libc::ECONNREFUSED,
            "refused ConnectedUdpSocket.send connection refused",
        ),
        (
            libc::EMSGSIZE,
            "invalid ConnectedUdpSocket.send datagram too large",
        ),
        (
            libc::ENOBUFS,
            "other ConnectedUdpSocket.send network operation failed",
        ),
    ];
    for (entry, executable) in &entries {
        for (errno, line) in cases {
            let fault = errno.to_string();
            let (stdout, calls) = run_shimmed(&shim, executable, &[("SHIM_SEND_FAULT", &fault)]);
            assert_eq!(stdout, format!("{line}\nok\nok\n"), "{entry} errno {errno}");
            assert_eq!(
                calls,
                [format!("send {SIZE} -1 {errno}"), "send 1 1".to_owned()],
                "{entry} errno {errno}"
            );
            assert!(
                drain_until_marker(&host).is_empty(),
                "{entry} errno {errno}"
            );
        }
    }
}

#[test]
fn a_failed_connected_receive_leaves_the_buffer_and_queue_untouched_on_both_entries() {
    // 第 2 次 recvmsg 被注入 ECONNREFUSED／EIO（不调用宿主）：receive 得对应种类，数组与第一次接收后相同，
    // 报文仍在队列，第 3 次接收得到第二个报文 [42,42]。EINTR 1／3 次后重试取得原报文。
    let Some(shim) = Shim::compile("net-connected-fault", SHIM_SOURCE) else {
        return;
    };
    let (_directory, entries) = build_entries(&format!("{PRELUDE}{RECEIVER}"));
    let one = "one received | 1 2 3 99 99 99 99 99\n";
    let after_two = "| 42 42 3 99 99 99 99 99";
    for (entry, executable) in &entries {
        for (errno, line) in [
            (
                libc::ECONNREFUSED,
                "refused ConnectedUdpSocket.receive connection refused",
            ),
            (
                libc::EIO,
                "other ConnectedUdpSocket.receive network operation failed",
            ),
        ] {
            let fault = errno.to_string();
            let (stdout, calls) = run_shimmed(
                &shim,
                executable,
                &[("SHIM_RECVMSG_FROM", "2"), ("SHIM_RECVMSG_FAULT", &fault)],
            );
            assert_eq!(
                stdout,
                format!("{one}two {line} | 1 2 3 99 99 99 99 99\nthree received {after_two}\nok\n"),
                "{entry} errno {errno}: {calls:?}"
            );
            let receives: Vec<String> = calls
                .iter()
                .filter(|call| call.starts_with("recvmsg"))
                .cloned()
                .collect();
            assert_eq!(
                receives,
                [
                    "recvmsg 8 3".to_owned(),
                    format!("recvmsg 8 -1 {errno}"),
                    "recvmsg 8 2".to_owned(),
                ],
                "{entry} errno {errno}"
            );
        }
        let interrupted = libc::EINTR.to_string();
        for times in [1usize, 3] {
            let count = times.to_string();
            let (stdout, calls) = run_shimmed(
                &shim,
                executable,
                &[
                    ("SHIM_RECVMSG_FROM", "2"),
                    ("SHIM_RECVMSG_CALLS", &count),
                    ("SHIM_RECVMSG_FAULT", &interrupted),
                ],
            );
            assert_eq!(
                stdout,
                format!(
                    "{one}two received {after_two}\nthree received | 7 42 3 99 99 99 99 99\nok\n"
                ),
                "{entry} x{times}: {calls:?}"
            );
            let receives = calls
                .iter()
                .filter(|call| call.starts_with("recvmsg"))
                .count();
            assert_eq!(receives, 3 + times, "{entry} x{times}: {calls:?}");
        }
    }
}
