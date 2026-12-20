//! SPEC-1034：NET3 公开超时重载（`timeout: koven.time.Duration`）的回环程序文本与期望 stdout，供三处共用：
//! `lang-cli` 的端到端测试（`tests/native_cli/net_timeout.rs`，单文件与项目两个入口）、macOS `leaks`
//! 检查（`tests/native_cli/net_timeout_leaks.rs`）与 `lang-codegen` 的 sanitizer IR 导出
//! （`src/native_sanitizer_tests/conformance/net_timeout.rs`）。
//!
//! 程序不需要宿主对端，输出不含随机端口。「不早返回」由程序自己用 `koven.time.markNow` 计时（与运行时
//! 截止时间同为 `CLOCK_MONOTONIC`）；`operation` 同无时限接口。connect 超时需要测试进程持有的
//! backlog 填满的监听器，不在本程序集（见 `native_cli::net_timeout`）。SPEC-1044 追加区间读写与 UDP 发送
//! 的超时程序（`timeout_range`、`timeout_udp_send`），SPEC-1045 追加带时限解析（`timeout_resolve`）。

pub(crate) const PRELUDE: &str = r#"import koven.net.*
import koven.time.*

fun done(): Unit {}

fun loopback(): SocketAddr = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u)

fun filled(size: Int): Array<UByte> = Array<UByte>(size, { index -> 255u })

fun kindName(error: NetError): String = when (error.kind) {
    NetErrorKind.TimedOut -> "TimedOut"
    else -> "other"
}

fun describe(error: NetError): String = kindName(error) + " " + error.operation + ": " + error.description

fun untouched(buffer: Array<UByte>): Boolean {
    var same = true
    var index = 0
    while (index < buffer.size) {
        if (buffer[index] != 255u) { same = false }
        index = index + 1
    }
    return same
}
"#;

pub(crate) const PROGRAMS: [(&str, &str, &[u8]); 10] = [
    ("timeout_accept", ACCEPT, b"TimedOut TcpListener.accept: timed out\nnot early\nlater connection accepted\nok\n"),
    ("timeout_read", READ, b"TimedOut TcpStream.read: timed out\nnot early\nbuffer unchanged\nlater data in order\nok\n"),
    ("timeout_write_prefix", WRITE_PREFIX, b"write progressed partially\npeer got exactly the written prefix\n\
TimedOut TcpStream.writeAll: timed out\nnot early\npeer got a prefix\nok\n"),
    ("timeout_non_positive", NON_POSITIVE, b"TimedOut TcpStream.connect: timed out\nno connection was attempted\n\
TimedOut TcpListener.accept: timed out\nTimedOut TcpStream.read: timed out\nbuffer unchanged\n\
TimedOut TcpStream.write: timed out\nTimedOut TcpStream.writeAll: timed out\nnothing was sent\n\
queued data intact\nempty 0 0\nok\n"),
    ("timeout_receive_from", RECEIVE_FROM, b"TimedOut UdpSocket.receiveFrom: timed out\nnot early\nbuffer unchanged\n\
TimedOut UdpSocket.receiveFrom: timed out\nbuffer unchanged\nlater datagram received\n\
receive buffer is empty\nok\n"),
    ("timeout_connected_receive", CONNECTED_RECEIVE, b"TimedOut ConnectedUdpSocket.receive: timed out\nnot early\nbuffer unchanged\n\
TimedOut ConnectedUdpSocket.receive: timed out\nbuffer unchanged\n\
TimedOut ConnectedUdpSocket.receive: timed out\nbuffer unchanged\nlater datagram from the peer received\n\
receive buffer is empty\nok\n"),
    ("timeout_range", RANGE, b"TimedOut TcpStream.read: timed out\nnot early\nbuffer unchanged\n\
InvalidInput TcpStream.read: invalid byte range\nInvalidInput TcpStream.write: invalid byte range\n\
InvalidInput TcpStream.writeAll: invalid byte range\nempty 0 0\n\
TimedOut TcpStream.read: timed out\nbuffer unchanged\nTimedOut TcpStream.write: timed out\n\
TimedOut TcpStream.writeAll: timed out\nnothing was sent\n\
range data in order\noutside untouched\n\
TimedOut TcpStream.writeAll: timed out\nnot early\npeer got a prefix of the range\nok\n"),
    ("timeout_udp_send", UDP_SEND, b"sendTo whole datagram\nsendTo range datagram\nempty datagrams 0 0\n\
TimedOut UdpSocket.sendTo: timed out\nTimedOut UdpSocket.sendTo: timed out\nTimedOut UdpSocket.sendTo: timed out\n\
TimedOut UdpSocket.sendTo: timed out\nsame display\nnothing was sent\n\
InvalidInput UdpSocket.sendTo 127.0.0.1:0: destination port is 0\n\
InvalidInput UdpSocket.sendTo 127.0.0.1:0: destination port is 0\n\
InvalidInput UdpSocket.sendTo [fe80::1]:9: link-local address requires a scope\n\
InvalidInput UdpSocket.sendTo [::1]:9: invalid argument\n\
InvalidInput UdpSocket.sendTo [::1]:9: invalid argument\n\
InvalidInput UdpSocket.sendTo: invalid byte range\nInvalidInput UdpSocket.sendTo: invalid byte range\n\
same display\nsame display\nsame display\n\
send whole datagram\nsend range datagram\nempty datagrams 0 0\n\
TimedOut ConnectedUdpSocket.send: timed out\nTimedOut ConnectedUdpSocket.send: timed out\n\
TimedOut ConnectedUdpSocket.send: timed out\nTimedOut ConnectedUdpSocket.send: timed out\n\
nothing was sent\n\
InvalidInput ConnectedUdpSocket.send: invalid byte range\nInvalidInput ConnectedUdpSocket.send: invalid byte range\n\
same display\nok\n"),
    ("timeout_connect_host", CONNECT_HOST, b"connected through the host name\n\
TimedOut TcpStream.connectHost: timed out\nTimedOut TcpStream.connectHost: timed out\nno connection was attempted\n\
InvalidInput TcpStream.connectHost: host name is empty\nInvalidInput TcpStream.connectHost: host name starts with a bracket\nok\n"),
    ("timeout_resolve", RESOLVE, b"same addresses as the untimed resolve\n\
TimedOut SocketAddr.resolve: timed out\nTimedOut SocketAddr.resolve: timed out\n\
InvalidInput SocketAddr.resolve: host name is empty\nInvalidInput SocketAddr.resolve: host name starts with a bracket\n\
connected through the timed resolution\nok\n"),
];

