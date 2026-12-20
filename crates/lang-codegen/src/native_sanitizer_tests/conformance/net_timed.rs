//! SPEC-1034：NET3 超时私有入口的原生端到端测试（运行时与标准源层）。
//!
//! 用户源不能命名隐藏原语，公开的 `timeout: Duration` 重载又只经 `inWholeNanoseconds` 转调，所以这里用
//! 测试专用的受信任 `net.ko` 变体直接以纳秒 `Long` 驱动 `netTimed*`（含公开表面没有的
//! `ConnectedUdpSocket.receive` 超时）：原文不变，只在资源类型内追加转调私有函数的测试成员（以及一个
//! 顶层 `netTestConnect`），生产 `net.ko` 与 CLI 不含这些成员。公开重载的端到端证据在 `lang-cli` 的
//! `native_cli::net_timeout`。程序经与 sanitizer 导出相同的生产 Unit 路径生成 IR，再与计数垫片
//! `net_timed_shim.c` 链接运行：
//! - `timed`：超时报告（TimedOut「timed out」，operation 同无时限接口）、超时后数组不变、流与
//!   socket 照常可用、writeAll 在共用截止时间内超时、空数组规则先于时限、已连接 UDP 共用接收入口；
//!   进程总耗时不少于各时限之和。
//! - `nonpositive`：零或负时长立即超时，不读时钟、不创建 socket、不 recv／send／sendto／recvmsg（垫片在
//!   退出时报告计数；SPEC-1044 的 UDP 发送含空区间；SPEC-1045 的带时限解析与 connectHost 不起线程、
//!   不调用 getaddrinfo）。
use super::{ExportKind, NET, TestDirectory, export_unit_ir, fs};
use std::{process::Command, time::Instant};

const MEMBERS: [(&str, &str); 4] = [
    (
        "public value class TcpListener(private val handle: NetHandle) {\n",
        "    public fun testAccept(timeoutNanos: Long): Result<TcpStream, NetError> =\n        netTimedAccept(this.handle, timeoutNanos)\n\n",
    ),
    (
        "public value class TcpStream(private val handle: NetHandle) {\n",
        "    public fun testRead(inout buffer: Array<UByte>, timeoutNanos: Long): Result<Int, NetError> =\n        netTimedReadInto(this.handle, &buffer, timeoutNanos)\n\n    public fun testWrite(bytes: Array<UByte>, timeoutNanos: Long): Result<Int, NetError> =\n        netTimedWriteOnce(this.handle, bytes, timeoutNanos)\n\n    public fun testWriteAll(bytes: Array<UByte>, timeoutNanos: Long): Result<Unit, NetError> =\n        netTimedWriteEvery(this.handle, bytes, timeoutNanos)\n\n",
    ),
    (
        "public value class UdpSocket(private val handle: NetHandle, private val family: Int) {\n",
        "    public fun testReceiveFrom(inout buffer: Array<UByte>, timeoutNanos: Long): Result<Datagram, NetError> =\n        netTimedReceiveDatagram(this.handle, &buffer, timeoutNanos, \"UdpSocket.receiveFrom\")\n\n    public fun testSendTo(bytes: Array<UByte>, start: Int, end: Int, addr: SocketAddr, timeoutNanos: Long): Result<Unit, NetError> =\n        netTimedSendDatagram(this.handle, this.family, bytes, start, end, addr, timeoutNanos)\n\n",
    ),
    (
        "public value class ConnectedUdpSocket(private val handle: NetHandle) {\n",
        "    public fun testReceive(inout buffer: Array<UByte>, timeoutNanos: Long): Result<Datagram, NetError> =\n        netTimedReceiveDatagram(this.handle, &buffer, timeoutNanos, \"ConnectedUdpSocket.receive\")\n\n    public fun testSend(bytes: Array<UByte>, start: Int, end: Int, timeoutNanos: Long): Result<Unit, NetError> =\n        netTimedSendConnected(this.handle, bytes, start, end, timeoutNanos)\n\n",
    ),
];

const CONNECT: &str = "\npublic fun netTestConnect(addr: SocketAddr, timeoutNanos: Long): Result<TcpStream, NetError> =\n    netTimedConnect(addr, timeoutNanos)\n\npublic fun netTestResolve(host: String, timeoutNanos: Long): Result<Array<SocketAddr>, NetError> =\n    netTimedResolve(host, 7u, timeoutNanos)\n\npublic fun netTestConnectHost(host: String, port: UShort, timeoutNanos: Long): Result<TcpStream, NetError> =\n    netTimedConnectHost(host, port, timeoutNanos)\n";

