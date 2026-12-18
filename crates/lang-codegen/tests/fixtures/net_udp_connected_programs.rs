//! SPEC-1031：NET3 回环程序文本与期望 stdout（已连接 UDP 与区间读写），供两处共用：
//! `lang-codegen` 的 sanitizer IR 导出（`src/native_sanitizer_tests/conformance/net_udp_connected.rs`）与
//! `lang-cli` 的 macOS `leaks` 检查（`tests/native_cli/net_udp_connected_leaks.rs`）。
//!
//! 程序取自 `lang-cli` 的 `net_udp_connected`／`net_range` 测试中不需要宿主对端、也不依赖 ICMP 不可达
//! 报告的部分：连接与关闭、作用域结束释放、回显矩阵、截断与第三方过滤、TCP 区间读写、UDP 区间发送。
//! 输出不含随机端口；两个入口都适用。

pub(crate) const PRELUDE: &str = r#"import koven.net.*

fun done(): Unit {}

fun loopback(): SocketAddr = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u)

fun sentinel(size: Int): Array<UByte> = Array<UByte>(size, { index -> 99u })

fun counting(size: Int): Array<UByte> = Array<UByte>(size, { index -> (index + 1).toUByte() })

fun kindName(error: NetError): String = when (error.kind) {
    NetErrorKind.InvalidInput -> "invalid"
    else -> "unexpected"
}

fun describe(error: NetError): String = kindName(error) + " " + error.operation + " " + error.description

fun report(r: Result<Unit, NetError>): String = when (r) {
    is Ok -> "ok"
    is Err -> describe(r.error)
}

fun countText(n: Int): String = "ok " + "${n}"

fun counted(r: Result<Int, NetError>): String = when (r) {
    is Ok -> countText(r.success)
    is Err -> describe(r.error)
}

fun received(r: Result<Datagram, NetError>): String = when (r) {
    is Ok -> "received"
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
"#;

pub(crate) const PROGRAMS: [(&str, &str, &[u8]); 6] = [
    (
        "connected_lifecycle",
        LIFECYCLE,
        b"true true true\ninvalid ConnectedUdpSocket.connect peer port is 0\nok\n",
    ),
    ("connected_scope_drop", SCOPE_DROP, b"100\n"),
    (
        "connected_echo",
        ECHO,
        b"whole 3 true 1 2 3 99\nrange 2 5 6 3 99\nempty 0\nreply 2 true 42 42 99\nok\n",
    ),
    (
        "connected_filter",
        FILTER,
        b"cut 4 true true 1 2 3 4\ninvalid ConnectedUdpSocket.receive receive buffer is empty\n\
next 2 false true 42 42 99 99\ninvalid ConnectedUdpSocket.send invalid byte range\nok\n",
    ),
    (
        "tcp_range",
        TCP_RANGE,
        b"invalid TcpStream.write invalid byte range\ninvalid TcpStream.writeAll invalid byte range\n\
invalid TcpStream.read invalid byte range\nok 0 ok ok 0\nframe 99 3 4 5 99\nok\n",
    ),
    (
        "udp_send_to_range",
        SEND_TO_RANGE,
        b"range 3 3 4 5 99\nempty 0\ninvalid UdpSocket.sendTo invalid byte range\nok\n",
    ),
];

const LIFECYCLE: &str = r#"
fun lifecycle(): Result<Unit, NetError> {
    val server = UdpSocket.bind(loopback())?
    val at = server.localAddr()?
    val client = ConnectedUdpSocket.connect(at)?
    val local = client.localAddr()?
    val peer = client.peerAddr()?
    println("${local.ip == IpAddr.V4(127u, 0u, 0u, 1u)} ${local.port.toInt() != 0} ${peer == at}")
    println(report(zero()))
    client.close()?
    server.close()?
    return Ok(done())
}

fun zero(): Result<Unit, NetError> {
    val client = ConnectedUdpSocket.connect(SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u))?
    return Ok(done())
}

fun main(): Unit {
    println(report(lifecycle()))
}
"#;

const SCOPE_DROP: &str = r#"
fun pair(at: SocketAddr): Result<Unit, NetError> {
    val a = ConnectedUdpSocket.connect(at)?
    val b = ConnectedUdpSocket.connect(at)?
    val local = b.localAddr()?
    return Ok(done())
}

