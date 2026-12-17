//! SPEC-0992（NET2）IPv6：`UdpSocket` 在 `[::1]` 上收发、地址族不一致为 `InvalidInput`，`[::]` 绑定为
//! 仅 IPv6（收不到 IPv4 报文）。Guide v0.93，SPEC-0992 §5。
//!
//! 与 `net_stream_ipv6` 相同的约定：宿主缺 IPv6（无法 bind 或回环收发 `[::1]`）时测试失败，并以
//! `environment blocked:` 开头说明原因。这是环境阻塞，不是通过，不跳过，也不降级为 IPv4-only。
//! 只有宿主层门禁失败才算环境阻塞；每个测试先用同一程序在 IPv4 上跑正对照，阻塞不掩盖程序错误。
use std::{
    ffi::OsStr,
    io::{BufRead, BufReader, Read},
    net::{Ipv6Addr, SocketAddrV6, UdpSocket as HostSocket},
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

use super::{TestDirectory, assert_both_native_entries, run};

const IO_TIMEOUT: Duration = Duration::from_secs(5);
const KOVEN_LOOPBACK_V4: &str = "IpAddr.V4(127u, 0u, 0u, 1u)";
const KOVEN_LOOPBACK_V6: &str = "IpAddr.V6(0u, 0u, 0u, 0u, 0u, 0u, 0u, 1u)";

fn blocked(what: &str, error: impl std::fmt::Display) -> ! {
    panic!("environment blocked: {what}: {error}")
}

/// 宿主层门禁：`[::1]:0` 能 bind，且能给自己发一个报文并收到。失败即环境阻塞。
fn require_host_ipv6_loopback() {
    let socket = HostSocket::bind(SocketAddrV6::new(Ipv6Addr::LOCALHOST, 0, 0, 0))
        .unwrap_or_else(|error| blocked("bind [::1]:0", error));
    socket.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
    let target = socket.local_addr().unwrap();
    socket
        .send_to(b"gate", target)
        .unwrap_or_else(|error| blocked("send to [::1]", error));
    let mut buffer = [0u8; 8];
    socket
        .recv_from(&mut buffer)
        .unwrap_or_else(|error| blocked("receive on [::1]", error));
}

const PRELUDE: &str = r#"
import koven.net.*

fun done(): Unit {}

fun family(ip: IpAddr): String = when (ip) {
    is IpAddr.V4 -> "v4"
    is IpAddr.V6 -> "v6"
    is IpAddr.V6Scoped -> "v6-scoped"
}

fun kindName(error: NetError): String = when (error.kind) {
    NetErrorKind.InvalidInput -> "invalid"
    else -> "unexpected"
}

fun report(r: Result<Unit, NetError>): String = when (r) {
    is Ok -> "ok"
    is Err -> kindName(r.error) + " " + r.error.operation
}
"#;

/// 两个 Koven socket bind `LOOPBACK:0` 互发一个报文，打印来源族与地址；再向另一地址族的目标发送。
fn exchange_program(ip: &str, other: &str) -> String {
    format!(
        "{PRELUDE}{}",
        r#"
fun exchange(): Result<Unit, NetError> {
    val a = UdpSocket.bind(SocketAddr(LOOPBACK, 0u))?
    val b = UdpSocket.bind(SocketAddr(LOOPBACK, 0u))?
    val to = b.localAddr()?
    val from = a.localAddr()?
    a.sendTo(arrayOf<UByte>(112u, 105u, 110u, 103u), to)?
    var buffer = Array<UByte>(8, { index -> 0u })
    val d = b.receiveFrom(&buffer)?
    println(family(to.ip) + " " + "${to.ip}")
    println("${d.count} ${d.truncated} ${d.source == from} " + family(d.source.ip) + " ${buffer[0]} ${buffer[3]}")
    val crossed = a.sendTo(arrayOf<UByte>(1u), SocketAddr(OTHER, 9u))
    println(report(crossed))
    a.close()?
    b.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(exchange()))
}
"#
        .replace("LOOPBACK", ip)
        .replace("OTHER", other)
    )
}

