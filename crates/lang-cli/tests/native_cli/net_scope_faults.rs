//! SPEC-1033（NET3）：带 scope 的 IPv6 端点在适配层的编码与解码，用 LD_PRELOAD 垫片确定性验证，
//! 不需要宿主 IPv6。
//!
//! 垫片（`preload_shim` 编译）包装 `socket`、`setsockopt`、`bind`、`listen`、`connect`、`send`、`sendto`、
//! `getsockname`、`getpeername`、`recvmsg` 与 `close`：
//!
//! - 每次 `socket` 记一行 `socket <domain>`。
//! - `SHIM_FAKE_V6=1`：`socket(AF_INET6, …)` 改建同类型的 AF_INET socket 并标为「伪 IPv6」。对伪描述符，
//!   `IPPROTO_IPV6` 层的 `setsockopt` 与 `listen` 直接成功；`bind`／`connect`／`sendto` 不调用宿主，记一行
//!   `<调用> <端口> <地址> <scope> <flowinfo> <地址长度>`（`sendto` 另在前面带数据长度）并成功；`send` 记
//!   `send <长度>` 并成功；`getsockname` 返回 bind 的地址（端口 0 换成 4242），只 connect 过的返回
//!   `fe80::ab`、对端的 scope、端口 4243；`getpeername` 返回 connect 的地址。
//! - `SHIM_ADDR_FAULT=errno`：伪描述符上的 `bind`／`connect` 改为返回 -1 并置 errno（记录同上，后缀
//!   ` -1 <errno>`）。
//! - `SHIM_RECVMSG_FORGE=mode`：宿主照常取走报文后把来源改为 IPv6：`linklocal` 为 `[fe80::1%7]:9`，`wide`
//!   为 `[fe80::1234:5678:9abc:def0%4294967295]:9`，`loopback` 为 `[::1%7]:9`；记 `recvmsg <mode>`。
//!
//! 每个程序都构建单文件与项目两个入口，逐个注入。
use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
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
#include <sys/types.h>
#include <unistd.h>

#define SLOTS 1024

static unsigned char fake[SLOTS];
static unsigned char has_local[SLOTS];
static unsigned char has_peer[SLOTS];
static struct sockaddr_in6 local[SLOTS];
static struct sockaddr_in6 peer[SLOTS];