/// accept 超时不取走连接，监听器照常可用：之后的连接由下一次 accept 取得。
const ACCEPT: &str = r#"
fun acceptTimeout(): Result<Unit, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    val mark = markNow()
    val first = listener.accept(80.milliseconds)
    val waited = mark.elapsedNow().inWholeMilliseconds
    if (first is Err) { println(describe(first.error)) } else { println("unexpected connection") }
    if (waited >= 80L) { println("not early") } else { println("early") }
    val client = TcpStream.connect(addr)?
    val server = listener.accept(5.seconds)?
    println("later connection accepted")
    server.close()?
    client.close()?
    return listener.close()
}

fun main(): Unit {
    val r = acceptTimeout()
    if (r is Ok) { println("ok") } else { println("err") }
}
"#;

/// read 超时后数组不变；connect／write／writeAll 带时限照常完成，读取方按序收到 1..=5。
const READ: &str = r#"
fun readTimeout(): Result<Unit, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    val client = TcpStream.connect(addr, 5.seconds)?
    val server = listener.accept()?
    var buffer = filled(8)
    val mark = markNow()
    val first = server.read(&buffer, 60.milliseconds)
    val waited = mark.elapsedNow().inWholeMilliseconds
    if (first is Err) { println(describe(first.error)) } else { println("unexpected data") }
    if (waited >= 60L) { println("not early") } else { println("early") }
    if (untouched(buffer)) { println("buffer unchanged") } else { println("buffer changed") }
    val sent = client.write(arrayOf<UByte>(1u, 2u, 3u), 5.seconds)?
    client.writeAll(arrayOf<UByte>(4u, 5u), 5.seconds)?
    var total = 0
    var ordered = sent == 3
    while (total < 5) {
        var chunk = filled(8)
        val n = server.read(&chunk, 5.seconds)?
        var at = 0
        while (at < n) {
            if (chunk[at].toInt() != total + at + 1) { ordered = false }
            at = at + 1
        }
        if (n == 0) { total = 5; ordered = false }
        total = total + n
    }
    if (ordered) { println("later data in order") } else { println("data mismatch") }
    return Ok(done())
}

fun main(): Unit {
    val r = readTimeout()
    if (r is Ok) { println("ok") } else { println("err") }
}
"#;

