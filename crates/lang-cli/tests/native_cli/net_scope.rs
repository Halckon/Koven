//! SPEC-1033（NET3）：带 scope 的 IPv6 地址 `IpAddr.V6Scoped` 的值语义与输入检查。
//!
//! 本文件的程序都不需要宿主 IPv6：Display、相等与 `when` 读 scope 不做系统调用；六个入口的 scope 检查
//! 在标准库内拒绝，不调用宿主（「不调用宿主」由 `net_scope_faults` 的垫片日志确定性证明，这里只看
//! 结果）。宿主往返在 `net_scope_faults`（垫片）与 `net_scope_ipv6`（真实链路本地地址）。
use super::assert_both_native_entries;

#[test]
fn scoped_addresses_display_compare_and_expose_the_scope_on_both_entries() {
    // Display：`<RFC 5952 文本>%<十进制 scope>`，SocketAddr 为 `[…%scope]:port`，不用 %25 转义；scope 为
    // 宿主原样数字，最大 4294967295。相等：V6 与 V6Scoped 不同，scope 不同也不同。
    assert_both_native_entries(
        r#"
import koven.net.*

fun scoped(s0: UShort, s7: UShort, scope: UInt): IpAddr = IpAddr.V6Scoped(s0, 0u, 0u, 0u, 0u, 0u, 0u, s7, scope)

fun scopeOf(ip: IpAddr): String = when (ip) {
    is IpAddr.V6Scoped -> "${ip.scope}"
    else -> "none"
}

fun main(): Unit {
    println("${scoped(0xfe80u, 1u, 2u)}")
    println("${SocketAddr(scoped(0xfe80u, 1u, 2u), 80u)}")
    println("${scoped(0xfe80u, 0u, 4294967295u)}")
    println("${IpAddr.V6Scoped(0xfe80u, 0u, 0u, 0u, 0x1234u, 0x5678u, 0x9abcu, 0xdef0u, 17u)}")
    println("${SocketAddr(scoped(0u, 1u, 7u), 9u)}")
    println(scopeOf(scoped(0xfe80u, 1u, 3u)) + " " + scopeOf(IpAddr.V6(0xfe80u, 0u, 0u, 0u, 0u, 0u, 0u, 1u)) + " " + scopeOf(IpAddr.V4(1u, 2u, 3u, 4u)))
    val plain = IpAddr.V6(0xfe80u, 0u, 0u, 0u, 0u, 0u, 0u, 1u)
    println("${plain == scoped(0xfe80u, 1u, 1u)} ${scoped(0xfe80u, 1u, 1u) == scoped(0xfe80u, 1u, 2u)} ${scoped(0xfe80u, 1u, 1u) == scoped(0xfe80u, 1u, 1u)}")
    println("${SocketAddr(scoped(0xfe80u, 1u, 1u), 80u) == SocketAddr(scoped(0xfe80u, 1u, 1u), 80u)} ${SocketAddr(scoped(0xfe80u, 1u, 1u), 80u) == SocketAddr(plain, 80u)}")
    val error = NetError(NetErrorKind.AddressNotAvailable, "UdpSocket.bind", SocketAddr(scoped(0xfe80u, 1u, 9u), 0u), "address not available")
    println("${error}")
}
"#,
        b"fe80::1%2\n[fe80::1%2]:80\nfe80::%4294967295\nfe80::1234:5678:9abc:def0%17\n[::1%7]:9\n\
3 none none\nfalse false true\ntrue false\nUdpSocket.bind [fe80::1%9]:0: address not available\n",
    );
}

/// 所有入口共用的前奏：`report` 打印 Ok 或 `kind operation endpoint: description`。
const PRELUDE: &str = r#"
import koven.net.*

fun done(): Unit {}

fun scoped(s0: UShort, s7: UShort, scope: UInt): IpAddr = IpAddr.V6Scoped(s0, 0u, 0u, 0u, 0u, 0u, 0u, s7, scope)

fun plain(s0: UShort, s7: UShort): IpAddr = IpAddr.V6(s0, 0u, 0u, 0u, 0u, 0u, 0u, s7)

fun kindName(error: NetError): String = when (error.kind) {
    NetErrorKind.InvalidInput -> "invalid"
    else -> "unexpected"
}

fun report(r: Result<Unit, NetError>): String = when (r) {
    is Ok -> "ok"
    is Err -> kindName(r.error) + " " + "${r.error}"
}

fun listen(addr: SocketAddr): Result<Unit, NetError> {
    val listener = TcpListener.bind(addr)?
    listener.close()?
    return Ok(done())
}

fun dial(addr: SocketAddr): Result<Unit, NetError> {
    val stream = TcpStream.connect(addr)?
    stream.close()?
    return Ok(done())
}

fun open(addr: SocketAddr): Result<Unit, NetError> {
    val socket = UdpSocket.bind(addr)?
    socket.close()?
    return Ok(done())
}

