//! SPEC-0992（NET2）第 2 步：`UdpSocket.sendTo`／`receiveFrom` 在真实回环上的数据报矩阵、发送边界与
//! 目标校验（Guide v0.93，SPEC-0992）。
//!
//! 每个程序在同一进程里用两个 socket 收发，接收前对应报文已发出（回环同步入队），不靠时序；
//! 阻塞接收由测试运行器的子进程期限兜底。数组用哨兵值 99 预填，核对未写后缀保持不变。
use std::{
    ffi::OsStr,
    io::{BufRead, BufReader, Read},
    net::UdpSocket as HostSocket,
    process::{Command, Stdio},
    time::Duration,
};

use super::{TestDirectory, assert_both_native_entries, run};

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

fun report(r: Result<Unit, NetError>): String = when (r) {
    is Ok -> "ok"
    is Err -> kindName(r.error) + " " + r.error.operation + " " + r.error.description
}

fun received(r: Result<Datagram, NetError>): String = when (r) {
    is Ok -> "received"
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
fn the_datagram_matrix_holds_on_both_entries() {
    // Guide 13 数据报接收：空报文、短于数组、恰好填满、截断后下一报文完整、空数组拒绝且不取走报文。
    assert_both_native_entries(
        &format!(
            "{PRELUDE}{}",
            r#"
fun matrix(): Result<Unit, NetError> {
    val sender = UdpSocket.bind(loopback())?
    val receiver = UdpSocket.bind(loopback())?
    val to = receiver.localAddr()?
    val from = sender.localAddr()?
    var buffer = sentinel(4)
    sender.sendTo(Array<UByte>(0, { index -> 0u }), to)?
    val empty = receiver.receiveFrom(&buffer)?
    println("empty ${empty.count} ${empty.truncated} ${empty.source == from} ${buffer[0]}")
    sender.sendTo(counting(3), to)?
    val short = receiver.receiveFrom(&buffer)?
    println("short ${short.count} ${short.truncated} ${buffer[0]} ${buffer[2]} ${buffer[3]}")
    sender.sendTo(counting(4), to)?
    val exact = receiver.receiveFrom(&buffer)?
    println("exact ${exact.count} ${exact.truncated} ${buffer[3]} ${exact.source == from}")
    sender.sendTo(counting(5), to)?
    sender.sendTo(Array<UByte>(2, { index -> 42u }), to)?
    var small = sentinel(4)
    val cut = receiver.receiveFrom(&small)?
    println("cut ${cut.count} ${cut.truncated} ${small[0]} ${small[3]}")
    var next = sentinel(8)
    val after = receiver.receiveFrom(&next)?
    println("next ${after.count} ${after.truncated} ${next[0]} ${next[1]} ${next[2]}")
    sender.sendTo(counting(3), to)?
    var none = Array<UByte>(0, { index -> 0u })
    val rejected = receiver.receiveFrom(&none)
    println(received(rejected))
    var kept = sentinel(8)
    val again = receiver.receiveFrom(&kept)?
    println("kept ${again.count} ${again.truncated} ${kept[0]} ${kept[2]} ${kept[3]}")
    sender.close()?
    receiver.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(matrix()))
}
"#
        ),
        b"empty 0 false true 99\n\
short 3 false 1 3 99\n\
exact 4 false 4 true\n\
cut 4 true 1 4\n\
next 2 false 42 42 99\n\
invalid UdpSocket.receiveFrom receive buffer is empty\n\
kept 3 false 1 3 99\n\
ok\n",
    );
}

#[test]
fn the_ipv4_payload_limit_is_sent_whole_and_larger_datagrams_are_rejected_on_both_entries() {
    // Linux 回环 IPv4 上限 65507 字节；65508 整报不发（InvalidInput，endpoint 为目标），对端随后
    // 收到的第一个报文是标记报文，没有任何片段。
    assert_both_native_entries(
        &format!(
            "{PRELUDE}{}",
            r#"
fun boundary(): Result<Unit, NetError> {
    val sender = UdpSocket.bind(loopback())?
    val receiver = UdpSocket.bind(loopback())?
    val to = receiver.localAddr()?
    sender.sendTo(Array<UByte>(65507, { index -> 7u }), to)?
    var buffer = Array<UByte>(65536, { index -> 0u })
    val max = receiver.receiveFrom(&buffer)?
    println("max ${max.count} ${max.truncated} ${buffer[65506]} ${buffer[65507]}")
    val big = sender.sendTo(Array<UByte>(65508, { index -> 7u }), to)
    println(report(big))
    println(endpointOf(big, to))
    sender.sendTo(Array<UByte>(1, { index -> 5u }), to)?
    val marker = receiver.receiveFrom(&buffer)?
    println("marker ${marker.count} ${marker.truncated} ${buffer[0]} ${buffer[1]}")
    sender.close()?
    receiver.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(boundary()))
}
"#
        ),
        b"max 65507 false 7 0\n\
invalid UdpSocket.sendTo datagram too large\n\
endpoint matches\n\
marker 1 false 5 7\n\
ok\n",
    );
}