#[test]
fn udp_sockets_exchange_datagrams_over_ipv6_loopback_on_both_entries() {
    assert_both_native_entries(
        &exchange_program(KOVEN_LOOPBACK_V4, KOVEN_LOOPBACK_V6),
        b"v4 127.0.0.1\n4 false true v4 112 103\ninvalid UdpSocket.sendTo\nok\n",
    );
    require_host_ipv6_loopback();
    assert_both_native_entries(
        &exchange_program(KOVEN_LOOPBACK_V6, KOVEN_LOOPBACK_V4),
        b"v6 ::1\n4 false true v6 112 103\ninvalid UdpSocket.sendTo\nok\n",
    );
}

/// Koven bind `WILDCARD:0` 并打印端口，随后阻塞接收一个报文，打印长度、来源族与首字节。
fn wildcard_program(wildcard: &str) -> String {
    format!(
        "{PRELUDE}{}",
        r#"
fun serve(): Result<Unit, NetError> {
    val socket = UdpSocket.bind(SocketAddr(WILDCARD, 0u))?
    val addr = socket.localAddr()?
    println("${addr.port}")
    var buffer = Array<UByte>(8, { index -> 0u })
    val d = socket.receiveFrom(&buffer)?
    println("${d.count} " + family(d.source.ip) + " ${buffer[0]}")
    socket.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(serve()))
}
"#
        .replace("WILDCARD", wildcard)
    )
}

fn subdirectory(directory: &TestDirectory, name: &str) -> std::path::PathBuf {
    let path = directory.join(name);
    std::fs::create_dir(&path).unwrap();
    path
}

/// 构建并启动程序，读出端口后调用 `send`，再收集其余输出；子进程 30 秒未结束由 watchdog 杀掉。
fn serve_with(directory: &Path, program: &str, send: impl FnOnce(u16)) -> String {
    let source = directory.join("main.ko");
    std::fs::write(&source, program).unwrap();
    let executable = directory.join("main");
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "{built:?}");
    let mut child = Command::new(&executable)
        .stdout(Stdio::piped())
        .spawn()
        .expect("program must start");
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    let port: u16 = line.trim_end().parse().expect("program prints its port");
    let (finished, cancelled) = std::sync::mpsc::channel::<()>();
    let pid = child.id();
    let watchdog = std::thread::spawn(move || {
        if cancelled.recv_timeout(Duration::from_secs(30)).is_err() {
            // SAFETY: the child has not been reaped yet, so the pid still names it.
            unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
        }
    });
    send(port);
    let mut rest = String::new();
    stdout.read_to_string(&mut rest).unwrap();
    let _ = finished.send(());
    watchdog.join().unwrap();
    let status = child.wait().unwrap();
    assert_eq!(status.code(), Some(0), "{rest}");
    rest
}

#[test]
fn a_v6_only_wildcard_socket_never_receives_ipv4_datagrams() {
    // 正对照：IPv4 通配 socket 收到宿主的 IPv4 报文。
    let directory = TestDirectory::create();
    let output = serve_with(
        &subdirectory(&directory, "v4"),
        &wildcard_program("IpAddr.V4(0u, 0u, 0u, 0u)"),
        |port| {
            let host = HostSocket::bind("127.0.0.1:0").unwrap();
            host.send_to(b"four", ("127.0.0.1", port)).unwrap();
        },
    );
    assert_eq!(output, "4 v4 102\nok\n");
    require_host_ipv6_loopback();
    // 先发 IPv4 再发 IPv6：仅 IPv6 的 socket 收到的第一个报文必须是 IPv6 的 "six"。
    let output = serve_with(
        &subdirectory(&directory, "v6"),
        &wildcard_program("IpAddr.V6(0u, 0u, 0u, 0u, 0u, 0u, 0u, 0u)"),
        |port| {
            let four = HostSocket::bind("127.0.0.1:0").unwrap();
            four.send_to(b"four", ("127.0.0.1", port)).unwrap();
            let six = HostSocket::bind(SocketAddrV6::new(Ipv6Addr::LOCALHOST, 0, 0, 0))
                .unwrap_or_else(|error| blocked("bind [::1]:0", error));
            six.send_to(b"six", SocketAddrV6::new(Ipv6Addr::LOCALHOST, port, 0, 0))
                .unwrap_or_else(|error| blocked("send to [::1]", error));
        },
    );
    assert_eq!(output, "3 v6 115\nok\n");
}
