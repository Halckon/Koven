//! SPEC-1031（NET3）IPv6：`ConnectedUdpSocket` 在 `[::1]` 上连接、收发与不可达报告，区间 `sendTo` 的地址族
//! 不一致仍为 `InvalidInput`（Guide 未启用，候选稿 §A.1、§B.1）。
//!
//! 与 `net_udp_ipv6` 相同的约定：宿主缺 IPv6（无法 bind 或回环收发 `[::1]`）时测试失败，并以
//! `environment blocked:` 开头说明原因。每个测试先用同一程序在 IPv4 上跑正对照，阻塞不掩盖程序错误。
use std::{
    net::{Ipv6Addr, SocketAddrV6, UdpSocket as HostSocket},
    time::Duration,
};

use super::{assert_both_native_entries, assert_both_native_streams_with_child_timeout};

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
    NetErrorKind.ConnectionRefused -> "refused"
    else -> "unexpected"
}

fun report(r: Result<Unit, NetError>): String = when (r) {
    is Ok -> "ok"
    is Err -> kindName(r.error) + " " + r.error.operation
}

fun received(r: Result<Datagram, NetError>): String = when (r) {
    is Ok -> "received"
    is Err -> kindName(r.error) + " " + r.error.operation
}
"#;

/// 对端 bind `LOOPBACK:0`，客户端 connect 到它，区间发送并收回复；再从对端向另一地址族区间发送。
fn exchange_program(ip: &str, other: &str) -> String {
    format!(
        "{PRELUDE}{}",
        r#"
fun exchange(): Result<Unit, NetError> {
    val server = UdpSocket.bind(SocketAddr(LOOPBACK, 0u))?
    val at = server.localAddr()?
    val client = ConnectedUdpSocket.connect(at)?
    val local = client.localAddr()?
    val peer = client.peerAddr()?
    println(family(local.ip) + " " + "${local.ip}" + " ${peer == at}")
    client.send(arrayOf<UByte>(0u, 112u, 105u, 110u, 103u, 0u), 1, 5)?
    var buffer = Array<UByte>(8, { index -> 0u })
    val d = server.receiveFrom(&buffer)?
    println("${d.count} ${d.source == local} ${buffer[0]} ${buffer[3]}")
    server.sendTo(arrayOf<UByte>(1u, 2u, 3u), 1, 3, d.source)?
    var reply = Array<UByte>(4, { index -> 0u })
    val back = client.receive(&reply)?
    println("${back.count} ${back.source == at} " + family(back.source.ip) + " ${reply[0]} ${reply[1]}")
    println(report(server.sendTo(arrayOf<UByte>(1u, 2u), 0, 1, SocketAddr(OTHER, 9u))))
    client.close()?
    server.close()?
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
fn a_connected_socket_exchanges_datagrams_over_ipv6_loopback_on_both_entries() {
    assert_both_native_entries(
        &exchange_program(KOVEN_LOOPBACK_V4, KOVEN_LOOPBACK_V6),
        b"v4 127.0.0.1 true\n4 true 112 103\n2 true v4 2 3\ninvalid UdpSocket.sendTo\nok\n",
    );
    require_host_ipv6_loopback();
    assert_both_native_entries(
        &exchange_program(KOVEN_LOOPBACK_V6, KOVEN_LOOPBACK_V4),
        b"v6 ::1 true\n4 true 112 103\n2 true v6 2 3\ninvalid UdpSocket.sendTo\nok\n",
    );
}

/// 对端端口已关闭：send 成功，随后 receive 报 ConnectionRefused。
fn refused_program(ip: &str) -> String {
    format!(
        "{PRELUDE}{}",
        r#"
fun refused(): Result<Unit, NetError> {
    val gone = UdpSocket.bind(SocketAddr(LOOPBACK, 0u))?
    val goneAddr = gone.localAddr()?
    gone.close()?
    val client = ConnectedUdpSocket.connect(goneAddr)?
    client.send(arrayOf<UByte>(1u, 2u, 3u))?
    var buffer = Array<UByte>(4, { index -> 99u })
    println(received(client.receive(&buffer)) + " ${buffer[0]}")
    client.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(refused()))
}
"#
        .replace("LOOPBACK", ip)
    )
}

#[test]
fn a_refused_ipv6_peer_surfaces_connection_refused_on_both_entries() {
    let timeout = Some(Duration::from_secs(20));
    assert_both_native_streams_with_child_timeout(
        &refused_program(KOVEN_LOOPBACK_V4),
        b"refused ConnectedUdpSocket.receive 99\nok\n",
        b"",
        timeout,
    );
    require_host_ipv6_loopback();
    assert_both_native_streams_with_child_timeout(
        &refused_program(KOVEN_LOOPBACK_V6),
        b"refused ConnectedUdpSocket.receive 99\nok\n",
        b"",
        timeout,
    );
}