static void note(const char *format, ...) {
    const char *path = getenv("SHIM_LOG");
    if (path == NULL) return;
    char line[200];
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

static int is_fake(int fd) { return fd >= 0 && fd < SLOTS && fake[fd]; }

#define REAL(name) \
    static __typeof__(&name) real_##name; \
    if (real_##name == NULL) real_##name = (__typeof__(&name))dlsym(RTLD_NEXT, #name)

/* 把 sockaddr_in6 记成「端口 地址 scope flowinfo 长度」；不是 IPv6 时记 family。 */
static void describe(char *out, size_t size, const struct sockaddr *addr, socklen_t len) {
    if (addr == NULL || addr->sa_family != AF_INET6 || len < sizeof(struct sockaddr_in6)) {
        snprintf(out, size, "family %d len %u", addr == NULL ? -1 : addr->sa_family, (unsigned)len);
        return;
    }
    const struct sockaddr_in6 *six = (const struct sockaddr_in6 *)addr;
    char text[INET6_ADDRSTRLEN];
    inet_ntop(AF_INET6, &six->sin6_addr, text, sizeof text);
    snprintf(out, size, "%u %s %u %u %u", ntohs(six->sin6_port), text, six->sin6_scope_id,
             ntohl(six->sin6_flowinfo), (unsigned)len);
}

static int faulted(const char *call, const struct sockaddr *addr, socklen_t len) {
    char text[160];
    describe(text, sizeof text, addr, len);
    long long fault = getenv("SHIM_ADDR_FAULT") ? atoll(getenv("SHIM_ADDR_FAULT")) : 0;
    if (fault != 0) {
        note("%s %s -1 %lld\n", call, text, fault);
        errno = (int)fault;
        return 1;
    }
    note("%s %s\n", call, text);
    return 0;
}

int socket(int domain, int type, int protocol) {
    REAL(socket);
    note("socket %d\n", domain);
    const char *fake_v6 = getenv("SHIM_FAKE_V6");
    if (domain == AF_INET6 && fake_v6 != NULL && strcmp(fake_v6, "1") == 0) {
        int fd = real_socket(AF_INET, type, protocol);
        if (fd >= 0 && fd < SLOTS) {
            fake[fd] = 1;
            has_local[fd] = 0;
            has_peer[fd] = 0;
        }
        return fd;
    }
    return real_socket(domain, type, protocol);
}

int setsockopt(int fd, int level, int name, const void *value, socklen_t len) {
    REAL(setsockopt);
    if (is_fake(fd) && level == IPPROTO_IPV6) return 0;
    return real_setsockopt(fd, level, name, value, len);
}

int bind(int fd, const struct sockaddr *addr, socklen_t len) {
    REAL(bind);
    if (!is_fake(fd)) return real_bind(fd, addr, len);
    if (faulted("bind", addr, len)) return -1;
    memcpy(&local[fd], addr, sizeof local[fd]);
    if (local[fd].sin6_port == 0) local[fd].sin6_port = htons(4242);
    has_local[fd] = 1;
    return 0;
}

int listen(int fd, int backlog) {
    REAL(listen);
    if (is_fake(fd)) return 0;
    return real_listen(fd, backlog);
}

int connect(int fd, const struct sockaddr *addr, socklen_t len) {
    REAL(connect);
    if (!is_fake(fd)) return real_connect(fd, addr, len);
    if (faulted("connect", addr, len)) return -1;
    memcpy(&peer[fd], addr, sizeof peer[fd]);
    has_peer[fd] = 1;
    if (!has_local[fd]) {
        memset(&local[fd], 0, sizeof local[fd]);
        local[fd].sin6_family = AF_INET6;
        local[fd].sin6_port = htons(4243);
        inet_pton(AF_INET6, "fe80::ab", &local[fd].sin6_addr);
        local[fd].sin6_scope_id = peer[fd].sin6_scope_id;
        has_local[fd] = 1;
    }
    return 0;
}

ssize_t send(int fd, const void *buf, size_t len, int flags) {
    REAL(send);
    if (!is_fake(fd)) return real_send(fd, buf, len, flags);
    note("send %zu\n", len);
    return (ssize_t)len;
}

ssize_t sendto(int fd, const void *buf, size_t len, int flags, const struct sockaddr *to,
               socklen_t tolen) {
    REAL(sendto);
    if (!is_fake(fd)) return real_sendto(fd, buf, len, flags, to, tolen);
    char text[160];
    describe(text, sizeof text, to, tolen);
    note("sendto %zu %s\n", len, text);
    return (ssize_t)len;
}

static int named(const struct sockaddr_in6 *from, struct sockaddr *addr, socklen_t *len) {
    socklen_t room = *len;
    memcpy(addr, from, room < sizeof *from ? room : sizeof *from);
    *len = sizeof *from;
    return 0;
}

int getsockname(int fd, struct sockaddr *addr, socklen_t *len) {
    REAL(getsockname);
    if (!is_fake(fd)) return real_getsockname(fd, addr, len);
    if (!has_local[fd]) {
        struct sockaddr_in6 any;
        memset(&any, 0, sizeof any);
        any.sin6_family = AF_INET6;
        return named(&any, addr, len);
    }
    return named(&local[fd], addr, len);
}

int getpeername(int fd, struct sockaddr *addr, socklen_t *len) {
    REAL(getpeername);
    if (!is_fake(fd)) return real_getpeername(fd, addr, len);
    if (!has_peer[fd]) {
        errno = ENOTCONN;
        return -1;
    }
    return named(&peer[fd], addr, len);
}

ssize_t recvmsg(int fd, struct msghdr *msg, int flags) {
    REAL(recvmsg);
    socklen_t capacity = msg->msg_namelen;
    ssize_t result = real_recvmsg(fd, msg, flags);
    const char *forge = getenv("SHIM_RECVMSG_FORGE");
    if (result < 0 || forge == NULL || *forge == '\0') return result;
    if (msg->msg_name == NULL || capacity < sizeof(struct sockaddr_in6)) {
        note("no room to forge\n");
        _exit(95);
    }
    struct sockaddr_in6 source;
    memset(&source, 0, sizeof source);
    source.sin6_family = AF_INET6;
    source.sin6_port = htons(9);
    if (strcmp(forge, "linklocal") == 0) {
        inet_pton(AF_INET6, "fe80::1", &source.sin6_addr);
        source.sin6_scope_id = 7;
    } else if (strcmp(forge, "wide") == 0) {
        inet_pton(AF_INET6, "fe80::1234:5678:9abc:def0", &source.sin6_addr);
        source.sin6_scope_id = 4294967295u;
    } else if (strcmp(forge, "loopback") == 0) {
        source.sin6_addr = in6addr_loopback;
        source.sin6_scope_id = 7;
    } else {
        note("unknown forge %s\n", forge);
        _exit(96);
    }
    memcpy(msg->msg_name, &source, sizeof source);
    msg->msg_namelen = sizeof source;
    note("recvmsg %s\n", forge);
    return result;
}

int close(int fd) {
    REAL(close);
    if (fd >= 0 && fd < SLOTS) fake[fd] = 0;
    return real_close(fd);
}
"#;

const PRELUDE: &str = r#"
import koven.net.*

fun done(): Unit {}

fun scoped(s7: UShort, scope: UInt): IpAddr = IpAddr.V6Scoped(0xfe80u, 0u, 0u, 0u, 0u, 0u, 0u, s7, scope)

fun text(addr: SocketAddr): String = "${addr}"

fun kindName(error: NetError): String = when (error.kind) {
    NetErrorKind.InvalidInput -> "invalid"
    NetErrorKind.AddressNotAvailable -> "address-not-available"
    NetErrorKind.Unsupported -> "unsupported"
    NetErrorKind.Other -> "other"
    else -> "unexpected"
}

fun report(r: Result<Unit, NetError>): String = when (r) {
    is Ok -> "ok"
    is Err -> kindName(r.error) + " " + "${r.error}"
}
"#;

/// 伪 IPv6 程序：先做两个被标准库拒绝的输入（不得产生 `socket` 调用），再在每个入口用带 scope 的链路本地
/// 地址往返一次，打印地址查询的结果。
const ROUND_TRIP: &str = r#"
fun rejected(): Result<Unit, NetError> {
    val listener = TcpListener.bind(SocketAddr(scoped(1u, 0u), 0u))?
    listener.close()?
    return Ok(done())
}

fun unscoped(): Result<Unit, NetError> {
    val socket = UdpSocket.bind(SocketAddr(IpAddr.V6(0xfe80u, 0u, 0u, 0u, 0u, 0u, 0u, 1u), 0u))?
    socket.close()?
    return Ok(done())
}

fun trip(): Result<Unit, NetError> {
    val listener = TcpListener.bind(SocketAddr(scoped(1u, 7u), 0u))?
    val la = listener.localAddr()?
    println("listener " + text(la))
    listener.close()?
    val stream = TcpStream.connect(SocketAddr(scoped(2u, 8u), 80u))?
    val sl = stream.localAddr()?
    val sp = stream.peerAddr()?
    println("stream " + text(sl) + " " + text(sp))
    stream.close()?
    val udp = UdpSocket.bind(SocketAddr(scoped(1u, 4294967295u), 5353u))?
    val ul = udp.localAddr()?
    println("udp " + text(ul) + " ${ul == SocketAddr(scoped(1u, 4294967295u), 5353u)}")
    udp.sendTo(Array<UByte>(3, { index -> 1u }), SocketAddr(scoped(3u, 4294967295u), 9u))?
    udp.sendTo(Array<UByte>(3, { index -> 1u }), 1, 3, SocketAddr(scoped(3u, 4294967295u), 9u))?
    udp.close()?
    val connected = ConnectedUdpSocket.connect(SocketAddr(scoped(4u, 9u), 53u))?
    val cl = connected.localAddr()?
    val cp = connected.peerAddr()?
    println("connected " + text(cl) + " " + text(cp))
    connected.send(Array<UByte>(3, { index -> 1u }))?
    connected.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(rejected()))
    println(report(unscoped()))
    println(report(trip()))
}
"#;

#[test]
fn scoped_endpoints_reach_the_host_and_come_back_with_their_scope_on_both_entries() {
    // 编码：bind／connect／sendTo 的 sockaddr_in6 带 scope（含 4294967295）、flowinfo 为 0、长度 28；被拒绝
    // 的输入之前没有任何 socket 调用。解码：getsockname／getpeername 的非零 scope 返回 V6Scoped，Display
    // 为 `[addr%scope]:port`，与同值构造的地址相等。
    let Some(shim) = Shim::compile("net-scope-fault", SHIM_SOURCE) else {
        return;
    };
    let (_directory, entries) = build_entries(&format!("{PRELUDE}{ROUND_TRIP}"));
    for (entry, executable) in &entries {
        let (stdout, calls) = run_shimmed(&shim, executable, &[("SHIM_FAKE_V6", "1")]);
        assert_eq!(
            stdout,
            "invalid TcpListener.bind [fe80::1%0]:0: scope is 0\n\
             invalid UdpSocket.bind [fe80::1]:0: link-local address requires a scope\n\
             listener [fe80::1%7]:4242\n\
             stream [fe80::ab%8]:4243 [fe80::2%8]:80\n\
             udp [fe80::1%4294967295]:5353 true\n\
             connected [fe80::ab%9]:4243 [fe80::4%9]:53\n\
             ok\n",
            "{entry}: {calls:?}"
        );
        assert_eq!(
            calls,
            [
                "socket 10",
                "bind 0 fe80::1 7 0 28",
                "socket 10",
                "connect 80 fe80::2 8 0 28",
                "socket 10",
                "bind 5353 fe80::1 4294967295 0 28",
                "sendto 3 9 fe80::3 4294967295 0 28",
                "sendto 2 9 fe80::3 4294967295 0 28",
                "socket 10",
                "connect 53 fe80::4 9 0 28",
                "send 3",
            ],
            "{entry}"
        );
    }
}

const FAULT: &str = r#"
fun listen(): Result<Unit, NetError> {
    val listener = TcpListener.bind(SocketAddr(scoped(1u, 99u), 0u))?
    listener.close()?
    return Ok(done())
}

fun attach(): Result<Unit, NetError> {
    val socket = ConnectedUdpSocket.connect(SocketAddr(scoped(2u, 99u), 53u))?
    socket.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(listen()))
    println(report(attach()))
}
"#;

