//! NET2：`UdpSocket.sendTo`／`receiveFrom` 在受控宿主故障下的行为（Guide v0.93，SPEC-0992 §5）。
//!
//! 测试时用 `cc` 把 LD_PRELOAD 垫片编译进临时目录（`preload_shim`）。Koven 程序动态链接的收发符号里，
//! NET2 只用 `sendto` 与 `recvmsg`（`nm -D` 无 `recvfrom`；`getsockname` 照常调用宿主，不包装）。垫片只对
//! socket 描述符生效，按环境变量对第 `FROM` 次起连续 `CALLS` 次调用（均默认 1）注入：
//!
//! - `SHIM_SENDTO_FAULT=errno`：不调用宿主，返回 -1 并置 errno（EINTR 即「宿主未发送」）。
//! - `SHIM_SENDTO_MAX=n`：只把前 n 字节交给宿主（短发送：宿主发出 n 字节的报文并返回 n）。
//! - `SHIM_RECVMSG_FAULT=errno`：不调用宿主，返回 -1 并置 errno，不触碰 `msghdr` 指向的任何缓冲区。
//! - `SHIM_RECVMSG_FORGE=mode`：宿主照常取走报文后改写结果——`scope`／`v6` 把来源改为 `[::1]:9`
//!   （scope id 7／0；SPEC-1033 起前者解码为 `V6Scoped`）并相应改 `msg_namelen`；`family` 把来源族改为 `AF_UNIX`；`short` 把 `msg_namelen`
//!   改为 2；`overrun` 把返回值改为 iovec 长度 + 1。
//! - `SHIM_LOG=path`：每次调用追加 `sendto <请求长度> <返回值> [errno]` 或
//!   `recvmsg <iovec 长度> <返回值> [errno|mode]`，测试据此确认垫片确已插入、重试与不重试的次数。
//! - `SHIM_CALL_LIMIT`（默认 10000）：调用次数超限即以 97 退出，把空转变成确定的失败。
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
#include <arpa/inet.h>
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <sys/un.h>
#include <unistd.h>

static long long sendto_calls;
static long long recvmsg_calls;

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

ssize_t sendto(int fd, const void *buf, size_t len, int flags, const struct sockaddr *to,
               socklen_t tolen) {
    static ssize_t (*real)(int, const void *, size_t, int, const struct sockaddr *, socklen_t);
    if (real == NULL)
        real = (ssize_t (*)(int, const void *, size_t, int, const struct sockaddr *, socklen_t))
            dlsym(RTLD_NEXT, "sendto");
    if (!is_socket(fd)) return real(fd, buf, len, flags, to, tolen);
    guard(++sendto_calls);
    size_t allowed = len;
    if (injected(sendto_calls, "SHIM_SENDTO_FROM", "SHIM_SENDTO_CALLS")) {
        long long fault = setting("SHIM_SENDTO_FAULT", 0);
        if (fault != 0) {
            note("sendto %zu -1 %lld\n", len, fault);
            errno = (int)fault;
            return -1;
        }
        long long most = setting("SHIM_SENDTO_MAX", -1);
        if (most >= 0 && (long long)allowed > most) allowed = (size_t)most;
    }
    ssize_t result = real(fd, buf, allowed, flags, to, tolen);
    int saved = errno;
    if (result < 0) {
        note("sendto %zu -1 %d\n", len, saved);
    } else {
        note("sendto %zu %zd\n", len, result);
    }
    errno = saved;
    return result;
}

/* capacity 是调用前的 msg_namelen（宿主返回时已改为实际来源长度）。 */
static void forge_v6(struct msghdr *msg, socklen_t capacity, unsigned scope) {
    if (msg->msg_name == NULL || capacity < sizeof(struct sockaddr_in6)) {
        note("no room to forge\n");
        _exit(95);
    }
    struct sockaddr_in6 source;
    memset(&source, 0, sizeof source);
    source.sin6_family = AF_INET6;
    source.sin6_port = htons(9);
    source.sin6_addr = in6addr_loopback;
    source.sin6_scope_id = scope;
    memcpy(msg->msg_name, &source, sizeof source);
    msg->msg_namelen = sizeof source;
}

