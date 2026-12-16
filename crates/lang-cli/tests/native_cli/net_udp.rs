//! SPEC-0992（NET2）第 1 步：`UdpSocket.bind`、`localAddr` 与 `close` 在真实宿主 socket 上的绑定、
//! 失败分类与描述符释放（Guide v0.93，SPEC-0992）。
//!
//! 程序只用已能构建的写法（见 SPEC-0992 §9 已知边界）：`?` 取出 owner，显式 close 或由作用域结束关闭。描述符泄漏用
//! 低 `RLIMIT_NOFILE` 观察：若 drop 或 bind 失败路径漏关描述符，循环会在几十次内遇到 EMFILE。
use std::{
    ffi::OsStr,
    net::UdpSocket as HostSocket,
    os::unix::process::CommandExt,
    process::{Command, Output},
};

use super::{TestDirectory, assert_both_native_entries, run};

/// 低于循环里打开的描述符总数；stdin/stdout/stderr 之外只够少量同时打开的 socket。
const DESCRIPTOR_LIMIT: u64 = 32;

/// 构建单文件程序并在 `RLIMIT_NOFILE = DESCRIPTOR_LIMIT` 下运行。
fn run_with_descriptor_limit(source_text: &str) -> Output {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    std::fs::write(&source, source_text).unwrap();
    let executable = directory.join("main");
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "{built:?}");
    let mut command = Command::new(&executable);
    // SAFETY: setrlimit is async-signal-safe and only touches the child process.
    unsafe {
        command.pre_exec(|| {
            let limit = libc::rlimit {
                rlim_cur: DESCRIPTOR_LIMIT as libc::rlim_t,
                rlim_max: DESCRIPTOR_LIMIT as libc::rlim_t,
            };
            if libc::setrlimit(libc::RLIMIT_NOFILE, &limit) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    command.output().expect("program must start")
}

const PRELUDE: &str = r#"
import koven.net.*

fun done(): Unit {}

fun loopback(): SocketAddr = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u)

fun kindName(error: NetError): String = when (error.kind) {
    NetErrorKind.InvalidInput -> "invalid"
    NetErrorKind.AddressInUse -> "in-use"
    NetErrorKind.AddressNotAvailable -> "not-available"
    NetErrorKind.Other -> "other"
    else -> "unexpected"
}

fun report(r: Result<Unit, NetError>): String = when (r) {
    is Ok -> "ok"
    is Err -> kindName(r.error) + " " + r.error.operation + " " + r.error.description
}
fun sameEndpoint(error: NetError, addr: SocketAddr): Boolean {
    val at = error.endpoint
    if (at == null) { return false }
    return at == addr
}

fun endpointOf(r: Result<Unit, NetError>, addr: SocketAddr): String = when (r) {
    is Ok -> "no error"
    is Err -> if (sameEndpoint(r.error, addr)) "endpoint matches" else "endpoint differs"
}
"#;

#[test]
fn bind_local_addr_and_close_on_both_entries() {
    // 端口 0 由宿主分配；localAddr 读回 127.0.0.1 与非零端口，显式 close 返回 Ok。
    assert_both_native_entries(
        &format!(
            "{PRELUDE}{}",
            r#"
fun lifecycle(): Result<Unit, NetError> {
    val socket = UdpSocket.bind(loopback())?
    val addr = socket.localAddr()?
    println("${addr.ip == IpAddr.V4(127u, 0u, 0u, 1u)} ${addr.port.toInt() != 0}")
    socket.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(lifecycle()))
}
"#
        ),
        b"true true\nok\n",
    );
}

#[test]
fn sockets_dropped_at_scope_end_release_their_descriptors() {
    // 每轮两个 socket 都只由作用域结束关闭；漏关会在第 15 轮前触到 EMFILE。
    let output = run_with_descriptor_limit(&format!(
        "{PRELUDE}{}",
        r#"
fun pair(): Result<Unit, NetError> {
    val a = UdpSocket.bind(loopback())?
    val b = UdpSocket.bind(loopback())?
    val addr = b.localAddr()?
    return Ok(done())
}

fun main(): Unit {
    var ok = 0
    var round = 0
    while (round < 200) {
        val r = pair()
        if (r is Ok) { ok = ok + 1 }
        round = round + 1
    }
    println("${ok}")
}
"#
    ));
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(output.stdout, b"200\n", "{output:?}");
}

#[test]
fn explicit_close_in_a_loop_releases_each_descriptor() {
    let output = run_with_descriptor_limit(&format!(
        "{PRELUDE}{}",
        r#"
fun once(): Result<Unit, NetError> {
    val socket = UdpSocket.bind(loopback())?
    socket.close()?
    return Ok(done())
}

fun main(): Unit {
    var ok = 0
    var round = 0
    while (round < 200) {
        val r = once()
        if (r is Ok) { ok = ok + 1 }
        round = round + 1
    }
    println("${ok}")
}
"#
    ));
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(output.stdout, b"200\n", "{output:?}");
}

#[test]
fn a_second_bind_on_the_same_port_reports_address_in_use_on_both_entries() {
    // 不设 SO_REUSEADDR：同一程序内第二个 socket 绑定已占用的端点失败，错误带请求端点。
    assert_both_native_entries(
        &format!(
            "{PRELUDE}{}",
            r#"
fun again(addr: SocketAddr): Result<Unit, NetError> {
    val second = UdpSocket.bind(addr)?
    return Ok(done())
}

fun twice(): Result<Unit, NetError> {
    val first = UdpSocket.bind(loopback())?
    val addr = first.localAddr()?
    val r = again(addr)
    println(report(r))
    println(endpointOf(r, addr))
    first.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(twice()))
}
"#
        ),
        b"in-use UdpSocket.bind address already in use\nendpoint matches\nok\n",
    );
}

#[test]
fn binding_a_port_held_by_the_host_fails_without_leaking() {
    // 宿主 UDP socket 占住端口；Koven 程序 100 次 bind 都得到 AddressInUse，失败路径不留描述符。
    let held = HostSocket::bind("127.0.0.1:0").expect("host loopback must be available");
    let port = held.local_addr().unwrap().port();
    let output = run_with_descriptor_limit(&format!(
        r#"{PRELUDE}
fun attempt(addr: SocketAddr): Result<Unit, NetError> {{
    val socket = UdpSocket.bind(addr)?
    return Ok(done())
}}

fun main(): Unit {{
    val addr = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), {port}u)
    var inUse = 0
    var round = 0
    while (round < 100) {{
        val r = attempt(addr)
        if (report(r) == "in-use UdpSocket.bind address already in use") {{ inUse = inUse + 1 }}
        round = round + 1
    }}
    println("${{inUse}}")
}}
"#
    ));
    drop(held);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(output.stdout, b"100\n", "{output:?}");
}

#[test]
fn binding_a_non_local_address_reports_address_not_available() {
    // 192.0.2.1（TEST-NET-1）不属于本机。
    assert_both_native_entries(
        &format!(
            "{PRELUDE}{}",
            r#"
fun foreign(): Result<Unit, NetError> {
    val socket = UdpSocket.bind(SocketAddr(IpAddr.V4(192u, 0u, 2u, 1u), 0u))?
    return Ok(done())
}

fun main(): Unit {
    println(report(foreign()))
}
"#
        ),
        b"not-available UdpSocket.bind address not available\n",
    );
}