/// 32 MiB 远大于两宿主回环的发送与接收缓冲区之和：对端不读时 write 只能部分进度、对端恰好收到这 n
/// 字节；writeAll 一定写不完而超时，对端收到的是前缀。drain 以带时限的读读尽已收到的字节（读超时即
/// 读尽），核对它们是 pattern 的前缀。
const WRITE_PREFIX: &str = r#"
fun pattern(): Array<UByte> = Array<UByte>(33554432, { index -> (index % 251).toUByte() })

fun drain(stream: TcpStream): Result<Int, NetError> {
    var total = 0
    var prefix = true
    var reading = true
    while (reading) {
        var chunk = Array<UByte>(65536, { index -> 0u })
        val r = stream.read(&chunk, 300.milliseconds)
        if (r is Ok) {
            val n = r.success
            if (n == 0) { reading = false }
            var at = 0
            while (at < n) {
                if (chunk[at].toInt() != (total + at) % 251) { prefix = false }
                at = at + 1
            }
            total = total + n
        } else {
            reading = false
        }
    }
    if (prefix) { return Ok(total) }
    return Ok(-1)
}

fun partialWrite(listener: TcpListener, addr: SocketAddr, bytes: Array<UByte>): Result<Unit, NetError> {
    val client = TcpStream.connect(addr, 5.seconds)?
    val server = listener.accept(5.seconds)?
    val n = client.write(bytes, 5.seconds)?
    if (n > 0 && n < bytes.size) { println("write progressed partially") } else { println("write count ${n}") }
    val got = drain(server)?
    if (got == n) { println("peer got exactly the written prefix") } else { println("peer got ${got} of ${n}") }
    return Ok(done())
}

fun writeAllTimeout(listener: TcpListener, addr: SocketAddr, bytes: Array<UByte>): Result<Unit, NetError> {
    val client = TcpStream.connect(addr, 5.seconds)?
    val server = listener.accept(5.seconds)?
    val mark = markNow()
    val r = client.writeAll(bytes, 200.milliseconds)
    val waited = mark.elapsedNow().inWholeMilliseconds
    if (r is Err) { println(describe(r.error)) } else { println("wrote everything") }
    if (waited >= 200L) { println("not early") } else { println("early") }
    val got = drain(server)?
    if (got > 0 && got < bytes.size) { println("peer got a prefix") } else { println("peer got ${got}") }
    return Ok(done())
}

fun writes(): Result<Unit, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    val bytes = pattern()
    partialWrite(listener, addr, bytes)?
    writeAllTimeout(listener, addr, bytes)?
    return Ok(done())
}

fun main(): Unit {
    val r = writes()
    if (r is Ok) { println("ok") } else { println("err") }
}
"#;

/// 零与负时长立即 TimedOut、不调用宿主：若调用了宿主，connect(0) 会在监听器上留下排队连接，accept(负)、
/// read(0) 会取走已排队的连接与数据，write／writeAll 会把字节交给对端。空数组规则先于时限。
const NON_POSITIVE: &str = r#"
fun nonPositive(): Result<Unit, NetError> {
    val zero = 0.seconds
    val negative = (0 - 5).milliseconds
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    val connected = TcpStream.connect(addr, zero)
    if (connected is Err) { println(describe(connected.error)) } else { println("connected") }
    val nothingQueued = listener.accept(50.milliseconds)
    if (nothingQueued is Err) { println("no connection was attempted") } else { println("a connection was attempted") }
    val client = TcpStream.connect(addr)?
    val queued = listener.accept(negative)
    if (queued is Err) { println(describe(queued.error)) } else { println("accepted") }
    val server = listener.accept(5.seconds)?
    client.writeAll(arrayOf<UByte>(7u, 8u))?
    var buffer = filled(4)
    val read = server.read(&buffer, zero)
    if (read is Err) { println(describe(read.error)) } else { println("read") }
    if (untouched(buffer)) { println("buffer unchanged") } else { println("buffer changed") }
    val wrote = server.write(arrayOf<UByte>(1u), negative)
    if (wrote is Err) { println(describe(wrote.error)) } else { println("wrote") }
    val wroteAll = server.writeAll(arrayOf<UByte>(1u), zero)
    if (wroteAll is Err) { println(describe(wroteAll.error)) } else { println("wrote all") }
    var echo = filled(4)
    val back = client.read(&echo, 100.milliseconds)
    if (back is Err) { println("nothing was sent") } else { println("something was sent") }
    val n = server.read(&buffer, 5.seconds)?
    if (n >= 1 && buffer[0] == 7u) { println("queued data intact") } else { println("queued data lost") }
    var empty = filled(0)
    val emptyRead = server.read(&empty, zero)?
    val emptyWrite = server.write(filled(0), negative)?
    server.writeAll(filled(0), zero)?
    println("empty ${emptyRead} ${emptyWrite}")
    return Ok(done())
}