ssize_t recvmsg(int fd, struct msghdr *msg, int flags) {
    static ssize_t (*real)(int, struct msghdr *, int);
    if (real == NULL) real = (ssize_t (*)(int, struct msghdr *, int))dlsym(RTLD_NEXT, "recvmsg");
    if (!is_socket(fd)) return real(fd, msg, flags);
    guard(++recvmsg_calls);
    size_t len = msg->msg_iovlen > 0 ? msg->msg_iov[0].iov_len : 0;
    int active = injected(recvmsg_calls, "SHIM_RECVMSG_FROM", "SHIM_RECVMSG_CALLS");
    long long fault = setting("SHIM_RECVMSG_FAULT", 0);
    if (active && fault != 0) {
        note("recvmsg %zu -1 %lld\n", len, fault);
        errno = (int)fault;
        return -1;
    }
    socklen_t capacity = msg->msg_namelen;
    ssize_t result = real(fd, msg, flags);
    int saved = errno;
    const char *forge = active ? getenv("SHIM_RECVMSG_FORGE") : NULL;
    if (result < 0) {
        note("recvmsg %zu -1 %d\n", len, saved);
        errno = saved;
        return result;
    }
    if (forge == NULL || *forge == '\0') {
        note("recvmsg %zu %zd\n", len, result);
        return result;
    }
    if (strcmp(forge, "scope") == 0) {
        forge_v6(msg, capacity, 7);
    } else if (strcmp(forge, "v6") == 0) {
        forge_v6(msg, capacity, 0);
    } else if (strcmp(forge, "family") == 0) {
        ((struct sockaddr *)msg->msg_name)->sa_family = AF_UNIX;
    } else if (strcmp(forge, "short") == 0) {
        msg->msg_namelen = 2;
    } else if (strcmp(forge, "overrun") == 0) {
        result = (ssize_t)len + 1;
    } else {
        note("unknown forge %s\n", forge);
        _exit(96);
    }
    note("recvmsg %zu %zd %s\n", len, result, forge);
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
    NetErrorKind.PermissionDenied -> "permission-denied"
    NetErrorKind.Unsupported -> "unsupported"
    NetErrorKind.ConnectionRefused -> "refused"
    NetErrorKind.Other -> "other"
    else -> "unexpected"
}

fun describe(error: NetError): String = kindName(error) + " " + error.operation + " " + error.description

fun report(r: Result<Unit, NetError>): String = when (r) {
    is Ok -> "ok"
    is Err -> describe(r.error)
}
"#;

/// 发送方程序：向宿主 socket 发一个 `SIZE` 字节报文（内容 1..=SIZE），再发 1 字节标记报文 200。
const SENDER: &str = r#"
fun send(): Result<Unit, NetError> {
    val socket = UdpSocket.bind(loopback())?
    val to = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), PORTu)
    println(report(socket.sendTo(counting(SIZE), to)))
    println(report(socket.sendTo(Array<UByte>(1, { index -> 200u }), to)))
    socket.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(send()))
}
"#;

/// 接收方程序：同一进程内先发出 [1,2,3]、[42,42]、[7] 三个报文，再用同一个 8 元素哨兵数组接收三次，
/// 每次打印结果与整个数组。注入都落在第 2 次 recvmsg 上。
const RECEIVER: &str = r#"
fun forged(): SocketAddr = SocketAddr(IpAddr.V6(0u, 0u, 0u, 0u, 0u, 0u, 0u, 1u), 9u)

fun datagram(d: Datagram, from: SocketAddr): String =
    "${d.count} ${d.truncated} ${d.source == from} ${d.source == forged()}"