fn fixture() -> &'static str {
    let mut text = NET.to_owned();
    for (anchor, members) in MEMBERS {
        assert_eq!(text.matches(anchor).count(), 1, "{anchor}");
        text = text.replacen(anchor, &format!("{anchor}{members}"), 1);
    }
    text.push_str(CONNECT);
    Box::leak(text.into_boxed_str())
}

const PRELUDE: &str = r#"import koven.net.*

fun done(): Unit {}

fun loopback(): SocketAddr = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u)

fun kindName(error: NetError): String = when (error.kind) {
    NetErrorKind.InvalidInput -> "invalid"
    NetErrorKind.Other -> "other"
    NetErrorKind.TimedOut -> "timed-out"
    else -> "unexpected"
}

fun report(r: Result<Unit, NetError>): String = when (r) {
    is Ok -> "ok"
    is Err -> kindName(r.error) + " " + r.error.operation + " " + r.error.description
}

fun acceptOnce(listener: TcpListener, nanos: Long): Result<Unit, NetError> {
    val stream = listener.testAccept(nanos)?
    stream.close()?
    return Ok(done())
}

fun connectOnce(addr: SocketAddr, nanos: Long): Result<Unit, NetError> {
    val stream = netTestConnect(addr, nanos)?
    stream.close()?
    return Ok(done())
}

fun readKeeps(stream: TcpStream, nanos: Long): Result<Unit, NetError> {
    var buffer = Array<UByte>(4, { index -> 170u })
    val r = stream.testRead(&buffer, nanos)
    println("buffer ${buffer[0]} ${buffer[3]}")
    val n = r?
    println("read ${n}")
    return Ok(done())
}

fun writeOnce(stream: TcpStream, bytes: Array<UByte>, nanos: Long): Result<Unit, NetError> {
    val n = stream.testWrite(bytes, nanos)?
    println("wrote ${n > 0}")
    return Ok(done())
}

fun receiveKeeps(socket: UdpSocket, nanos: Long): Result<Unit, NetError> {
    var buffer = Array<UByte>(4, { index -> 170u })
    val r = socket.testReceiveFrom(&buffer, nanos)
    println("datagram buffer ${buffer[0]}")
    val d = r?
    println("datagram ${d.count} ${d.truncated}")
    return Ok(done())
}

fun connectedKeeps(socket: ConnectedUdpSocket, nanos: Long): Result<Unit, NetError> {
    var buffer = Array<UByte>(4, { index -> 170u })
    val r = socket.testReceive(&buffer, nanos)
    println("connected buffer ${buffer[0]}")
    val d = r?
    println("connected ${d.count}")
    return Ok(done())
}
"#;

const TIMED: &str = r#"
// 空数组的三种规则各放进独立函数，只用已支持的写法（E3 形状边界见 SPEC-1034 §9）。
fun sentinel(size: Int): Array<UByte> = Array<UByte>(size, { index -> 170u })

fun emptyRead(stream: TcpStream): Result<Unit, NetError> {
    var empty = sentinel(0)
    val zero = stream.testRead(&empty, 200000000L)?
    println("empty ${zero}")
    return Ok(done())
}

fun emptyWriteAll(stream: TcpStream): Result<Unit, NetError> {
    val empty = sentinel(0)
    stream.testWriteAll(empty, 0L)?
    return Ok(done())
}

fun emptyReceive(socket: UdpSocket): Result<Unit, NetError> {
    var empty = sentinel(0)
    val d = socket.testReceiveFrom(&empty, 200000000L)?
    println("unexpected ${d.count}")
    return Ok(done())
}

fun streams(): Result<Unit, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    println(report(acceptOnce(listener, 200000000L)))
    val client = netTestConnect(addr, 5000000000L)?
    val server = listener.testAccept(5000000000L)?
    println(report(readKeeps(server, 200000000L)))
    client.writeAll(arrayOf<UByte>(7u, 8u, 9u))?
    println(report(readKeeps(server, 5000000000L)))
    println(report(emptyRead(server)))
    println(report(writeOnce(client, arrayOf<UByte>(1u, 2u), 5000000000L)))
    val big = Array<UByte>(33554432, { index -> 1u })
    println(report(client.testWriteAll(big, 300000000L)))
    println(report(writeOnce(client, big, 200000000L)))
    println(report(emptyWriteAll(client)))
    client.close()?
    server.close()?
    listener.close()?
    return Ok(done())
}