fun main(): Unit {
    val r = nonPositive()
    if (r is Ok) { println("ok") } else { println("err") }
}
"#;

/// receiveFrom 超时后数组不变、不取走报文：负时长时已排队的报文仍由下一次接收取得；空数组仍为
/// InvalidInput（先于时限）。
const RECEIVE_FROM: &str = r#"
fun udp(): Result<Unit, NetError> {
    val receiver = UdpSocket.bind(loopback())?
    val to = receiver.localAddr()?
    val sender = UdpSocket.bind(loopback())?
    var buffer = filled(8)
    val mark = markNow()
    val first = receiver.receiveFrom(&buffer, 60.milliseconds)
    val waited = mark.elapsedNow().inWholeMilliseconds
    if (first is Err) { println(describe(first.error)) } else { println("unexpected datagram") }
    if (waited >= 60L) { println("not early") } else { println("early") }
    if (untouched(buffer)) { println("buffer unchanged") } else { println("buffer changed") }
    sender.sendTo(arrayOf<UByte>(3u, 1u, 4u), to)?
    val queued = receiver.receiveFrom(&buffer, (0 - 1).seconds)
    if (queued is Err) { println(describe(queued.error)) } else { println("received") }
    if (untouched(buffer)) { println("buffer unchanged") } else { println("buffer changed") }
    val d = receiver.receiveFrom(&buffer, 5.seconds)?
    val from = sender.localAddr()?
    if (d.count == 3 && buffer[0] == 3u && buffer[2] == 4u && buffer[3] == 255u && d.source.port == from.port && !d.truncated) {
        println("later datagram received")
    } else {
        println("datagram mismatch")
    }
    var empty = filled(0)
    val emptyReceive = receiver.receiveFrom(&empty, 0.seconds)
    if (emptyReceive is Err) { println(emptyReceive.error.description) } else { println("received") }
    return Ok(done())
}

fun main(): Unit {
    val r = udp()
    if (r is Ok) { println("ok") } else { println("err") }
}
"#;

/// ConnectedUdpSocket.receive 超时后数组不变、不取走报文：非对端来源的报文不结束等待；负时长时已排队的
/// 对端报文仍由下一次接收取得，来源恒为对端；空数组仍为 InvalidInput（先于时限）。
const CONNECTED_RECEIVE: &str = r#"
fun connected(): Result<Unit, NetError> {
    val peer = UdpSocket.bind(loopback())?
    val at = peer.localAddr()?
    val client = ConnectedUdpSocket.connect(at)?
    val local = client.localAddr()?
    var buffer = filled(8)
    val mark = markNow()
    val first = client.receive(&buffer, 60.milliseconds)
    val waited = mark.elapsedNow().inWholeMilliseconds
    if (first is Err) { println(describe(first.error)) } else { println("unexpected datagram") }
    if (waited >= 60L) { println("not early") } else { println("early") }
    if (untouched(buffer)) { println("buffer unchanged") } else { println("buffer changed") }
    val third = UdpSocket.bind(loopback())?
    third.sendTo(arrayOf<UByte>(9u, 9u), local)?
    val filtered = client.receive(&buffer, 60.milliseconds)
    if (filtered is Err) { println(describe(filtered.error)) } else { println("unexpected datagram") }
    if (untouched(buffer)) { println("buffer unchanged") } else { println("buffer changed") }
    peer.sendTo(arrayOf<UByte>(2u, 7u, 1u), local)?
    val queued = client.receive(&buffer, (0 - 1).seconds)
    if (queued is Err) { println(describe(queued.error)) } else { println("received") }
    if (untouched(buffer)) { println("buffer unchanged") } else { println("buffer changed") }
    val d = client.receive(&buffer, 5.seconds)?
    if (d.count == 3 && buffer[0] == 2u && buffer[2] == 1u && buffer[3] == 255u && d.source.port == at.port && !d.truncated) {
        println("later datagram from the peer received")
    } else {
        println("datagram mismatch")
    }
    var empty = filled(0)
    val emptyReceive = client.receive(&empty, 0.seconds)
    if (emptyReceive is Err) { println(emptyReceive.error.description) } else { println("received") }
    return Ok(done())
}