fun rounds(): Result<Unit, NetError> {
    val server = UdpSocket.bind(loopback())?
    val at = server.localAddr()?
    var ok = 0
    var round = 0
    while (round < 100) {
        val r = pair(at)
        if (r is Ok) { ok = ok + 1 }
        round = round + 1
    }
    println("${ok}")
    server.close()?
    return Ok(done())
}

fun main(): Unit {
    val r = rounds()
    if (r is Err) { println("failed") }
}
"#;

const ECHO: &str = r#"
fun echo(): Result<Unit, NetError> {
    val server = UdpSocket.bind(loopback())?
    val at = server.localAddr()?
    val client = ConnectedUdpSocket.connect(at)?
    val local = client.localAddr()?
    client.send(counting(3))?
    var buffer = sentinel(4)
    val first = server.receiveFrom(&buffer)?
    println("whole ${first.count} ${first.source == local}" + bytes(buffer))
    client.send(counting(10), 4, 6)?
    val second = server.receiveFrom(&buffer)?
    println("range ${second.count}" + bytes(buffer))
    client.send(Array<UByte>(0, { index -> 0u }))?
    val third = server.receiveFrom(&buffer)?
    println("empty ${third.count}")
    server.sendTo(Array<UByte>(2, { index -> 42u }), first.source)?
    var reply = sentinel(3)
    val back = client.receive(&reply)?
    println("reply ${back.count} ${back.source == at}" + bytes(reply))
    client.close()?
    server.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(echo()))
}
"#;

const FILTER: &str = r#"
fun filter(): Result<Unit, NetError> {
    val server = UdpSocket.bind(loopback())?
    val at = server.localAddr()?
    val client = ConnectedUdpSocket.connect(at)?
    val local = client.localAddr()?
    val third = UdpSocket.bind(loopback())?
    third.sendTo(Array<UByte>(3, { index -> 7u }), local)?
    server.sendTo(counting(5), local)?
    server.sendTo(Array<UByte>(2, { index -> 42u }), local)?
    var small = sentinel(4)
    val cut = client.receive(&small)?
    println("cut ${cut.count} ${cut.truncated} ${cut.source == at}" + bytes(small))
    var none = Array<UByte>(0, { index -> 0u })
    println(received(client.receive(&none)))
    var next = sentinel(4)
    val after = client.receive(&next)?
    println("next ${after.count} ${after.truncated} ${after.source == at}" + bytes(next))
    println(report(client.send(counting(4), 3, 2)))
    client.close()?
    third.close()?
    server.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(filter()))
}
"#;

const TCP_RANGE: &str = r#"
fun window(): Result<Unit, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    val client = TcpStream.connect(addr)?
    val server = listener.accept()?
    val data = counting(6)
    var frame = sentinel(5)
    println(counted(client.write(data, 0, 7)))
    println(report(client.writeAll(data, 4, 3)))
    println(counted(server.read(&frame, -1, 2)))
    println(counted(client.write(data, 6, 6)) + " " + report(client.writeAll(data, 0, 0)) + " " + counted(server.read(&frame, 5, 5)))
    client.writeAll(data, 2, 5)?
    var got = 1
    while (got < 4) {
        val n = server.read(&frame, got, 4)?
        if (n == 0) { got = 4 }
        got = got + n
    }
    println("frame" + bytes(frame))
    client.close()?
    server.close()?
    listener.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(window()))
}
"#;

const SEND_TO_RANGE: &str = r#"
fun ranges(): Result<Unit, NetError> {
    val sender = UdpSocket.bind(loopback())?
    val receiver = UdpSocket.bind(loopback())?
    val to = receiver.localAddr()?
    val data = counting(10)
    sender.sendTo(data, 2, 5, to)?
    var buffer = sentinel(4)
    val d = receiver.receiveFrom(&buffer)?
    println("range ${d.count}" + bytes(buffer))
    sender.sendTo(data, 10, 10, to)?
    val empty = receiver.receiveFrom(&buffer)?
    println("empty ${empty.count}")
    println(report(sender.sendTo(data, 2, 11, to)))
    sender.close()?
    receiver.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(ranges()))
}
"#;