fun outcome(r: Result<Datagram, NetError>, from: SocketAddr): String = when (r) {
    is Ok -> datagram(r.success, from)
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

fun receive(): Result<Unit, NetError> {
    val sender = UdpSocket.bind(loopback())?
    val receiver = UdpSocket.bind(loopback())?
    val to = receiver.localAddr()?
    val from = sender.localAddr()?
    sender.sendTo(counting(3), to)?
    sender.sendTo(Array<UByte>(2, { index -> 42u }), to)?
    sender.sendTo(Array<UByte>(1, { index -> 7u }), to)?
    var buffer = sentinel(8)
    val one = receiver.receiveFrom(&buffer)
    println("one " + outcome(one, from) + " |" + bytes(buffer))
    val two = receiver.receiveFrom(&buffer)
    println("two " + outcome(two, from) + " |" + bytes(buffer))
    val three = receiver.receiveFrom(&buffer)
    println("three " + outcome(three, from) + " |" + bytes(buffer))
    sender.close()?
    receiver.close()?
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

/// 以垫片运行，要求退出码 0，返回 stdout 与垫片日志。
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

/// 构建发送方程序（两个入口），发往返回的宿主 socket。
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
fn a_short_send_fails_with_other_and_is_never_completed_on_both_entries() {
    // 宿主只接受前 7（或 0）字节并如实返回该计数：sendTo 得 Err(Other)，只调用宿主一次、不补发尾部；
    // 宿主收到的恰是那 7（或 0）字节的报文，随后是标记报文。
    let Some(shim) = Shim::compile("net-udp-fault", SHIM_SOURCE) else {
        return;
    };
    let (host, _directory, entries) = sender();
    for (entry, executable) in &entries {
        for most in [7usize, 0] {
            let limit = most.to_string();
            let (stdout, calls) = run_shimmed(&shim, executable, &[("SHIM_SENDTO_MAX", &limit)]);
            assert_eq!(
                stdout, "other UdpSocket.sendTo network operation failed\nok\nok\n",
                "{entry} max {most}: {calls:?}"
            );
            assert_eq!(
                calls,
                [format!("sendto {SIZE} {most}"), "sendto 1 1".to_owned()],
                "{entry} max {most}"
            );
            assert_eq!(
                drain_until_marker(&host),
                [counting(most)],
                "{entry} max {most}"
            );
        }
    }
}

#[test]
fn an_interrupted_send_is_retried_and_the_datagram_arrives_whole_on_both_entries() {
    // 宿主未发送的 EINTR（1 次与连续 3 次）：helper 重试同一整报，宿主恰好收到一个完整报文。
    let Some(shim) = Shim::compile("net-udp-fault", SHIM_SOURCE) else {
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
                    ("SHIM_SENDTO_FAULT", &interrupted),
                    ("SHIM_SENDTO_CALLS", &count),
                ],
            );
            assert_eq!(stdout, "ok\nok\nok\n", "{entry} x{times}: {calls:?}");
            let mut expected = vec![format!("sendto {SIZE} -1 {}", libc::EINTR); times];
            expected.push(format!("sendto {SIZE} {SIZE}"));
            expected.push("sendto 1 1".to_owned());
            assert_eq!(calls, expected, "{entry} x{times}");
            assert_eq!(
                drain_until_marker(&host),
                [counting(SIZE)],
                "{entry} x{times}"
            );
        }
    }
}