fun main(): Unit {
    val r = connected()
    if (r is Ok) { println("ok") } else { println("err") }
}
"#;

/// 区间重载（SPEC-1044）：区间检查先于时限（越界为 InvalidInput，即使时长非正）；空区间不等待；非正时长
/// 对非空区间立即 TimedOut、不调用宿主；read 超时后区间内外都不变；正常时限内 write／writeAll 只发区间内
/// 字节，read 只写 buffer[start, start + n)；writeAll 区间形态到期时对端收到的是区间的前缀。
const RANGE: &str = r#"
fun rangeKind(error: NetError): String = when (error.kind) {
    NetErrorKind.TimedOut -> "TimedOut"
    NetErrorKind.InvalidInput -> "InvalidInput"
    else -> "other"
}

fun report(error: NetError): Unit {
    println(rangeKind(error) + " " + error.operation + ": " + error.description)
}

fun pattern(): Array<UByte> = Array<UByte>(33554432, { index -> (index % 251).toUByte() })

fun drainFrom(stream: TcpStream, first: Int): Result<Int, NetError> {
    var total = 0
    var prefix = true
    var reading = true
    while (reading) {
        var chunk = Array<UByte>(65536, { index -> 0u })
        val r = stream.read(&chunk, 0, 65536, 300.milliseconds)
        if (r is Ok) {
            val n = r.success
            if (n == 0) { reading = false }
            var at = 0
            while (at < n) {
                if (chunk[at].toInt() != (first + total + at) % 251) { prefix = false }
                at = at + 1
            }
            total = total + n
        } else {
            reading = false
        }
    }
    if (prefix) { return Ok(total) }
    return Ok(-1)
}

fun rangeTimeouts(): Result<Unit, NetError> {
    val zero = 0.seconds
    val negative = (0 - 5).milliseconds
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    val client = TcpStream.connect(addr, 5.seconds)?
    val server = listener.accept(5.seconds)?
    var buffer = filled(8)
    val mark = markNow()
    val first = server.read(&buffer, 2, 6, 60.milliseconds)
    val waited = mark.elapsedNow().inWholeMilliseconds
    if (first is Err) { report(first.error) } else { println("unexpected data") }
    if (waited >= 60L) { println("not early") } else { println("early") }
    if (untouched(buffer)) { println("buffer unchanged") } else { println("buffer changed") }
    val bytes = arrayOf<UByte>(1u, 2u, 3u, 4u, 5u)
    val badRead = server.read(&buffer, 5, 4, zero)
    if (badRead is Err) { report(badRead.error) } else { println("read") }
    val badWrite = client.write(bytes, 0, 6, negative)
    if (badWrite is Err) { report(badWrite.error) } else { println("wrote") }
    val badAll = client.writeAll(bytes, 0 - 1, 2, zero)
    if (badAll is Err) { report(badAll.error) } else { println("wrote all") }
    val emptyRead = server.read(&buffer, 3, 3, zero)?
    val emptyWrite = client.write(bytes, 2, 2, negative)?
    client.writeAll(bytes, 5, 5, zero)?
    println("empty ${emptyRead} ${emptyWrite}")
    val read = server.read(&buffer, 0, 8, zero)
    if (read is Err) { report(read.error) } else { println("read") }
    if (untouched(buffer)) { println("buffer unchanged") } else { println("buffer changed") }
    val wrote = client.write(bytes, 1, 3, negative)
    if (wrote is Err) { report(wrote.error) } else { println("wrote") }
    val wroteAll = client.writeAll(bytes, 0, 2, zero)
    if (wroteAll is Err) { report(wroteAll.error) } else { println("wrote all") }
    val nothing = server.read(&buffer, 0, 8, 100.milliseconds)
    if (nothing is Err) { println("nothing was sent") } else { println("something was sent") }
    val sent = client.write(bytes, 1, 3, 5.seconds)?
    client.writeAll(bytes, 3, 5, 5.seconds)?
    var total = 0
    var ordered = sent == 2
    var outside = true
    while (total < 4) {
        var chunk = filled(8)
        val n = server.read(&chunk, 2, 6, 5.seconds)?
        var at = 0
        while (at < n) {
            if (chunk[2 + at].toInt() != total + at + 2) { ordered = false }
            at = at + 1
        }
        if (chunk[0] != 255u || chunk[1] != 255u || chunk[6] != 255u || chunk[7] != 255u) { outside = false }
        if (n == 0) { total = 4; ordered = false }
        total = total + n
    }
    if (ordered) { println("range data in order") } else { println("range data mismatch") }
    if (outside) { println("outside untouched") } else { println("outside changed") }
    val big = pattern()
    val writer = TcpStream.connect(addr, 5.seconds)?
    val reader = listener.accept(5.seconds)?
    val start = markNow()
    val all = writer.writeAll(big, 1, big.size, 200.milliseconds)
    val spent = start.elapsedNow().inWholeMilliseconds
    if (all is Err) { report(all.error) } else { println("wrote everything") }
    if (spent >= 200L) { println("not early") } else { println("early") }
    val got = drainFrom(reader, 1)?
    if (got > 0 && got < big.size - 1) { println("peer got a prefix of the range") } else { println("peer got ${got}") }
    return Ok(done())
}

