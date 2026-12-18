//! NET1 `[::1]` 连通：`TcpListener`／`TcpStream` 在 IPv6 回环上握手、收发，`localAddr`／`peerAddr`
//! 为 V6 且与宿主一致（Guide v0.87，SPEC-0971 §5）。
//!
//! 与 `net_ipv6_preflight` 相同的约定：宿主缺 IPv6（无法 bind 或连接 `[::1]`）时测试失败，并以
//! `environment blocked:` 开头说明原因。这是环境阻塞，不是通过，不跳过，也不降级为 IPv4-only。
//! 只有宿主层 `[::1]` 门禁失败才算环境阻塞；宿主门禁通过后 Koven 程序的任何偏差都是普通失败。
//! 每个测试先用同一程序在 IPv4 回环上跑正对照，证明程序文本本身可用，阻塞不掩盖程序错误。
use std::{
    ffi::OsStr,
    io::{ErrorKind, Read, Write},
    net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6, TcpListener, TcpStream},
    process::Command,
    thread,
    time::{Duration, Instant},
};

use super::{TestDirectory, assert_both_native_entries, run};

const IO_TIMEOUT: Duration = Duration::from_secs(5);
const KOVEN_LOOPBACK_V4: &str = "IpAddr.V4(127u, 0u, 0u, 1u)";
const KOVEN_LOOPBACK_V6: &str = "IpAddr.V6(0u, 0u, 0u, 0u, 0u, 0u, 0u, 1u)";

fn blocked(what: &str, error: impl std::fmt::Display) -> ! {
    panic!("environment blocked: {what}: {error}")
}

/// 宿主层门禁：`[::1]:0` 能 bind 且能连接。失败即环境阻塞。
fn require_host_ipv6_loopback() {
    let listener = TcpListener::bind(SocketAddrV6::new(Ipv6Addr::LOCALHOST, 0, 0, 0))
        .unwrap_or_else(|error| blocked("bind [::1]:0", error));
    let target = listener.local_addr().unwrap();
    TcpStream::connect_timeout(&target, IO_TIMEOUT)
        .unwrap_or_else(|error| blocked("connect [::1]", error));
}

const PRELUDE: &str = r#"
import koven.net.*

fun done(): Unit {}

fun family(ip: IpAddr): String = when (ip) {
    is IpAddr.V4 -> "v4"
    is IpAddr.V6 -> "v6"
    is IpAddr.V6Scoped -> "v6-scoped"
}

fun describe(addr: SocketAddr): String = family(addr.ip) + " " + "${addr.ip}"

fun failure(error: NetError): String = "err " + error.operation
"#;

/// Koven 监听器 bind `LOOPBACK:0`，Koven 客户端连接其 `localAddr`，双向收发并打印四个端点。
fn listener_program(ip: &str) -> String {
    format!(
        "{PRELUDE}{}",
        r#"
fun exchange(): Result<Unit, NetError> {
    val listener = TcpListener.bind(SocketAddr(LOOPBACK, 0u))?
    val addr = listener.localAddr()?
    val client = TcpStream.connect(addr)?
    val server = listener.accept()?
    val ping = arrayOf<UByte>(112u, 105u, 110u, 103u)
    client.writeAll(ping)?
    var ok = true
    var total = 0
    while (total < 4) {
        var chunk = Array<UByte>(4, { index -> 0u })
        val n = server.read(&chunk)?
        var at = 0
        while (at < n) {
            if (total + at >= 4 || chunk[at] != ping[total + at]) { ok = false }
            at = at + 1
        }
        total = total + n
        if (n == 0) { total = 4; ok = false }
    }
    server.writeAll(arrayOf<UByte>(111u, 107u))?
    var got = 0
    while (got < 2) {
        var reply = Array<UByte>(2, { index -> 0u })
        val count = client.read(&reply)?
        if (count == 0) { got = 2; ok = false }
        got = got + count
    }
    val clientLocal = client.localAddr()?
    val clientPeer = client.peerAddr()?
    val serverLocal = server.localAddr()?
    val serverPeer = server.peerAddr()?
    println(describe(addr))
    println(describe(clientLocal))
    println(describe(clientPeer))
    println(describe(serverLocal))
    println(describe(serverPeer))
    val ports = clientPeer.port == addr.port && serverLocal.port == addr.port &&
        serverPeer.port == clientLocal.port && clientLocal.port != addr.port
    if (ports) { println("ports match") } else { println("ports mismatch") }
    if (ok) { println("exchanged") } else { println("mismatch") }
    return Ok(done())
}

fun main(): Unit {
    val r = exchange()
    when (r) {
        is Ok -> println("ok")
        is Err -> println(failure(r.error))
    }
}
"#
    )
    .replace("LOOPBACK", ip)
}

fn listener_expected(ip_text: &str) -> Vec<u8> {
    let mut expected = String::new();
    for _ in 0..5 {
        expected.push_str(&format!("{ip_text}\n"));
    }
    expected.push_str("ports match\nexchanged\nok\n");
    expected.into_bytes()
}

