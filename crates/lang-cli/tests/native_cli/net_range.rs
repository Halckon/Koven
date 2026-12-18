//! SPEC-1031（NET3）B 部分：`TcpStream.write`／`writeAll`／`read` 与 `UdpSocket.sendTo` 的半开区间
//! `[start, end)` 重载在真实回环上的行为（Guide v0.94，SPEC-1031）。
//!
//! 每个程序在同一进程里建立 TCP 连接（监听、connect、accept）或两个 UDP socket，不靠宿主对端。数组用
//! 哨兵值 99 预填，核对区间外元素不变；越界的三种形状（`start < 0`、`start > end`、`end > size`）都必须
//! 在标准库返回 `InvalidInput`「invalid byte range」。「不调用宿主」由 Linux 受控故障测试的垫片日志
//! 直接核对（`net_udp_connected_faults`）。
use super::assert_both_native_entries;

const PRELUDE: &str = r#"
import koven.net.*

fun done(): Unit {}

fun loopback(): SocketAddr = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u)

fun sentinel(size: Int): Array<UByte> = Array<UByte>(size, { index -> 99u })

fun counting(size: Int): Array<UByte> = Array<UByte>(size, { index -> (index + 1).toUByte() })

fun kindName(error: NetError): String = when (error.kind) {
    NetErrorKind.InvalidInput -> "invalid"
    NetErrorKind.Other -> "other"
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

fun bytes(buffer: Array<UByte>): String {
    var text = ""
    var index = 0
    while (index < buffer.size) {
        text = text + " " + "${buffer[index]}"
        index = index + 1
    }
    return text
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
fn tcp_range_bounds_are_rejected_and_empty_ranges_return_without_io_on_both_entries() {
    // 三种越界形状 × write／writeAll／read 都是 InvalidInput，数组不变；空区间（含 size 处的空区间）
    // write 为 Ok(0)、writeAll 为 Ok、read 为 Ok(0)。之后连接照常：区间写的字节逐个到达。
    assert_both_native_entries(
        &format!(
            "{PRELUDE}{}",
            r#"
fun bounds(): Result<Unit, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    val client = TcpStream.connect(addr)?
    val server = listener.accept()?
    val data = counting(4)
    var buffer = sentinel(4)
    println(counted(client.write(data, -1, 2)))
    println(counted(client.write(data, 3, 2)))
    println(counted(client.write(data, 0, 5)))
    println(report(client.writeAll(data, -1, 2)))
    println(report(client.writeAll(data, 3, 2)))
    println(report(client.writeAll(data, 2, 5)))
    println(counted(server.read(&buffer, -1, 2)))
    println(counted(server.read(&buffer, 3, 2)))
    println(counted(server.read(&buffer, 1, 5)))
    println("kept" + bytes(buffer))
    println(counted(client.write(data, 2, 2)))
    println(counted(client.write(data, 4, 4)))
    println(report(client.writeAll(data, 0, 0)))
    println(counted(server.read(&buffer, 4, 4)))
    println(counted(server.read(&buffer, 0, 0)))
    client.writeAll(data, 1, 3)?
    var got = 0
    while (got < 2) {
        val n = server.read(&buffer, got, 2)?
        if (n == 0) { got = 2 }
        got = got + n
    }
    println("arrived" + bytes(buffer))
    client.close()?
    server.close()?
    listener.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(bounds()))
}
"#
        ),
        b"invalid TcpStream.write invalid byte range\n\
invalid TcpStream.write invalid byte range\n\
invalid TcpStream.write invalid byte range\n\
invalid TcpStream.writeAll invalid byte range\n\
invalid TcpStream.writeAll invalid byte range\n\
invalid TcpStream.writeAll invalid byte range\n\
invalid TcpStream.read invalid byte range\n\
invalid TcpStream.read invalid byte range\n\
invalid TcpStream.read invalid byte range\n\
kept 99 99 99 99\n\
ok 0\n\
ok 0\n\
ok\n\
ok 0\n\
ok 0\n\
arrived 2 3 99 99\n\
ok\n",
    );
}