fun main(): Unit {
    val r = rangeTimeouts()
    if (r is Ok) { println("ok") } else { println("err") }
}
"#;

/// UDP 发送的超时重载（SPEC-1044）：正时限的 sendTo／send 照常送达（区间形态只发区间，空区间与空数组发出
/// 零长度数据报）；零与负时长对非空与空区间都立即 TimedOut、对端什么也收不到（以带时限的接收确认）；
/// 目标端口 0、scope、地址族与越界区间即使时长非正也是 InvalidInput，且区间检查在端口检查之前；Display 与
/// operation 同无时限接口（以字符串相等比较，输出不含随机端口）。
const UDP_SEND: &str = r#"
fun udpKind(error: NetError): String = when (error.kind) {
    NetErrorKind.TimedOut -> "TimedOut"
    NetErrorKind.InvalidInput -> "InvalidInput"
    else -> "other"
}

fun brief(error: NetError): Unit {
    println(udpKind(error) + " " + error.operation + ": " + error.description)
}

fun report(error: NetError): Unit {
    println(udpKind(error) + " " + error.toString())
}

fun sameText(timed: NetError, plain: NetError): Unit {
    if (timed.toString() == plain.toString()) { println("same display") } else { println("display differs") }
}

fun nothingArrives(socket: UdpSocket): Boolean {
    var probe = filled(8)
    val r = socket.receiveFrom(&probe, 60.milliseconds)
    if (r is Err) { return udpKind(r.error) == "TimedOut" }
    return false
}