#[test]
fn koven_listener_and_stream_exchange_bytes_over_ipv6_loopback_on_both_entries() {
    assert_both_native_entries(
        &listener_program(KOVEN_LOOPBACK_V4),
        &listener_expected("v4 127.0.0.1"),
    );
    require_host_ipv6_loopback();
    assert_both_native_entries(
        &listener_program(KOVEN_LOOPBACK_V6),
        &listener_expected("v6 ::1"),
    );
}

/// Koven 客户端连接宿主监听器 `LOOPBACK:PORT`：写 `ping`、读回 `pong`，打印本端端口与两端地址。
fn client_program(ip: &str, port: u16) -> String {
    format!(
        "{PRELUDE}{}",
        r#"
fun talk(): Result<Unit, NetError> {
    val target = SocketAddr(LOOPBACK, PORTu)
    val stream = TcpStream.connect(target)?
    stream.writeAll(arrayOf<UByte>(112u, 105u, 110u, 103u))?
    val pong = arrayOf<UByte>(112u, 111u, 110u, 103u)
    var ok = true
    var total = 0
    while (total < 4) {
        var chunk = Array<UByte>(4, { index -> 0u })
        val n = stream.read(&chunk)?
        var at = 0
        while (at < n) {
            if (total + at >= 4 || chunk[at] != pong[total + at]) { ok = false }
            at = at + 1
        }
        total = total + n
        if (n == 0) { total = 4; ok = false }
    }
    val local = stream.localAddr()?
    val peer = stream.peerAddr()?
    println("${local.port}")
    println(describe(local))
    println(describe(peer))
    if (peer.port == target.port) { println("peer port match") } else { println("peer port mismatch") }
    if (ok) { println("exchanged") } else { println("mismatch") }
    return Ok(done())
}

fun main(): Unit {
    val r = talk()
    when (r) {
        is Ok -> println("ok")
        is Err -> println(failure(r.error))
    }
}
"#
    )
    .replace("LOOPBACK", ip)
    .replace("PORT", &port.to_string())
}

/// 宿主监听 `host`，在线程里接受一条连接、核对 `ping` 并回写 `pong`；Koven 客户端以 `koven_ip`
/// 连接。核对程序输出、宿主看到的对端地址与程序自报的本端端口一致。
fn exchange_with_host_listener(host: SocketAddr, koven_ip: &str, ip_text: &str) {
    let listener = TcpListener::bind(host).unwrap_or_else(|error| {
        if host.is_ipv6() {
            blocked("bind [::1]:0", error)
        } else {
            panic!("host IPv4 loopback must be available: {error}")
        }
    });
    let port = listener.local_addr().unwrap().port();
    // 非阻塞 accept 加期限：程序未能连接时宿主线程按期限失败，而不是永久阻塞。
    listener.set_nonblocking(true).unwrap();
    let peer = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(30);
        let (mut stream, peer) = loop {
            match listener.accept() {
                Ok(accepted) => break accepted,
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    assert!(Instant::now() < deadline, "program never connected");
                    thread::sleep(Duration::from_millis(10));
                }
                Err(error) => panic!("host accept failed: {error}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
        let mut request = [0u8; 4];
        stream.read_exact(&mut request).expect("read ping");
        assert_eq!(&request, b"ping");
        stream.write_all(b"pong").expect("write pong");
        let mut rest = Vec::new();
        stream.read_to_end(&mut rest).expect("read to EOF");
        assert!(rest.is_empty(), "unexpected trailing bytes: {rest:?}");
        peer
    });
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    std::fs::write(&source, client_program(koven_ip, port)).unwrap();
    let executable = directory.join("main");
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "{built:?}");
    let output = Command::new(&executable)
        .output()
        .expect("program must start");
    let accepted = peer.join();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let accepted = accepted.unwrap_or_else(|_| panic!("host peer thread failed: {output:?}"));
    let stdout = String::from_utf8(output.stdout.clone()).unwrap();
    let mut lines = stdout.lines();
    let local_port = lines
        .next()
        .and_then(|line| line.parse::<u16>().ok())
        .unwrap_or_else(|| panic!("program must report its local port: {output:?}"));
    assert_eq!(
        lines.collect::<Vec<_>>(),
        [ip_text, ip_text, "peer port match", "exchanged", "ok"],
        "{output:?}"
    );
    assert_eq!(accepted.ip(), host.ip(), "host must see the loopback peer");
    assert_eq!(
        accepted.port(),
        local_port,
        "program localAddr must match the host's view of its peer"
    );
}

#[test]
fn stream_connects_to_a_host_ipv6_listener_and_reports_v6_endpoints() {
    exchange_with_host_listener(
        SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0)),
        KOVEN_LOOPBACK_V4,
        "v4 127.0.0.1",
    );
    exchange_with_host_listener(
        SocketAddr::V6(SocketAddrV6::new(Ipv6Addr::LOCALHOST, 0, 0, 0)),
        KOVEN_LOOPBACK_V6,
        "v6 ::1",
    );
}