fun datagrams(): Result<Unit, NetError> {
    val socket = UdpSocket.bind(loopback())?
    val addr = socket.localAddr()?
    println(report(receiveKeeps(socket, 200000000L)))
    socket.testSendTo(arrayOf<UByte>(0u, 5u, 6u), 1, 3, addr, 5000000000L)?
    println(report(receiveKeeps(socket, 5000000000L)))
    println(report(emptyReceive(socket)))
    val connected = ConnectedUdpSocket.connect(addr)?
    println(report(connectedKeeps(connected, 200000000L)))
    val local = connected.localAddr()?
    socket.sendTo(arrayOf<UByte>(4u), local)?
    println(report(connectedKeeps(connected, 5000000000L)))
    connected.close()?
    socket.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(streams()))
    println(report(datagrams()))
}
"#;

const TIMED_EXPECTED: &str = "timed-out TcpListener.accept timed out\n\
buffer 170 170\n\
timed-out TcpStream.read timed out\n\
buffer 7 170\n\
read 3\n\
ok\n\
empty 0\n\
ok\n\
wrote true\n\
ok\n\
timed-out TcpStream.writeAll timed out\n\
timed-out TcpStream.write timed out\n\
ok\n\
ok\n\
datagram buffer 170\n\
timed-out UdpSocket.receiveFrom timed out\n\
datagram buffer 5\n\
datagram 2 false\n\
ok\n\
invalid UdpSocket.receiveFrom receive buffer is empty\n\
connected buffer 170\n\
timed-out ConnectedUdpSocket.receive timed out\n\
connected buffer 4\n\
connected 1\n\
ok\n\
ok\n";

/// 时限之和（毫秒）：accept 200、read 200、writeAll 300、write 200、receiveFrom 200、receive 200。
const TIMED_MINIMUM_MILLIS: u128 = 1300;

const NONPOSITIVE: &str = r#"
fun all(): Result<Unit, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    val client = TcpStream.connect(addr)?
    val server = listener.accept()?
    println(report(acceptOnce(listener, 0L)))
    println(report(connectOnce(addr, -1L)))
    println(report(connectOnce(SocketAddr(IpAddr.V6Scoped(0xfe80u, 0u, 0u, 0u, 0u, 0u, 0u, 1u, 0u), 80u), 0L)))
    println(report(connectOnce(SocketAddr(IpAddr.V6Scoped(0x2001u, 0xdb8u, 0u, 0u, 0u, 0u, 0u, 1u, 3u), 80u), 1000000000L)))
    println(report(connectOnce(SocketAddr(IpAddr.V6(0xfe80u, 0u, 0u, 0u, 0u, 0u, 0u, 1u), 80u), 1000000000L)))
    println(report(readKeeps(server, 0L)))
    println(report(writeOnce(client, arrayOf<UByte>(1u), -5L)))
    println(report(client.testWriteAll(arrayOf<UByte>(1u), 0L)))
    val socket = UdpSocket.bind(loopback())?
    val local = socket.localAddr()?
    println(report(receiveKeeps(socket, 0L)))
    val connected = ConnectedUdpSocket.connect(local)?
    println(report(connectedKeeps(connected, -1000000L)))
    println(report(socket.testSendTo(arrayOf<UByte>(1u), 0, 1, local, 0L)))
    println(report(socket.testSendTo(arrayOf<UByte>(1u), 1, 1, local, -1L)))
    val ipv6 = SocketAddr(IpAddr.V6(0u, 0u, 0u, 0u, 0u, 0u, 0u, 1u), 9u)
    println(report(socket.sendTo(arrayOf<UByte>(1u), ipv6)))
    println(report(socket.sendTo(arrayOf<UByte>(1u), 0, 1, ipv6)))
    println(report(socket.testSendTo(arrayOf<UByte>(1u), 0, 1, ipv6, 1000000000L)))
    println(report(connected.testSend(arrayOf<UByte>(1u), 0, 1, -5L)))
    println(report(connected.testSend(arrayOf<UByte>(1u), 0, 0, 0L)))
    println(report(resolveOnce("localhost", 0L)))
    println(report(resolveOnce("", -1L)))
    println(report(connectHostOnce("localhost", addr.port, -1L)))
    connected.close()?
    socket.close()?
    client.close()?
    server.close()?
    listener.close()?
    return Ok(done())
}

fun resolveOnce(host: String, nanos: Long): Result<Unit, NetError> {
    val addrs = netTestResolve(host, nanos)?
    return Ok(done())
}