fun udpSend(): Result<Unit, NetError> {
    val zero = 0.seconds
    val negative = (0 - 5).milliseconds
    val receiver = UdpSocket.bind(loopback())?
    val to = receiver.localAddr()?
    val sender = UdpSocket.bind(loopback())?
    val bytes = arrayOf<UByte>(1u, 2u, 3u, 4u, 5u)
    sender.sendTo(bytes, to, 5.seconds)?
    var buffer = filled(8)
    val whole = receiver.receiveFrom(&buffer, 5.seconds)?
    if (whole.count == 5 && buffer[0] == 1u && buffer[4] == 5u && buffer[5] == 255u && !whole.truncated) {
        println("sendTo whole datagram")
    } else {
        println("sendTo mismatch")
    }
    sender.sendTo(bytes, 1, 3, to, 5.seconds)?
    var ranged = filled(8)
    val part = receiver.receiveFrom(&ranged, 5.seconds)?
    if (part.count == 2 && ranged[0] == 2u && ranged[1] == 3u && ranged[2] == 255u) {
        println("sendTo range datagram")
    } else {
        println("sendTo range mismatch")
    }
    sender.sendTo(bytes, 4, 4, to, 5.seconds)?
    sender.sendTo(filled(0), to, 5.seconds)?
    var empty = filled(8)
    val firstEmpty = receiver.receiveFrom(&empty, 5.seconds)?
    val secondEmpty = receiver.receiveFrom(&empty, 5.seconds)?
    println("empty datagrams ${firstEmpty.count} ${secondEmpty.count}")
    val timedZero = sender.sendTo(bytes, to, zero)
    if (timedZero is Err) { brief(timedZero.error) } else { println("sent") }
    val timedNegative = sender.sendTo(bytes, 1, 3, to, negative)
    if (timedNegative is Err) { brief(timedNegative.error) } else { println("sent") }
    val emptyRange = sender.sendTo(bytes, 2, 2, to, zero)
    if (emptyRange is Err) { brief(emptyRange.error) } else { println("sent") }
    val emptyArray = sender.sendTo(filled(0), to, negative)
    if (emptyArray is Err) { brief(emptyArray.error) } else { println("sent") }
    if (timedZero is Err) { sameText(timedZero.error, NetError(NetErrorKind.TimedOut, "UdpSocket.sendTo", to, "timed out")) }
    if (nothingArrives(receiver)) { println("nothing was sent") } else { println("something was sent") }
    val portZero = sender.sendTo(bytes, loopback(), zero)
    if (portZero is Err) { report(portZero.error) } else { println("sent") }
    val portZeroLive = sender.sendTo(bytes, 0, 2, loopback(), 5.seconds)
    if (portZeroLive is Err) { report(portZeroLive.error) } else { println("sent") }
    val linkLocal = SocketAddr(IpAddr.V6(0xfe80u, 0u, 0u, 0u, 0u, 0u, 0u, 1u), 9u)
    val scoped = sender.sendTo(bytes, linkLocal, negative)
    if (scoped is Err) { report(scoped.error) } else { println("sent") }
    // IPv4 绑定不能发往 IPv6，整数组与空区间都先拒绝目标再检查时限。
    val otherFamily = SocketAddr(IpAddr.V6(0u, 0u, 0u, 0u, 0u, 0u, 0u, 1u), 9u)
    val mismatch = sender.sendTo(bytes, otherFamily, zero)
    if (mismatch is Err) { report(mismatch.error) } else { println("sent") }
    val emptyMismatch = sender.sendTo(bytes, 1, 1, otherFamily, negative)
    if (emptyMismatch is Err) { report(emptyMismatch.error) } else { println("sent") }
    val badRange = sender.sendTo(bytes, 3, 9, to, negative)
    if (badRange is Err) { brief(badRange.error) } else { println("sent") }
    val rangeBeforePort = sender.sendTo(bytes, 0 - 1, 2, loopback(), zero)
    if (rangeBeforePort is Err) { brief(rangeBeforePort.error) } else { println("sent") }
    val plainRange = sender.sendTo(bytes, 3, 9, to)
    if (badRange is Err) { if (plainRange is Err) { sameText(badRange.error, plainRange.error) } }
    val plainPort = sender.sendTo(bytes, loopback())
    if (portZero is Err) { if (plainPort is Err) { sameText(portZero.error, plainPort.error) } }
    val plainScoped = sender.sendTo(bytes, linkLocal)
    if (scoped is Err) { if (plainScoped is Err) { sameText(scoped.error, plainScoped.error) } }

    val client = ConnectedUdpSocket.connect(to)?
    client.send(bytes, 5.seconds)?
    var got = filled(8)
    val sentWhole = receiver.receiveFrom(&got, 5.seconds)?
    if (sentWhole.count == 5 && got[0] == 1u && got[4] == 5u && got[5] == 255u) {
        println("send whole datagram")
    } else {
        println("send mismatch")
    }
    client.send(bytes, 3, 5, 5.seconds)?
    var gotRange = filled(8)
    val sentRange = receiver.receiveFrom(&gotRange, 5.seconds)?
    if (sentRange.count == 2 && gotRange[0] == 4u && gotRange[1] == 5u && gotRange[2] == 255u) {
        println("send range datagram")
    } else {
        println("send range mismatch")
    }
    client.send(filled(0), 5.seconds)?
    client.send(bytes, 1, 1, 5.seconds)?
    val emptyOne = receiver.receiveFrom(&got, 5.seconds)?
    val emptyTwo = receiver.receiveFrom(&got, 5.seconds)?
    println("empty datagrams ${emptyOne.count} ${emptyTwo.count}")
    val sendZero = client.send(bytes, zero)
    if (sendZero is Err) { report(sendZero.error) } else { println("sent") }
    val sendNegative = client.send(bytes, 0, 2, negative)
    if (sendNegative is Err) { report(sendNegative.error) } else { println("sent") }
    val sendEmpty = client.send(filled(0), zero)
    if (sendEmpty is Err) { report(sendEmpty.error) } else { println("sent") }
    val sendEmptyRange = client.send(bytes, 2, 2, negative)
    if (sendEmptyRange is Err) { report(sendEmptyRange.error) } else { println("sent") }
    if (nothingArrives(receiver)) { println("nothing was sent") } else { println("something was sent") }
    val sendCrossed = client.send(bytes, 2, 1, zero)
    if (sendCrossed is Err) { report(sendCrossed.error) } else { println("sent") }
    val sendBeyond = client.send(bytes, 0, 6, 5.seconds)
    if (sendBeyond is Err) { report(sendBeyond.error) } else { println("sent") }
    val plainCrossed = client.send(bytes, 2, 1)
    if (sendCrossed is Err) { if (plainCrossed is Err) { sameText(sendCrossed.error, plainCrossed.error) } }
    client.close()?
    sender.close()?
    return receiver.close()
}