#[test]
fn invalid_destinations_are_rejected_and_a_closed_port_still_accepts_the_send() {
    // 目标端口 0 在标准库拒绝；地址族不一致为 InvalidInput；两者 endpoint 均为目标。未连接 socket
    // 发往已关闭端口仍返回 Ok（不报告不可达）。
    assert_both_native_entries(
        &format!(
            "{PRELUDE}{}",
            r#"
fun destinations(): Result<Unit, NetError> {
    val socket = UdpSocket.bind(loopback())?
    val bytes = counting(3)
    val zero = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u)
    val toZero = socket.sendTo(bytes, zero)
    println(report(toZero))
    println(endpointOf(toZero, zero))
    val v6 = SocketAddr(IpAddr.V6(0u, 0u, 0u, 0u, 0u, 0u, 0u, 1u), 9u)
    val mismatch = socket.sendTo(bytes, v6)
    println(report(mismatch))
    println(endpointOf(mismatch, v6))
    val gone = UdpSocket.bind(loopback())?
    val goneAddr = gone.localAddr()?
    gone.close()?
    socket.sendTo(bytes, goneAddr)?
    println("closed port accepted")
    socket.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(destinations()))
}
"#
        ),
        b"invalid UdpSocket.sendTo destination port is 0\n\
endpoint matches\n\
invalid UdpSocket.sendTo invalid argument\n\
endpoint matches\n\
closed port accepted\n\
ok\n",
    );
}

#[test]
fn datagrams_sent_to_a_host_socket_arrive_whole_on_both_entries() {
    // 宿主 socket 独立核对线上字节：每个入口发一个 5 字节报文与一个零长度报文。
    let host = HostSocket::bind("127.0.0.1:0").expect("host loopback must be available");
    host.set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let port = host.local_addr().unwrap().port();
    assert_both_native_entries(
        &format!(
            r#"{PRELUDE}
fun greet(): Result<Unit, NetError> {{
    val socket = UdpSocket.bind(loopback())?
    val host = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), {port}u)
    socket.sendTo(Array<UByte>(5, {{ index -> (104 + index).toUByte() }}), host)?
    socket.sendTo(Array<UByte>(0, {{ index -> 0u }}), host)?
    socket.close()?
    return Ok(done())
}}

fun main(): Unit {{
    println(report(greet()))
}}
"#
        ),
        b"ok\n",
    );
    let mut buffer = [0u8; 16];
    for entry in ["single", "project"] {
        let (count, source) = host.recv_from(&mut buffer).expect(entry);
        assert_eq!(&buffer[..count], b"hijkl", "{entry}");
        assert!(source.ip().is_loopback(), "{entry}: {source}");
        let (count, again) = host.recv_from(&mut buffer).expect(entry);
        assert_eq!((count, again), (0, source), "{entry}");
    }
}

#[test]
fn the_source_of_a_host_datagram_is_the_host_endpoint() {
    // 程序打印自己的端口后阻塞接收；宿主从已知端点发一个 6 字节报文进 4 字节数组。
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    std::fs::write(
        &source,
        format!(
            "{PRELUDE}{}",
            r#"
fun serve(): Result<Unit, NetError> {
    val socket = UdpSocket.bind(loopback())?
    val addr = socket.localAddr()?
    println("${addr.port}")
    var buffer = sentinel(4)
    val d = socket.receiveFrom(&buffer)?
    println("${d.count} ${d.truncated} ${d.source.port} ${d.source.ip == IpAddr.V4(127u, 0u, 0u, 1u)} ${buffer[0]} ${buffer[3]}")
    socket.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(serve()))
}
"#
        ),
    )
    .unwrap();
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
    let host = HostSocket::bind("127.0.0.1:0").unwrap();
    let host_port = host.local_addr().unwrap().port();
    host.send_to(b"abcdef", ("127.0.0.1", port)).unwrap();
    // 测试 watchdog（不是公开超时）：子进程 30 秒内未结束才杀掉，结束后立即撤销。
    let (finished, cancelled) = std::sync::mpsc::channel::<()>();
    let pid = child.id();
    let watchdog = std::thread::spawn(move || {
        if cancelled.recv_timeout(Duration::from_secs(30)).is_err() {
            // SAFETY: the child has not been reaped yet, so the pid still names it.
            unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
        }
    });
    let mut rest = String::new();
    stdout.read_to_string(&mut rest).unwrap();
    let _ = finished.send(());
    watchdog.join().unwrap();
    let status = child.wait().unwrap();
    assert_eq!(status.code(), Some(0), "{rest}");
    assert_eq!(rest, format!("4 true {host_port} true 97 100\nok\n"));
}

#[test]
fn borrowed_datagram_result_reads_the_active_count_on_both_entries() {
    assert_both_native_entries(
        include_str!("fixtures/udp_borrowed_result_count.ko"),
        b"received 3\n",
    );
}
