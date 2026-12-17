//! SPEC-1033（NET3）：真实链路本地 IPv6 地址上的带 scope 端点（UDP、已连接 UDP 与 TCP）。
//!
//! 预检用 `getifaddrs` 找一个已配置的链路本地单播地址（`fe80::/10` 且 `sin6_scope_id` 非零；macOS 的
//! `lo0` 默认有 `fe80::1%lo0`，Linux 的 `lo` 没有，需 `eth0` 等接口上的地址），再用宿主 socket 在其上
//! 自发自收一个报文。找不到或收发失败时测试失败，并以 `environment blocked:` 开头说明原因：这是环境阻塞，
//! 不是通过，不跳过，也不降级。宿主层门禁之外的失败都是程序错误。
//!
//! Linux CI 的作业容器接在 runner 自建的仅 IPv4 网络上，Docker 会关掉其 `eth0` 的 IPv6，因此本测试按
//! CI-only 约定 `#[ignore]`，由 CI 显式运行：macOS 在 Targeted Tests 里单独一步，Linux 在
//! `test-net-scope` 作业里用同一工具链镜像、共用 runner 本机网络运行。
use std::{
    net::{Ipv6Addr, SocketAddrV6, UdpSocket as HostSocket},
    time::Duration,
};

use super::assert_both_native_entries;

fn blocked(what: &str, error: impl std::fmt::Display) -> ! {
    panic!("environment blocked: {what}: {error}")
}

/// 第一个已配置的链路本地单播地址及其接口编号（按 `getifaddrs` 顺序）。
fn link_local() -> Option<(Ipv6Addr, u32)> {
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: getifaddrs writes a freshly allocated list head into `list` on success.
    if unsafe { libc::getifaddrs(&raw mut list) } != 0 {
        return None;
    }
    let mut found = None;
    let mut cursor = list;
    while !cursor.is_null() {
        // SAFETY: cursor walks the list getifaddrs returned; each node and its ifa_addr stay valid
        // until freeifaddrs below.
        let node = unsafe { &*cursor };
        // SAFETY: a non-null ifa_addr points to a sockaddr whose header is readable.
        let family = (!node.ifa_addr.is_null()).then(|| unsafe { (*node.ifa_addr).sa_family });
        if family.map(i32::from) == Some(libc::AF_INET6) {
            // SAFETY: the family is AF_INET6, so ifa_addr points to a sockaddr_in6.
            let six = unsafe { &*node.ifa_addr.cast::<libc::sockaddr_in6>() };
            let ip = Ipv6Addr::from(six.sin6_addr.s6_addr);
            if ip.segments()[0] & 0xffc0 == 0xfe80 && six.sin6_scope_id != 0 {
                found = Some((ip, six.sin6_scope_id));
                break;
            }
        }
        cursor = node.ifa_next;
    }
    // SAFETY: list came from a successful getifaddrs and is freed exactly once.
    unsafe { libc::freeifaddrs(list) };
    found
}

/// 宿主层门禁：找到链路本地地址，并能在其上 bind 与自发自收。失败即环境阻塞。
fn require_host_link_local() -> (Ipv6Addr, u32) {
    let Some((ip, scope)) = link_local() else {
        blocked(
            "no configured link-local IPv6 address",
            "getifaddrs found no fe80::/10 address with a scope id",
        );
    };
    let socket = HostSocket::bind(SocketAddrV6::new(ip, 0, 0, scope))
        .unwrap_or_else(|error| blocked(&format!("bind [{ip}%{scope}]:0"), error));
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let target = socket.local_addr().unwrap();
    socket
        .send_to(b"gate", target)
        .unwrap_or_else(|error| blocked(&format!("send to {target}"), error));
    let mut buffer = [0u8; 8];
    socket
        .recv_from(&mut buffer)
        .unwrap_or_else(|error| blocked(&format!("receive on {target}"), error));
    (ip, scope)
}

const PROGRAM: &str = r#"
import koven.net.*

fun done(): Unit {}

fun family(ip: IpAddr): String = when (ip) {
    is IpAddr.V4 -> "v4"
    is IpAddr.V6 -> "v6"
    is IpAddr.V6Scoped -> "v6-scoped"
}

fun report(r: Result<Unit, NetError>): String = when (r) {
    is Ok -> "ok"
    is Err -> "${r.error}"
}

fun datagrams(): Result<Unit, NetError> {
    val a = UdpSocket.bind(SocketAddr(LINK, 0u))?
    val b = UdpSocket.bind(SocketAddr(LINK, 0u))?
    val to = b.localAddr()?
    val from = a.localAddr()?
    a.sendTo(arrayOf<UByte>(1u, 2u), to)?
    var buffer = Array<UByte>(4, { index -> 0u })
    val d = b.receiveFrom(&buffer)?
    println(family(to.ip) + " " + "${to.ip}" + " ${to.ip == LINK} ${d.source == from} ${d.count} ${buffer[1]}")
    val c = ConnectedUdpSocket.connect(to)?
    val cl = c.localAddr()?
    val cp = c.peerAddr()?
    c.send(arrayOf<UByte>(3u))?
    val e = b.receiveFrom(&buffer)?
    b.sendTo(arrayOf<UByte>(4u, 4u, 4u), cl)?
    val f = c.receive(&buffer)?
    println(family(cl.ip) + " ${cp == to} ${e.source == cl} ${f.source == to} ${f.count}")
    c.close()?
    a.close()?
    b.close()?
    return Ok(done())
}

fun stream(): Result<Unit, NetError> {
    val listener = TcpListener.bind(SocketAddr(LINK, 0u))?
    val at = listener.localAddr()?
    val client = TcpStream.connect(at)?
    val server = listener.accept()?
    val peer = client.peerAddr()?
    val local = client.localAddr()?
    val remote = server.peerAddr()?
    client.writeAll(arrayOf<UByte>(9u))?
    var buffer = Array<UByte>(2, { index -> 0u })
    val n = server.read(&buffer)?
    println(family(at.ip) + " ${peer == at} ${remote == local} ${n} ${buffer[0]}")
    server.close()?
    client.close()?
    listener.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(datagrams()))
    println(report(stream()))
}
"#;

#[test]
#[ignore = "CI-only real link-local address; explicit SPEC-1033 steps on macOS and the Linux runner-network job"]
fn scoped_link_local_endpoints_work_end_to_end_on_both_entries() {
    // 本端、对端与来源地址都是 V6Scoped，scope 为接口编号，与绑定时给出的地址相等；Display 为
    // `<RFC 5952>%<编号>`（与 Rust 的 Ipv6Addr 文本一致）。
    let (ip, scope) = require_host_link_local();
    let segments = ip.segments();
    let link = format!(
        "IpAddr.V6Scoped({}u, {}u, {}u, {}u, {}u, {}u, {}u, {}u, {scope}u)",
        segments[0],
        segments[1],
        segments[2],
        segments[3],
        segments[4],
        segments[5],
        segments[6],
        segments[7]
    );
    assert_both_native_entries(
        &PROGRAM.replace("LINK", &link),
        format!(
            "v6-scoped {ip}%{scope} true true 2 2\nv6-scoped true true true 3\nok\n\
             v6-scoped true true 1 9\nok\n"
        )
        .as_bytes(),
    );
}