fun connectHostOnce(host: String, port: UShort, nanos: Long): Result<Unit, NetError> {
    val stream = netTestConnectHost(host, port, nanos)?
    stream.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(all()))
}
"#;

const NONPOSITIVE_EXPECTED: &str = "timed-out TcpListener.accept timed out\n\
timed-out TcpStream.connect timed out\n\
invalid TcpStream.connect scope is 0\n\
invalid TcpStream.connect scope on a non-link-local address\n\
invalid TcpStream.connect link-local address requires a scope\n\
buffer 170 170\n\
timed-out TcpStream.read timed out\n\
timed-out TcpStream.write timed out\n\
timed-out TcpStream.writeAll timed out\n\
datagram buffer 170\n\
timed-out UdpSocket.receiveFrom timed out\n\
connected buffer 170\n\
timed-out ConnectedUdpSocket.receive timed out\n\
timed-out UdpSocket.sendTo timed out\n\
timed-out UdpSocket.sendTo timed out\n\
invalid UdpSocket.sendTo invalid argument\n\
invalid UdpSocket.sendTo invalid argument\n\
invalid UdpSocket.sendTo invalid argument\n\
timed-out ConnectedUdpSocket.send timed out\n\
timed-out ConnectedUdpSocket.send timed out\n\
timed-out SocketAddr.resolve timed out\n\
invalid SocketAddr.resolve host name is empty\n\
timed-out TcpStream.connectHost timed out\n\
ok\n";

/// SPEC-1033 合流：带时限 connect 的 scope 检查是输入规则，先于时限（含正时限）——不读时钟、不建 socket。
/// 垫片在退出时报告的计数：时钟一次都不读；socket 只有监听器、客户端、UDP 与已连接 UDP 四个；
/// 唯一的 poll 来自无时限 accept（监听器非阻塞）；超时路径不 recv／send／recvmsg（无时限的
/// connect／accept 不经这些调用）。SPEC-1044：UDP 发送的非正时长（含空区间）同样不 sendto／send。SPEC-1045：
/// 带时限解析与 connectHost 的非正时长（以及先于时限的主机名规则）不起线程、不调用 getaddrinfo。
/// 两次 getsockname 来自监听器和 UDP 显式 localAddr。发送目标地址族不符时不能再查询宿主。
const NONPOSITIVE_TRACE: &str =
    "trace clock=0 socket=4 getsockname=2 poll=1 recv=0 send=0 sendto=0 recvmsg=0 getaddrinfo=0 thread=0\n";

fn run(name: &str, body: &str) -> (std::process::Output, u128) {
    let temporary = TestDirectory::create();
    let case = temporary.join(name);
    fs::create_dir(&case).unwrap();
    let source = format!("{PRELUDE}{body}");
    export_unit_ir(
        &case,
        name,
        "single",
        "main.ko",
        &source,
        ExportKind::NetFixture(fixture()),
    );
    let shim = case.join("net_timed_shim.c");
    fs::write(&shim, include_str!("net_timed_shim.c")).unwrap();
    let executable = case.join(name);
    let mut link = Command::new(crate::test_support::ir_clang());
    link.arg(case.join("raw.ll"))
        .arg(&shim)
        .arg("-o")
        .arg(&executable);
    if cfg!(target_os = "linux") {
        link.arg("-ldl");
    }
    let linked = link.output().unwrap();
    assert!(linked.status.success(), "{name}: {linked:?}");
    let start = Instant::now();
    // 正常运行只需数秒；挂死时由看门狗杀掉子进程并让测试失败（垫片另有 `alarm` 兜底）。
    let output = crate::test_support::output_within(
        &mut Command::new(&executable),
        std::time::Duration::from_secs(60),
        name,
    );
    (output, start.elapsed().as_millis())
}

#[test]
fn net_timed_private_entries_time_out_and_keep_state() {
    let (output, elapsed) = run("timed", TIMED);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8_lossy(&output.stdout), TIMED_EXPECTED);
    assert!(
        elapsed >= TIMED_MINIMUM_MILLIS,
        "returned early: {elapsed} ms"
    );
}

#[test]
fn net_timed_nonpositive_timeouts_never_reach_the_host() {
    let (output, _) = run("nonpositive", NONPOSITIVE);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        NONPOSITIVE_EXPECTED
    );
    assert_eq!(String::from_utf8_lossy(&output.stderr), NONPOSITIVE_TRACE);
}