fun attach(addr: SocketAddr): Result<Unit, NetError> {
    val socket = ConnectedUdpSocket.connect(addr)?
    socket.close()?
    return Ok(done())
}

fun send(addr: SocketAddr): Result<Unit, NetError> {
    val socket = UdpSocket.bind(SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u))?
    val whole = socket.sendTo(Array<UByte>(2, { index -> 1u }), addr)
    val ranged = socket.sendTo(Array<UByte>(2, { index -> 1u }), 0, 1, addr)
    println("  sendTo " + report(whole))
    println("  sendTo range " + report(ranged))
    socket.close()?
    return Ok(done())
}

fun all(addr: SocketAddr): Unit {
    println("  bind tcp " + report(listen(addr)))
    println("  connect tcp " + report(dial(addr)))
    println("  bind udp " + report(open(addr)))
    println("  connect udp " + report(attach(addr)))
    println("  send " + report(send(addr)))
}
"#;

#[test]
fn every_entry_rejects_a_misplaced_or_missing_scope_as_invalid_input_on_both_entries() {
    // SPEC-1033 决定 9：scope 为 0、非链路本地地址带 scope、链路本地地址不带 scope，六个入口
    // （TcpListener.bind、TcpStream.connect、UdpSocket.bind、ConnectedUdpSocket.connect、两种 sendTo）
    // 都返回 InvalidInput，endpoint 为输入地址，描述说明原因。fe80::/10 的边界：febf:: 属于链路本地，
    // fec0:: 不属于。端口 0 的检查先于 scope（ConnectedUdpSocket.connect、sendTo 用端口 9）。
    let main = r#"
fun main(): Unit {
    println("zero")
    all(SocketAddr(scoped(0xfe80u, 1u, 0u), 9u))
    println("loopback")
    all(SocketAddr(scoped(0u, 1u, 1u), 9u))
    println("documentation")
    all(SocketAddr(scoped(0x2001u, 1u, 3u), 9u))
    println("site-local")
    all(SocketAddr(scoped(0xfec0u, 1u, 3u), 9u))
    println("unscoped")
    all(SocketAddr(plain(0xfe80u, 1u), 9u))
    println("unscoped upper")
    all(SocketAddr(plain(0xfebfu, 1u), 9u))
    println("port")
    println("  connect udp " + report(attach(SocketAddr(scoped(0u, 1u, 1u), 0u))))
}
"#;
    let mut expected = String::new();
    for (label, text, reason) in [
        ("zero", "[fe80::1%0]:9", "scope is 0"),
        ("loopback", "[::1%1]:9", "scope on a non-link-local address"),
        (
            "documentation",
            "[2001::1%3]:9",
            "scope on a non-link-local address",
        ),
        (
            "site-local",
            "[fec0::1%3]:9",
            "scope on a non-link-local address",
        ),
        (
            "unscoped",
            "[fe80::1]:9",
            "link-local address requires a scope",
        ),
        (
            "unscoped upper",
            "[febf::1]:9",
            "link-local address requires a scope",
        ),
    ] {
        expected.push_str(&format!("{label}\n"));
        for (line, operation) in [
            ("bind tcp", "TcpListener.bind"),
            ("connect tcp", "TcpStream.connect"),
            ("bind udp", "UdpSocket.bind"),
            ("connect udp", "ConnectedUdpSocket.connect"),
        ] {
            expected.push_str(&format!("  {line} invalid {operation} {text}: {reason}\n"));
        }
        expected.push_str(&format!(
            "  sendTo invalid UdpSocket.sendTo {text}: {reason}\n  sendTo range invalid UdpSocket.sendTo {text}: {reason}\n  send ok\n"
        ));
    }
    expected.push_str(
        "port\n  connect udp invalid ConnectedUdpSocket.connect [::1%1]:0: peer port is 0\n",
    );
    assert_both_native_entries(&format!("{PRELUDE}{main}"), expected.as_bytes());
}

#[test]
fn scoped_addresses_hash_as_distinct_map_keys_on_both_entries() {
    // 相等与哈希一致：同地址不同 scope、带与不带 scope 是三个不同的键，同值覆盖原键。
    assert_both_native_entries(
        r#"
import koven.net.*

fun main(): Unit {
    var m = mutableMapOf<IpAddr, Int>()
    m[IpAddr.V6Scoped(0xfe80u, 0u, 0u, 0u, 0u, 0u, 0u, 1u, 1u)] = 1
    m[IpAddr.V6Scoped(0xfe80u, 0u, 0u, 0u, 0u, 0u, 0u, 1u, 2u)] = 2
    m[IpAddr.V6(0xfe80u, 0u, 0u, 0u, 0u, 0u, 0u, 1u)] = 3
    m[IpAddr.V6Scoped(0xfe80u, 0u, 0u, 0u, 0u, 0u, 0u, 1u, 1u)] = 4
    println("${m.size}")
}
"#,
        b"3\n",
    );
}
