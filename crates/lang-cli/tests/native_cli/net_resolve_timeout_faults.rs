//! SPEC-1045：带时限的 `SocketAddr.resolve` 与 `TcpStream.connectHost` 在宿主解析器迟迟不答时的端到端行为。
//!
//! 同 `net_resolve_faults` 用 LD_PRELOAD 垫片（`preload_shim`）完全替换 `getaddrinfo`／`freeaddrinfo`：
//! `SHIM_GAI_DELAY_MS=<n>` 让每次查询先睡 n 毫秒再答 `127.0.0.1`（`SHIM_GAI_DELAY_MS=block` 一直不答），
//! `SHIM_LOG` 记录 `getaddrinfo <host>` 与 `freeaddrinfo`。程序自己用 `koven.time.markNow` 计时（与运行时
//! 截止时间同为 `CLOCK_MONOTONIC`），只打印是否早返回、是否等了查询，不打印耗时与端口。每个程序都构建单文件
//! 与项目两个入口。
use std::{
    ffi::OsStr,
    fs,
    net::TcpListener as HostListener,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use super::{TestDirectory, preload_shim::Shim, run};

const SHIM_SOURCE: &str = r#"
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>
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

struct node {
    struct addrinfo info;
    struct sockaddr_in address;
};

int getaddrinfo(const char *host, const char *service, const struct addrinfo *hints,
                struct addrinfo **result) {
    (void)service;
    (void)hints;
    note("getaddrinfo %s\n", host);
    const char *delay = getenv("SHIM_GAI_DELAY_MS");
    if (delay != NULL && strcmp(delay, "block") == 0) {
        for (;;) pause();
    }
    long ms = delay == NULL ? 0 : atol(delay);
    struct timespec spec = {(time_t)(ms / 1000), (ms % 1000) * 1000000L};
    while (nanosleep(&spec, &spec) != 0 && errno == EINTR) {
    }
    struct node *n = calloc(1, sizeof *n);
    if (n == NULL) return EAI_MEMORY;
    n->info.ai_family = AF_INET;
    n->info.ai_socktype = SOCK_STREAM;
    n->info.ai_addr = (struct sockaddr *)&n->address;
    n->info.ai_addrlen = sizeof n->address;
    n->address.sin_family = AF_INET;
    n->address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    *result = &n->info;
    return 0;
}

void freeaddrinfo(struct addrinfo *list) {
    note("freeaddrinfo\n");
    free(list);
}
"#;

/// 先带时限解析、再带时限 connectHost（同一端口 PORT），各自报告结果、是否早返回、是否等满查询；
/// 最后睡 WAIT 毫秒，让到期后仍在跑的后台查询有机会结束。
const PROGRAM: &str = r#"
import koven.net.*
import koven.time.*

fun done(): Unit {}

fun kindName(error: NetError): String = when (error.kind) {
    NetErrorKind.TimedOut -> "TimedOut"
    else -> "other"
}

fun endpointText(error: NetError): String {
    val at = error.endpoint
    if (at == null) { return "null" }
    return "set"
}

fun describe(error: NetError): String =
    kindName(error) + " " + error.operation + " " + endpointText(error) + " " + error.description

fun timing(waited: Long): Unit {
    if (waited >= TIMEOUTL) { println("not early") } else { println("early") }
    if (waited < LOOKUPL) { println("did not wait for the lookup") } else { println("waited for the lookup") }
}

fun count(): Result<Int, NetError> {
    val addrs = SocketAddr.resolve("example.test", 7u, TIMEOUT.milliseconds)?
    return Ok(addrs.size)
}

fun attempt(): Result<Unit, NetError> {
    val stream = TcpStream.connectHost("example.test", PORTu, TIMEOUT.milliseconds)?
    stream.close()?
    return Ok(done())
}

fun main(): Unit {
    val lookupMark = markNow()
    val found = count()
    val lookupWaited = lookupMark.elapsedNow().inWholeMilliseconds
    when (found) {
        is Ok -> println("resolved " + "${found.success}")
        is Err -> println(describe(found.error))
    }
    timing(lookupWaited)
    val connectMark = markNow()
    val connected = attempt()
    val connectWaited = connectMark.elapsedNow().inWholeMilliseconds
    when (connected) {
        is Ok -> println("connected")
        is Err -> println(describe(connected.error))
    }
    timing(connectWaited)
    sleep(WAIT.milliseconds)
    println("ok")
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

fn program(port: u16, timeout: u64, lookup: u64, wait: u64) -> String {
    PROGRAM
        .replace("PORT", &port.to_string())
        .replace("TIMEOUT", &timeout.to_string())
        .replace("LOOKUP", &lookup.to_string())
        .replace("WAIT", &wait.to_string())
}

/// 以垫片运行，要求退出码 0、stderr 为空；返回 stdout、垫片日志与总耗时。
fn run_shimmed(shim: &Shim, executable: &Path, delay: &str) -> (String, Vec<String>, Duration) {
    let start = Instant::now();
    let (output, calls) = shim.run(executable, &[("SHIM_GAI_DELAY_MS", delay)]);
    let elapsed = start.elapsed();
    assert_eq!(output.status.code(), Some(0), "{output:?} {calls:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    (
        String::from_utf8(output.stdout).expect("UTF-8 stdout"),
        calls,
        elapsed,
    )
}

#[test]
fn a_slow_host_lookup_times_out_without_waiting_for_it_on_both_entries() {
    // 查询要 1500 毫秒、时限 200 毫秒：两次都在不早于 200 毫秒、远早于查询结束时返回 TimedOut，endpoint 为
    // null，operation 各自不变；connectHost 没有发起连接。程序随后睡 2500 毫秒，后台查询各自跑完并
    // 释放链表（两次 freeaddrinfo），进程正常退出。
    let Some(shim) = Shim::compile("net-resolve-timeout", SHIM_SOURCE) else {
        return;
    };
    let host = HostListener::bind("127.0.0.1:0").expect("host loopback must be available");
    let port = host.local_addr().unwrap().port();
    let (_directory, entries) = build_entries(&program(port, 200, 1000, 2500));
    for (entry, executable) in &entries {
        let (stdout, calls, _) = run_shimmed(&shim, executable, "1500");
        assert_eq!(
            stdout,
            "TimedOut SocketAddr.resolve null timed out\nnot early\ndid not wait for the lookup\n\
             TimedOut TcpStream.connectHost null timed out\nnot early\ndid not wait for the lookup\nok\n",
            "{entry}: {calls:?}"
        );
        assert_eq!(
            calls,
            [
                "getaddrinfo example.test",
                "getaddrinfo example.test",
                "freeaddrinfo",
                "freeaddrinfo",
            ],
            "{entry}"
        );
    }
    host.set_nonblocking(true).unwrap();
    assert!(host.accept().is_err(), "connectHost must not connect");
}

#[test]
fn a_lookup_that_never_answers_still_times_out_and_the_process_exits_on_both_entries() {
    // 宿主解析器永不答复：两次都按时 TimedOut；进程退出时后台线程仍阻塞在查询里，不拖住退出。
    let Some(shim) = Shim::compile("net-resolve-timeout", SHIM_SOURCE) else {
        return;
    };
    let host = HostListener::bind("127.0.0.1:0").expect("host loopback must be available");
    let port = host.local_addr().unwrap().port();
    let (_directory, entries) = build_entries(&program(port, 200, 5000, 0));
    for (entry, executable) in &entries {
        let (stdout, calls, elapsed) = run_shimmed(&shim, executable, "block");
        assert_eq!(
            stdout,
            "TimedOut SocketAddr.resolve null timed out\nnot early\ndid not wait for the lookup\n\
             TimedOut TcpStream.connectHost null timed out\nnot early\ndid not wait for the lookup\nok\n",
            "{entry}: {calls:?}"
        );
        assert_eq!(
            calls,
            ["getaddrinfo example.test", "getaddrinfo example.test"],
            "{entry}"
        );
        assert!(elapsed < Duration::from_secs(20), "{entry}: {elapsed:?}");
    }
}

#[test]
fn a_lookup_that_answers_in_time_resolves_and_connects_on_both_entries() {
    // 查询 100 毫秒、时限 3000 毫秒：解析得到 1 个地址，connectHost 在剩余时间内连上；调用方取结果并恰好
    // 释放一次链表。
    let Some(shim) = Shim::compile("net-resolve-timeout", SHIM_SOURCE) else {
        return;
    };
    let host = HostListener::bind("127.0.0.1:0").expect("host loopback must be available");
    let port = host.local_addr().unwrap().port();
    let (_directory, entries) = build_entries(&program(port, 3000, 3000, 0));
    for (entry, executable) in &entries {
        let (stdout, calls, _) = run_shimmed(&shim, executable, "100");
        assert_eq!(
            stdout,
            "resolved 1\nearly\ndid not wait for the lookup\nconnected\nearly\ndid not wait for the lookup\nok\n",
            "{entry}: {calls:?}"
        );
        assert_eq!(
            calls,
            [
                "getaddrinfo example.test",
                "freeaddrinfo",
                "getaddrinfo example.test",
                "freeaddrinfo",
            ],
            "{entry}"
        );
        let (mut accepted, _) = host.accept().expect("connectHost must connect");
        let _ = std::io::Read::read(&mut accepted, &mut [0u8; 1]);
    }
}
