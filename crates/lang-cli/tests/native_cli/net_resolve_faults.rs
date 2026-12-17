//! NET3：`SocketAddr.resolve`／`TcpStream.connectHost` 在受控宿主答复下的行为（SPEC-1032 §5）。
//!
//! 测试时用 `cc` 把 LD_PRELOAD 垫片编译进临时目录（`preload_shim`）。垫片完全替换 `getaddrinfo` 与
//! `freeaddrinfo`（不调用宿主解析器），并包装 `connect` 只做记录：
//!
//! - `SHIM_GAI=fail:<NAME>`：返回 `<netdb.h>` 的 `EAI_<NAME>`，不分配链表；`fail:BADFLAGS` 代表「其他」。
//! - `SHIM_GAI=list:<条目,…>`：按给出顺序返回链表，条目为 `4:a.b.c.d`、`6:<IPv6>`、`6s:<IPv6>`（scope id 7）
//!   或 `unix`（`AF_UNIX` 族）；`list:` 为成功但空链表（宿主违约）。
//! - `SHIM_GAI=many`：150 条 IPv4，`10.0.0.(i / 2)` 两两重复，共 75 个不同地址。
//! - `SHIM_LOG=path`：每次调用追加一行：`getaddrinfo <host> <family> <socktype> <flags> <service>`
//!   （service 为 `null` 或原文）、`freeaddrinfo <是否为垫片分配的链表 1/0>`、
//!   `connect <a.b.c.d|v6> <port> <返回值>`。测试据此确认调用次数、hints 与释放。
//!
//! 每个程序都构建单文件与项目两个入口，逐个注入。
use std::{
    ffi::OsStr,
    fs,
    net::TcpListener as HostListener,
    path::{Path, PathBuf},
};

use super::{TestDirectory, preload_shim::Shim, run};

const SHIM_SOURCE: &str = r#"
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/types.h>
#include <unistd.h>