#[test]
fn a_scope_naming_a_missing_interface_is_address_not_available_on_both_entries() {
    // SPEC-1033：scope 指向不存在的接口时宿主报 ENODEV（Linux bind）或 ENXIO，归 AddressNotAvailable；
    // EINVAL 仍为 InvalidInput。失败的描述符由适配层关闭，endpoint 为输入地址。
    let Some(shim) = Shim::compile("net-scope-fault", SHIM_SOURCE) else {
        return;
    };
    let (_directory, entries) = build_entries(&format!("{PRELUDE}{FAULT}"));
    for (errno, kind, description) in [
        (
            libc::ENODEV,
            "address-not-available",
            "address not available",
        ),
        (
            libc::ENXIO,
            "address-not-available",
            "address not available",
        ),
        (libc::EINVAL, "invalid", "invalid argument"),
    ] {
        let fault = errno.to_string();
        for (entry, executable) in &entries {
            let (stdout, calls) = run_shimmed(
                &shim,
                executable,
                &[("SHIM_FAKE_V6", "1"), ("SHIM_ADDR_FAULT", &fault)],
            );
            assert_eq!(
                stdout,
                format!(
                    "{kind} TcpListener.bind [fe80::1%99]:0: {description}\n\
                     {kind} ConnectedUdpSocket.connect [fe80::2%99]:53: {description}\n"
                ),
                "{entry} {errno}: {calls:?}"
            );
            assert_eq!(
                calls,
                [
                    "socket 10".to_owned(),
                    format!("bind 0 fe80::1 99 0 28 -1 {errno}"),
                    "socket 10".to_owned(),
                    format!("connect 53 fe80::2 99 0 28 -1 {errno}"),
                ],
                "{entry} {errno}"
            );
        }
    }
}