#[test]
fn tcp_range_write_sends_only_the_range_and_range_read_fills_only_its_window_on_both_entries() {
    // write(bytes, 2, 5) 返回 1..=3 且从 start 算起；writeAll(bytes, 5, 9) 发送其余；服务端用区间读把
    // 7 字节写进 10 元素数组的 [2, 9)，凑满一帧；[0, 2) 与 [9, 10) 保持哨兵。
    assert_both_native_entries(
        &format!(
            "{PRELUDE}{}",
            r#"
fun window(): Result<Unit, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    val client = TcpStream.connect(addr)?
    val server = listener.accept()?
    val data = counting(10)
    val first = client.write(data, 2, 5)?
    println("${first >= 1 && first <= 3}")
    client.writeAll(data, 2 + first, 9)?
    var frame = sentinel(10)
    var got = 2
    while (got < 9) {
        val n = server.read(&frame, got, 9)?
        if (n == 0) { got = 9 }
        got = got + n
    }
    println("frame" + bytes(frame))
    client.shutdownWrite()?
    var tail = sentinel(4)
    val eof = server.read(&tail, 1, 3)?
    println("eof ${eof}" + bytes(tail))
    client.close()?
    server.close()?
    listener.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(window()))
}
"#
        ),
        b"true\nframe 99 99 3 4 5 6 7 8 9 99\neof 0 99 99 99 99\nok\n",
    );
}

#[test]
fn udp_send_to_range_sends_the_range_as_one_datagram_on_both_entries() {
    // sendTo(bytes, start, end, addr) 把 bytes[start, end) 作为一个数据报；空区间发零长度数据报；越界在
    // 端口 0 与地址族检查之前返回 InvalidInput，endpoint 为目标；合法区间下族不一致仍为 invalid argument。
    assert_both_native_entries(
        &format!(
            "{PRELUDE}{}",
            r#"
fun ranges(): Result<Unit, NetError> {
    val sender = UdpSocket.bind(loopback())?
    val receiver = UdpSocket.bind(loopback())?
    val to = receiver.localAddr()?
    val from = sender.localAddr()?
    val data = counting(10)
    sender.sendTo(data, 2, 5, to)?
    var buffer = sentinel(6)
    val d = receiver.receiveFrom(&buffer)?
    println("range ${d.count} ${d.truncated} ${d.source == from}" + bytes(buffer))
    sender.sendTo(data, 10, 10, to)?
    val empty = receiver.receiveFrom(&buffer)?
    println("empty ${empty.count} ${empty.truncated}")
    sender.sendTo(data, 0, 10, to)?
    var whole = sentinel(12)
    val all = receiver.receiveFrom(&whole)?
    println("whole ${all.count}" + bytes(whole))
    val below = sender.sendTo(data, -1, 2, to)
    println(report(below) + " / " + endpointOf(below, to))
    val crossed = sender.sendTo(data, 6, 5, to)
    println(report(crossed) + " / " + endpointOf(crossed, to))
    val beyond = sender.sendTo(data, 2, 11, to)
    println(report(beyond) + " / " + endpointOf(beyond, to))
    val zero = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u)
    val both = sender.sendTo(data, 3, 1, zero)
    println(report(both) + " / " + endpointOf(both, zero))
    val portZero = sender.sendTo(data, 1, 3, zero)
    println(report(portZero))
    val v6 = SocketAddr(IpAddr.V6(0u, 0u, 0u, 0u, 0u, 0u, 0u, 1u), 9u)
    val mismatch = sender.sendTo(data, 1, 3, v6)
    println(report(mismatch) + " / " + endpointOf(mismatch, v6))
    sender.sendTo(data, 9, 10, to)?
    val marker = receiver.receiveFrom(&buffer)?
    println("marker ${marker.count}" + bytes(buffer))
    sender.close()?
    receiver.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(ranges()))
}
"#
        ),
        b"range 3 false true 3 4 5 99 99 99\n\
empty 0 false\n\
whole 10 1 2 3 4 5 6 7 8 9 10 99 99\n\
invalid UdpSocket.sendTo invalid byte range / endpoint matches\n\
invalid UdpSocket.sendTo invalid byte range / endpoint matches\n\
invalid UdpSocket.sendTo invalid byte range / endpoint matches\n\
invalid UdpSocket.sendTo invalid byte range / endpoint matches\n\
invalid UdpSocket.sendTo destination port is 0\n\
invalid UdpSocket.sendTo invalid argument / endpoint matches\n\
marker 1 10 4 5 99 99 99\n\
ok\n",
    );
}