static void note(const char *format, ...) {
    const char *path = getenv("SHIM_LOG");
    if (path == NULL) return;
    char line[512];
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

/* 垫片分配的节点：addrinfo 在前，sockaddr 存储紧随其后，用 magic 认出自己的链表。 */
struct node {
    struct addrinfo info;
    struct sockaddr_storage storage;
    unsigned magic;
};

static const unsigned MAGIC = 0x6b6f76u;

static struct addrinfo *append(struct addrinfo **tail_next, int family) {
    struct node *n = calloc(1, sizeof *n);
    if (n == NULL) _exit(94);
    n->magic = MAGIC;
    n->info.ai_family = family;
    n->info.ai_socktype = SOCK_STREAM;
    n->info.ai_protocol = IPPROTO_TCP;
    n->info.ai_addr = (struct sockaddr *)&n->storage;
    *tail_next = &n->info;
    return &n->info;
}

static struct addrinfo *add_v4(struct addrinfo **tail_next, const char *text) {
    struct addrinfo *info = append(tail_next, AF_INET);
    struct sockaddr_in *sin = (struct sockaddr_in *)info->ai_addr;
    sin->sin_family = AF_INET;
    if (inet_pton(AF_INET, text, &sin->sin_addr) != 1) _exit(93);
    info->ai_addrlen = sizeof *sin;
    return info;
}

static struct addrinfo *add_v6(struct addrinfo **tail_next, const char *text, unsigned scope) {
    struct addrinfo *info = append(tail_next, AF_INET6);
    struct sockaddr_in6 *sin6 = (struct sockaddr_in6 *)info->ai_addr;
    sin6->sin6_family = AF_INET6;
    sin6->sin6_scope_id = scope;
    if (inet_pton(AF_INET6, text, &sin6->sin6_addr) != 1) _exit(92);
    info->ai_addrlen = sizeof *sin6;
    return info;
}

static int eai(const char *name) {
    if (strcmp(name, "NONAME") == 0) return EAI_NONAME;
    if (strcmp(name, "NODATA") == 0) return EAI_NODATA;
    if (strcmp(name, "ADDRFAMILY") == 0) return EAI_ADDRFAMILY;
    if (strcmp(name, "AGAIN") == 0) return EAI_AGAIN;
    if (strcmp(name, "FAIL") == 0) return EAI_FAIL;
    if (strcmp(name, "MEMORY") == 0) return EAI_MEMORY;
    if (strcmp(name, "SYSTEM") == 0) return EAI_SYSTEM;
    if (strcmp(name, "BADFLAGS") == 0) return EAI_BADFLAGS;
    note("unknown eai %s\n", name);
    _exit(91);
}

int getaddrinfo(const char *host, const char *service, const struct addrinfo *hints,
                struct addrinfo **result) {
    note("getaddrinfo %s %d %d %d %s\n", host == NULL ? "(null)" : host,
         hints == NULL ? -1 : hints->ai_family, hints == NULL ? -1 : hints->ai_socktype,
         hints == NULL ? -1 : hints->ai_flags, service == NULL ? "null" : service);
    const char *mode = getenv("SHIM_GAI");
    if (mode == NULL) mode = "fail:NONAME";
    if (strncmp(mode, "fail:", 5) == 0) {
        if (strcmp(mode + 5, "SYSTEM") == 0) errno = EMFILE;
        return eai(mode + 5);
    }
    struct addrinfo *head = NULL;
    struct addrinfo **next = &head;
    if (strcmp(mode, "many") == 0) {
        for (int i = 0; i < 150; i++) {
            char text[32];
            snprintf(text, sizeof text, "10.0.0.%d", i / 2);
            next = &add_v4(next, text)->ai_next;
        }
    } else if (strncmp(mode, "list:", 5) == 0) {
        char copy[1024];
        snprintf(copy, sizeof copy, "%s", mode + 5);
        char *save = NULL;
        for (char *item = strtok_r(copy, ",", &save); item != NULL;
             item = strtok_r(NULL, ",", &save)) {
            if (strncmp(item, "4:", 2) == 0) {
                next = &add_v4(next, item + 2)->ai_next;
            } else if (strncmp(item, "6s:", 3) == 0) {
                next = &add_v6(next, item + 3, 7)->ai_next;
            } else if (strncmp(item, "6:", 2) == 0) {
                next = &add_v6(next, item + 2, 0)->ai_next;
            } else if (strcmp(item, "unix") == 0) {
                struct addrinfo *info = append(next, AF_UNIX);
                info->ai_addr->sa_family = AF_UNIX;
                info->ai_addrlen = sizeof(struct sockaddr_storage);
                next = &info->ai_next;
            } else {
                note("unknown item %s\n", item);
                _exit(90);
            }
        }
    } else {
        note("unknown mode %s\n", mode);
        _exit(89);
    }
    *result = head;
    return 0;
}

void freeaddrinfo(struct addrinfo *list) {
    int ours = list == NULL || ((struct node *)list)->magic == MAGIC;
    note("freeaddrinfo %d\n", ours);
    while (list != NULL) {
        struct addrinfo *next = list->ai_next;
        free(list);
        list = next;
    }
}

int connect(int fd, const struct sockaddr *address, socklen_t length) {
    static int (*real)(int, const struct sockaddr *, socklen_t);
    if (real == NULL) real = (int (*)(int, const struct sockaddr *, socklen_t))dlsym(RTLD_NEXT, "connect");
    int result = real(fd, address, length);
    int saved = errno;
    char text[64] = "?";
    unsigned port = 0;
    if (address->sa_family == AF_INET) {
        const struct sockaddr_in *sin = (const struct sockaddr_in *)address;
        inet_ntop(AF_INET, &sin->sin_addr, text, sizeof text);
        port = ntohs(sin->sin_port);
    } else if (address->sa_family == AF_INET6) {
        strcpy(text, "v6");
        port = ntohs(((const struct sockaddr_in6 *)address)->sin6_port);
    }
    note("connect %s %u %d\n", text, port, result);
    errno = saved;
    return result;
}
"#;

const PRELUDE: &str = r#"
import koven.net.*

fun done(): Unit {}

fun kindName(error: NetError): String = when (error.kind) {
    NetErrorKind.InvalidInput -> "invalid"
    NetErrorKind.HostNotFound -> "not-found"
    NetErrorKind.Unsupported -> "unsupported"
    NetErrorKind.ConnectionRefused -> "refused"
    NetErrorKind.Other -> "other"
    else -> "unexpected"
}

fun endpointText(error: NetError): String {
    val at = error.endpoint
    if (at == null) { return "null" }
    return netText(at)
}

fun describe(error: NetError): String =
    kindName(error) + " " + error.operation + " " + endpointText(error) + " " + error.description
"#;

/// 解析程序：按参数解析 `example.test`（端口 7），打印条数与每个地址，或错误。
const RESOLVER: &str = r#"
fun netText(addr: SocketAddr): String = "${addr}"

fun list(): Result<Unit, NetError> {
    val addrs = SocketAddr.resolve("HOST", 7u)?
    var text = "${addrs.size}"
    for (addr in addrs) {
        text = text + " " + netText(addr)
    }
    println(text)
    return Ok(done())
}

fun main(): Unit {
    val r = list()
    when (r) {
        is Ok -> println("ok")
        is Err -> println(describe(r.error))
    }
}
"#;

/// 连接程序：connectHost 到 `example.test:PORT`，打印成功或错误（含 endpoint）。本 unit 有条件关闭的流，
/// 地址只插值标量字段（SPEC-0992 §9 的 Display 插值边界）。
const CONNECTOR: &str = r#"
fun ipText(ip: IpAddr): String = when (ip) {
    is IpAddr.V4 -> "${ip.a}.${ip.b}.${ip.c}.${ip.d}"
    is IpAddr.V6 -> "v6"
    is IpAddr.V6Scoped -> "v6-scoped"
}

fun netText(addr: SocketAddr): String = ipText(addr.ip) + ":" + "${addr.port}"

fun attempt(): Result<Unit, NetError> {
    val stream = TcpStream.connectHost("example.test", PORTu)?
    val peer = stream.peerAddr()?
    println("connected " + "${peer.port.toInt() == PORT}")
    stream.close()?
    return Ok(done())
}

fun main(): Unit {
    val r = attempt()
    when (r) {
        is Ok -> println("ok")
        is Err -> println(describe(r.error))
    }
}
"#;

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

fn resolver(host: &str) -> (TestDirectory, [(&'static str, PathBuf); 2]) {
    build_entries(&format!("{PRELUDE}{RESOLVER}").replace("HOST", host))
}

/// 一次解析的宿主调用记录：hints 为 AF_UNSPEC、SOCK_STREAM、flags 0，服务参数为 NULL。
fn lookup(host: &str) -> String {
    format!(
        "getaddrinfo {host} {} {} 0 null",
        libc::AF_UNSPEC,
        libc::SOCK_STREAM
    )
}

#[test]
fn host_answers_map_to_host_not_found_or_other_without_freeing_on_both_entries() {
    // EAI 码逐个注入：NONAME／NODATA／ADDRFAMILY → HostNotFound，其余 → Other（描述各不相同，附主机名）；
    // 宿主未分配链表，不调用 freeaddrinfo；endpoint 为 null。
    let Some(shim) = Shim::compile("net-resolve-fault", SHIM_SOURCE) else {
        return;
    };
    let (_directory, entries) = resolver("example.test");
    for (entry, executable) in &entries {
        for (code, expected) in [
            (
                "NONAME",
                "not-found SocketAddr.resolve null host not found: example.test",
            ),
            (
                "NODATA",
                "not-found SocketAddr.resolve null host not found: example.test",
            ),
            (
                "ADDRFAMILY",
                "not-found SocketAddr.resolve null host not found: example.test",
            ),
            (
                "AGAIN",
                "other SocketAddr.resolve null temporary failure in name resolution: example.test",
            ),
            (
                "FAIL",
                "other SocketAddr.resolve null name server failure: example.test",
            ),
            (
                "MEMORY",
                "other SocketAddr.resolve null out of memory: example.test",
            ),
            (
                "SYSTEM",
                "other SocketAddr.resolve null system error: example.test",
            ),
            (
                "BADFLAGS",
                "other SocketAddr.resolve null name resolution failed: example.test",
            ),
        ] {
            let mode = format!("fail:{code}");
            let (stdout, calls) = run_shimmed(&shim, executable, &[("SHIM_GAI", &mode)]);
            assert_eq!(stdout, format!("{expected}\n"), "{entry} {code}: {calls:?}");
            assert_eq!(calls, [lookup("example.test")], "{entry} {code}");
        }
    }
}

#[test]
fn results_keep_host_order_drop_duplicates_and_scoped_addresses_on_both_entries() {
    // 宿主顺序原样保留；完全相同的地址只保留第一次出现；带 scope 的 IPv6 与非 IP 族被跳过；每个地址带调用方
    // 端口；成功路径恰好一次 freeaddrinfo（释放的是宿主给出的链表）。
    let Some(shim) = Shim::compile("net-resolve-fault", SHIM_SOURCE) else {
        return;
    };
    let (_directory, entries) = resolver("example.test");
    for (entry, executable) in &entries {
        for (mode, expected) in [
            (
                "list:4:10.1.2.3,6:::1,4:10.1.2.3,unix,4:10.1.2.4,6s:fe80::1,6:::1,6:2001:db8::5",
                "4 10.1.2.3:7 [::1]:7 10.1.2.4:7 [2001:db8::5]:7\nok\n",
            ),
            ("list:6:::1,4:127.0.0.1", "2 [::1]:7 127.0.0.1:7\nok\n"),
            ("list:6s:fe80::1,4:10.9.8.7", "1 10.9.8.7:7\nok\n"),
            (
                "list:6s:fe80::1,unix",
                "unsupported SocketAddr.resolve null only scoped addresses: example.test\n",
            ),
        ] {
            let (stdout, calls) = run_shimmed(&shim, executable, &[("SHIM_GAI", mode)]);
            assert_eq!(stdout, expected, "{entry} {mode}: {calls:?}");
            assert_eq!(
                calls,
                [lookup("example.test"), "freeaddrinfo 1".to_owned()],
                "{entry} {mode}"
            );
        }
        // 宿主成功却给出空链表（违约）：Other，没有可释放的链表，不调用 freeaddrinfo。
        let (stdout, calls) = run_shimmed(&shim, executable, &[("SHIM_GAI", "list:")]);
        assert_eq!(
            stdout, "other SocketAddr.resolve null name resolution failed: example.test\n",
            "{entry}: {calls:?}"
        );
        assert_eq!(calls, [lookup("example.test")], "{entry}");
    }
}

#[test]
fn at_most_sixty_four_distinct_addresses_are_kept_in_order_on_both_entries() {
    // 150 条（两两重复，75 个不同地址）：得到前 64 个不同地址 10.0.0.0..=10.0.0.63，顺序不变，释放一次。
    let Some(shim) = Shim::compile("net-resolve-fault", SHIM_SOURCE) else {
        return;
    };
    let (_directory, entries) = resolver("example.test");
    let mut expected = String::from("64");
    for index in 0..64 {
        expected.push_str(&format!(" 10.0.0.{index}:7"));
    }
    expected.push_str("\nok\n");
    for (entry, executable) in &entries {
        let (stdout, calls) = run_shimmed(&shim, executable, &[("SHIM_GAI", "many")]);
        assert_eq!(stdout, expected, "{entry}");
        assert_eq!(
            calls,
            [lookup("example.test"), "freeaddrinfo 1".to_owned()],
            "{entry}"
        );
    }
}

#[test]
fn invalid_host_names_never_reach_the_host_on_both_entries() {
    // 空串、NUL、非 ASCII、`[` 开头与 254 字节（无末尾点）在标准库内拒绝，垫片日志为空；253 字节与带末尾点
    // 的 254 字节交给宿主（这里答 NONAME）。
    let Some(shim) = Shim::compile("net-resolve-fault", SHIM_SOURCE) else {
        return;
    };
    let long = "a".repeat(253);
    let dotted = format!("{long}.");
    let too_long = "a".repeat(254);
    for (host, expected, reaches) in [
        ("", "host name is empty", false),
        ("local\\0host", "host name contains NUL", false),
        ("bücher.test", "host name is not ASCII", false),
        ("[::1]", "host name starts with a bracket", false),
        (
            too_long.as_str(),
            "host name is longer than 253 bytes",
            false,
        ),
        (long.as_str(), "", true),
        (dotted.as_str(), "", true),
    ] {
        let (_directory, entries) = resolver(host);
        for (entry, executable) in &entries {
            let (stdout, calls) = run_shimmed(&shim, executable, &[]);
            if reaches {
                assert_eq!(
                    stdout,
                    format!("not-found SocketAddr.resolve null host not found: {host}\n"),
                    "{entry} {host}"
                );
                assert_eq!(calls, [lookup(host)], "{entry} {host}");
            } else {
                assert_eq!(
                    stdout,
                    format!("invalid SocketAddr.resolve null {expected}\n"),
                    "{entry} {host}"
                );
                assert!(calls.is_empty(), "{entry} {host}: {calls:?}");
            }
        }
    }
}

#[test]
fn connect_host_tries_each_address_once_in_order_on_both_entries() {
    // 宿主只在 127.0.0.1 上监听：先返回 127.0.0.2（无监听，拒绝）再返回 127.0.0.1 时恰好两次 connect、
    // 第二次成功；两个地址都拒绝时恰好两次 connect，错误取最后一次，endpoint 为最后的地址；解析失败时没有
    // connect，endpoint 为 null。
    let Some(shim) = Shim::compile("net-resolve-fault", SHIM_SOURCE) else {
        return;
    };
    let host = HostListener::bind("127.0.0.1:0").expect("host loopback must be available");
    let port = host.local_addr().unwrap().port();
    let (_directory, entries) =
        build_entries(&format!("{PRELUDE}{CONNECTOR}").replace("PORT", &port.to_string()));
    for (entry, executable) in &entries {
        let (stdout, calls) = run_shimmed(
            &shim,
            executable,
            &[("SHIM_GAI", "list:4:127.0.0.2,4:127.0.0.1")],
        );
        assert_eq!(stdout, "connected true\nok\n", "{entry}: {calls:?}");
        assert_eq!(
            calls,
            [
                lookup("example.test"),
                "freeaddrinfo 1".to_owned(),
                format!("connect 127.0.0.2 {port} -1"),
                format!("connect 127.0.0.1 {port} 0"),
            ],
            "{entry}"
        );
        let (mut accepted, _) = host.accept().expect("the second attempt must connect");
        let _ = std::io::Read::read(&mut accepted, &mut [0u8; 1]);

        let (stdout, calls) = run_shimmed(
            &shim,
            executable,
            &[("SHIM_GAI", "list:4:127.0.0.2,4:127.0.0.3")],
        );
        assert_eq!(
            stdout,
            format!("refused TcpStream.connectHost 127.0.0.3:{port} connection refused\n"),
            "{entry}: {calls:?}"
        );
        assert_eq!(
            calls,
            [
                lookup("example.test"),
                "freeaddrinfo 1".to_owned(),
                format!("connect 127.0.0.2 {port} -1"),
                format!("connect 127.0.0.3 {port} -1"),
            ],
            "{entry}"
        );

        let (stdout, calls) = run_shimmed(&shim, executable, &[("SHIM_GAI", "fail:NONAME")]);
        assert_eq!(
            stdout, "not-found TcpStream.connectHost null host not found: example.test\n",
            "{entry}: {calls:?}"
        );
        assert_eq!(calls, [lookup("example.test")], "{entry}");
    }
}

#[test]
fn connect_host_skips_an_unscoped_link_local_result_without_calling_the_host_on_both_entries() {
    // SPEC-1033：resolve 不返回带 scope 的地址，但可能返回不带 scope 的链路本地 IPv6。connectHost 对它按
    // connect 的输入规则记一次 InvalidInput 尝试，不调用宿主 connect：其后的地址照常尝试；它是最后一个
    // 地址时错误为 InvalidInput，endpoint 为该地址。
    let Some(shim) = Shim::compile("net-resolve-fault", SHIM_SOURCE) else {
        return;
    };
    let host = HostListener::bind("127.0.0.1:0").expect("host loopback must be available");
    let port = host.local_addr().unwrap().port();
    let (_directory, entries) =
        build_entries(&format!("{PRELUDE}{CONNECTOR}").replace("PORT", &port.to_string()));
    for (entry, executable) in &entries {
        let (stdout, calls) = run_shimmed(
            &shim,
            executable,
            &[("SHIM_GAI", "list:6:fe80::1,4:127.0.0.1")],
        );
        assert_eq!(stdout, "connected true\nok\n", "{entry}: {calls:?}");
        assert_eq!(
            calls,
            [
                lookup("example.test"),
                "freeaddrinfo 1".to_owned(),
                format!("connect 127.0.0.1 {port} 0"),
            ],
            "{entry}"
        );
        let (mut accepted, _) = host.accept().expect("the IPv4 attempt must connect");
        let _ = std::io::Read::read(&mut accepted, &mut [0u8; 1]);

        let (stdout, calls) = run_shimmed(
            &shim,
            executable,
            &[("SHIM_GAI", "list:4:127.0.0.2,6:fe80::1")],
        );
        assert_eq!(
            stdout,
            format!("invalid TcpStream.connectHost v6:{port} invalid argument\n"),
            "{entry}: {calls:?}"
        );
        assert_eq!(
            calls,
            [
                lookup("example.test"),
                "freeaddrinfo 1".to_owned(),
                format!("connect 127.0.0.2 {port} -1"),
            ],
            "{entry}"
        );
    }
}