fun main(): Unit {
    val r = udpSend()
    if (r is Ok) { println("ok") } else { println("err") }
}
"#;

/// connectHost 带时限（SPEC-1044）：正常时限内经主机名连上；零与负时长立即 TimedOut、不解析也不连接
/// （监听器上没有排队连接）；主机名规则先于时限（即使时长非正也是 InvalidInput）。stall 下的到期与
/// 「不早返回」需要测试进程持有的挂起端口，见 `native_cli::net_timeout`。
const CONNECT_HOST: &str = r#"
fun hostKind(error: NetError): String = when (error.kind) {
    NetErrorKind.TimedOut -> "TimedOut"
    NetErrorKind.InvalidInput -> "InvalidInput"
    else -> "other"
}

fun hostReport(error: NetError): Unit {
    println(hostKind(error) + " " + error.operation + ": " + error.description)
}

fun connectHostTimeouts(): Result<Unit, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    val port = addr.port
    val client = TcpStream.connectHost("localhost", port, 5.seconds)?
    val server = listener.accept(5.seconds)?
    println("connected through the host name")
    val zero = TcpStream.connectHost("localhost", port, 0.seconds)
    if (zero is Err) { hostReport(zero.error) } else { println("connected") }
    val negative = TcpStream.connectHost("localhost", port, (0 - 5).milliseconds)
    if (negative is Err) { hostReport(negative.error) } else { println("connected") }
    val nothing = listener.accept(50.milliseconds)
    if (nothing is Err) { println("no connection was attempted") } else { println("a connection was attempted") }
    val empty = TcpStream.connectHost("", port, 0.seconds)
    if (empty is Err) { hostReport(empty.error) } else { println("connected") }
    val bracket = TcpStream.connectHost("[::1]", port, (0 - 1).seconds)
    if (bracket is Err) { hostReport(bracket.error) } else { println("connected") }
    server.close()?
    client.close()?
    return listener.close()
}

fun main(): Unit {
    val r = connectHostTimeouts()
    if (r is Ok) { println("ok") } else { println("err") }
}
"#;

/// SPEC-1045：带时限的 `SocketAddr.resolve` 与无时限形态逐个相同；非正时长立即 `TimedOut`；主机名规则先于
/// 时限；`connectHost` 的解析段改走带时限解析后照常连上。程序不打印地址（`localhost` 的答复因宿主而异）。
const RESOLVE: &str = r#"
fun resolveKind(error: NetError): String = when (error.kind) {
    NetErrorKind.TimedOut -> "TimedOut"
    NetErrorKind.InvalidInput -> "InvalidInput"
    else -> "other"
}

fun resolveReport(error: NetError): Unit {
    println(resolveKind(error) + " " + error.operation + ": " + error.description)
}

fun resolveTimeouts(): Result<Unit, NetError> {
    val plain = SocketAddr.resolve("localhost", 8080u)?
    val timed = SocketAddr.resolve("localhost", 8080u, 5.seconds)?
    var same = plain.size == timed.size && plain.size > 0
    var index = 0
    while (same && index < plain.size) {
        if ("${plain[index]}" != "${timed[index]}") { same = false }
        index = index + 1
    }
    if (same) { println("same addresses as the untimed resolve") } else { println("different addresses") }
    val zero = SocketAddr.resolve("localhost", 8080u, 0.seconds)
    if (zero is Err) { resolveReport(zero.error) } else { println("resolved") }
    val negative = SocketAddr.resolve("localhost", 8080u, (0 - 5).milliseconds)
    if (negative is Err) { resolveReport(negative.error) } else { println("resolved") }
    val empty = SocketAddr.resolve("", 8080u, 0.seconds)
    if (empty is Err) { resolveReport(empty.error) } else { println("resolved") }
    val bracket = SocketAddr.resolve("[::1]", 8080u, (0 - 1).seconds)
    if (bracket is Err) { resolveReport(bracket.error) } else { println("resolved") }
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    val client = TcpStream.connectHost("localhost", addr.port, 5.seconds)?
    val server = listener.accept(5.seconds)?
    println("connected through the timed resolution")
    server.close()?
    client.close()?
    return listener.close()
}

fun main(): Unit {
    val r = resolveTimeouts()
    if (r is Ok) { println("ok") } else { println("err") }
}
"#;