/// 真实 IPv4 收发、伪造来源：UdpSocket.receiveFrom 与 ConnectedUdpSocket.receive 各收一个报文，来源被
/// 垫片改成带 scope 的 IPv6。
const RECEIVER: &str = r#"
fun receive(): Result<Unit, NetError> {
    val a = UdpSocket.bind(SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u))?
    val to = a.localAddr()?
    val c = ConnectedUdpSocket.connect(to)?
    val back = c.localAddr()?
    c.send(Array<UByte>(1, { index -> 5u }))?
    var buffer = Array<UByte>(4, { index -> 0u })
    val d = a.receiveFrom(&buffer)?
    println("from " + text(d.source) + " ${d.count} ${d.truncated} ${buffer[0]} ${d.source == SocketAddr(scoped(1u, 7u), 9u)}")
    a.sendTo(Array<UByte>(2, { index -> 6u }), back)?
    val e = c.receive(&buffer)?
    println("peer " + text(e.source) + " ${e.count} ${e.truncated} ${buffer[1]}")
    c.close()?
    a.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(receive()))
}
"#;

#[test]
fn a_scoped_source_is_reported_instead_of_unsupported_on_both_entries() {
    // SPEC-1033：recvmsg 给出非零 scope 的 IPv6 来源时，receiveFrom 与 receive 都成功并返回 V6Scoped
    // （此前为 Unsupported，且数组可能已被覆盖）；scope 与地址按网络序往返（4294967295 与非零各组）；
    // 非链路本地地址上的 scope 也如实返回（`[::1%7]:9`）。
    let Some(shim) = Shim::compile("net-scope-fault", SHIM_SOURCE) else {
        return;
    };
    let (_directory, entries) = build_entries(&format!("{PRELUDE}{RECEIVER}"));
    for (mode, source, same) in [
        ("linklocal", "[fe80::1%7]:9", "true"),
        ("wide", "[fe80::1234:5678:9abc:def0%4294967295]:9", "false"),
        ("loopback", "[::1%7]:9", "false"),
    ] {
        for (entry, executable) in &entries {
            let (stdout, calls) = run_shimmed(&shim, executable, &[("SHIM_RECVMSG_FORGE", mode)]);
            assert_eq!(
                stdout,
                format!("from {source} 1 false 5 {same}\npeer {source} 2 false 6\nok\n"),
                "{entry} {mode}: {calls:?}"
            );
            assert_eq!(
                calls,
                [
                    "socket 2".to_owned(),
                    "socket 2".to_owned(),
                    format!("recvmsg {mode}"),
                    format!("recvmsg {mode}"),
                ],
                "{entry} {mode}"
            );
        }
    }
}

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

/// 以垫片运行，要求退出码 0、stderr 为空，返回 stdout 与垫片日志。
fn run_shimmed(shim: &Shim, executable: &Path, settings: &[(&str, &str)]) -> (String, Vec<String>) {
    let (output, calls) = shim.run(executable, settings);
    assert_eq!(output.status.code(), Some(0), "{output:?} {calls:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    (
        String::from_utf8(output.stdout).expect("UTF-8 stdout"),
        calls,
    )
}