#[test]
fn send_errors_map_to_their_kinds_without_retrying_on_both_entries() {
    // 宿主拒绝发送：未映射的 errno 为 Other；EMSGSIZE 为 InvalidInput「datagram too large」；
    // EAFNOSUPPORT 为 helper 局部覆盖的 InvalidInput；EACCES 走公共表为 PermissionDenied。
    // 每种都只调用宿主一次，宿主只收到随后的标记报文。
    let Some(shim) = Shim::compile("net-udp-fault", SHIM_SOURCE) else {
        return;
    };
    let (host, _directory, entries) = sender();
    let cases = [
        (
            libc::ENOBUFS,
            "other UdpSocket.sendTo network operation failed",
        ),
        (
            libc::ENETUNREACH,
            "other UdpSocket.sendTo network operation failed",
        ),
        (
            libc::EMSGSIZE,
            "invalid UdpSocket.sendTo datagram too large",
        ),
        (
            libc::EAFNOSUPPORT,
            "invalid UdpSocket.sendTo invalid argument",
        ),
        (
            libc::EACCES,
            "permission-denied UdpSocket.sendTo permission denied",
        ),
    ];
    for (entry, executable) in &entries {
        for (errno, line) in cases {
            let fault = errno.to_string();
            let (stdout, calls) = run_shimmed(&shim, executable, &[("SHIM_SENDTO_FAULT", &fault)]);
            assert_eq!(
                stdout,
                format!("{line}\nok\nok\n"),
                "{entry} errno {errno}: {calls:?}"
            );
            assert_eq!(
                calls,
                [format!("sendto {SIZE} -1 {errno}"), "sendto 1 1".to_owned()],
                "{entry} errno {errno}"
            );
            assert!(
                drain_until_marker(&host).is_empty(),
                "{entry} errno {errno}"
            );
        }
    }
}

const ONE: &str = "one 3 false true false | 1 2 3 99 99 99 99 99\n";
/// 第一次接收后数组的样子：前 3 个为 [1,2,3]，其余为哨兵。
const AFTER_ONE: &str = "| 1 2 3 99 99 99 99 99";
/// 第二个报文 [42,42] 写入后数组的样子。
const AFTER_TWO: &str = "| 42 42 3 99 99 99 99 99";
/// 第三个报文 [7] 写入后数组的样子。
const AFTER_THREE: &str = "| 7 42 3 99 99 99 99 99";

/// 以给定设置运行接收方程序（两个入口），返回各入口的 stdout 与只含 recvmsg 的日志；
/// 同时确认三次 sendto 都照常整报发出。
fn run_receiver(
    shim: &Shim,
    entries: &[(&'static str, PathBuf); 2],
    settings: &[(&str, &str)],
    mut check: impl FnMut(&str, &str, &[String]),
) {
    for (entry, executable) in entries {
        let (stdout, calls) = run_shimmed(shim, executable, settings);
        let (sends, receives): (Vec<String>, Vec<String>) = calls
            .into_iter()
            .partition(|call| call.starts_with("sendto"));
        assert_eq!(sends, ["sendto 3 3", "sendto 2 2", "sendto 1 1"], "{entry}");
        check(entry, &stdout, &receives);
    }
}

fn receiver() -> (TestDirectory, [(&'static str, PathBuf); 2]) {
    build_entries(&format!("{PRELUDE}{RECEIVER}"))
}

#[test]
fn a_failed_receive_leaves_the_buffer_unchanged_and_the_datagram_queued_on_both_entries() {
    // 第 2 次 recvmsg 被注入失败（不调用宿主）：receiveFrom 得对应种类的 Err，数组与第一次接收后逐元素
    // 相同；报文没有被取走，第 3 次接收得到的正是第二个报文 [42,42]。
    let Some(shim) = Shim::compile("net-udp-fault", SHIM_SOURCE) else {
        return;
    };
    let (_directory, entries) = receiver();
    for (errno, line) in [
        (
            libc::ECONNREFUSED,
            "refused UdpSocket.receiveFrom connection refused",
        ),
        (
            libc::EIO,
            "other UdpSocket.receiveFrom network operation failed",
        ),
    ] {
        let fault = errno.to_string();
        run_receiver(
            &shim,
            &entries,
            &[("SHIM_RECVMSG_FROM", "2"), ("SHIM_RECVMSG_FAULT", &fault)],
            |entry, stdout, receives| {
                assert_eq!(
                    stdout,
                    format!(
                        "{ONE}two {line} {AFTER_ONE}\nthree 2 false true false {AFTER_TWO}\nok\n"
                    ),
                    "{entry} errno {errno}: {receives:?}"
                );
                assert_eq!(
                    receives,
                    [
                        "recvmsg 8 3".to_owned(),
                        format!("recvmsg 8 -1 {errno}"),
                        "recvmsg 8 2".to_owned(),
                    ],
                    "{entry} errno {errno}"
                );
            },
        );
    }
}

#[test]
fn an_interrupted_receive_is_retried_on_both_entries() {
    // 第 2 次起连续 1／3 次 recvmsg 得 EINTR（宿主未取走报文）：helper 重试，第二次接收仍得到 [42,42]，
    // 第三次得到 [7]。
    let Some(shim) = Shim::compile("net-udp-fault", SHIM_SOURCE) else {
        return;
    };
    let (_directory, entries) = receiver();
    let interrupted = libc::EINTR.to_string();
    for times in [1usize, 3] {
        let count = times.to_string();
        run_receiver(
            &shim,
            &entries,
            &[
                ("SHIM_RECVMSG_FROM", "2"),
                ("SHIM_RECVMSG_CALLS", &count),
                ("SHIM_RECVMSG_FAULT", &interrupted),
            ],
            |entry, stdout, receives| {
                assert_eq!(
                    stdout,
                    format!(
                        "{ONE}two 2 false true false {AFTER_TWO}\n\
                         three 1 false true false {AFTER_THREE}\nok\n"
                    ),
                    "{entry} x{times}: {receives:?}"
                );
                let mut expected = vec!["recvmsg 8 3".to_owned()];
                expected.extend(vec![format!("recvmsg 8 -1 {}", libc::EINTR); times]);
                expected.push("recvmsg 8 2".to_owned());
                expected.push("recvmsg 8 1".to_owned());
                assert_eq!(receives, expected, "{entry} x{times}");
            },
        );
    }
}

#[test]
fn an_unrepresentable_source_fails_after_the_datagram_was_taken_on_both_entries() {
    // SPEC-0992 §3.3／决定 3(c)：宿主已取走报文后来源不可表示——非 IPv4/IPv6 地址族为 Unsupported，
    // 来源地址长度不足为 Other；计数超过请求长度为 Other。这些 Err 都在报文写入调用方数组之后：数组前缀
    // 已是第二个报文 [42,42]（明文例外），该报文已丢失，第三次接收得到 [7]。
    // 对照：scope 为 0 的伪造 IPv6 来源照常解码为 `[::1]:9`；SPEC-1033 起带 scope 7 的伪造来源不再是
    // Unsupported，而是成功解码为 `V6Scoped`（与 `[::1]:9` 不相等；文本与链路本地情形见 `net_scope_faults`）。
    let Some(shim) = Shim::compile("net-udp-fault", SHIM_SOURCE) else {
        return;
    };
    let (_directory, entries) = receiver();
    let unsupported = "unsupported UdpSocket.receiveFrom unsupported address or protocol";
    let other = "other UdpSocket.receiveFrom network operation failed";
    for (mode, two, count) in [
        ("scope", "2 false false false", 2),
        ("family", unsupported, 2),
        ("short", other, 2),
        ("overrun", other, 9),
        ("v6", "2 false false true", 2),
    ] {
        run_receiver(
            &shim,
            &entries,
            &[("SHIM_RECVMSG_FROM", "2"), ("SHIM_RECVMSG_FORGE", mode)],
            |entry, stdout, receives| {
                assert_eq!(
                    stdout,
                    format!(
                        "{ONE}two {two} {AFTER_TWO}\nthree 1 false true false {AFTER_THREE}\nok\n"
                    ),
                    "{entry} {mode}: {receives:?}"
                );
                assert_eq!(
                    receives,
                    [
                        "recvmsg 8 3".to_owned(),
                        format!("recvmsg 8 {count} {mode}"),
                        "recvmsg 8 1".to_owned(),
                    ],
                    "{entry} {mode}"
                );
            },
        );
    }
}
