//! SPEC-1031（NET3）A 部分：`ConnectedUdpSocket` 在真实回环上的连接、收发、过滤、截断、不可达报告与
//! 描述符释放（Guide v0.94，SPEC-1031）。
//!
//! 对端是同一进程里的 `UdpSocket`（不靠时序：接收前对应报文已在回环同步入队）。ICMP 不可达报告依赖宿主
//! 行为（Linux 实测见候选稿 §5.1；macOS 待 CI），该例带子进程期限，宿主不报告时以超时失败而不是挂住。
use std::{
    ffi::OsStr,
    os::unix::process::CommandExt,
    process::{Command, Output},
    time::Duration,
};

use super::{
    TestDirectory, assert_both_native_entries, assert_both_native_streams_with_child_timeout, run,
};

const PRELUDE: &str = r#"
import koven.net.*

fun done(): Unit {}

fun loopback(): SocketAddr = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u)

fun sentinel(size: Int): Array<UByte> = Array<UByte>(size, { index -> 99u })

fun counting(size: Int): Array<UByte> = Array<UByte>(size, { index -> (index + 1).toUByte() })

fun kindName(error: NetError): String = when (error.kind) {
    NetErrorKind.InvalidInput -> "invalid"
    NetErrorKind.PermissionDenied -> "permission-denied"
    NetErrorKind.ConnectionRefused -> "refused"
    NetErrorKind.Other -> "other"
    else -> "unexpected"
}

fun describe(error: NetError): String = kindName(error) + " " + error.operation + " " + error.description

fun report(r: Result<Unit, NetError>): String = when (r) {
    is Ok -> "ok"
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

/// 构建单文件程序并在 `RLIMIT_NOFILE = 32` 下运行（同 `net_udp`）。
fn run_with_descriptor_limit(source_text: &str) -> Output {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    std::fs::write(&source, source_text).unwrap();
    let executable = directory.join("main");
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "{built:?}");
    let mut command = Command::new(&executable);
    // SAFETY: setrlimit is async-signal-safe and only touches the child process.
    unsafe {
        command.pre_exec(|| {
            let limit = libc::rlimit {
                rlim_cur: 32,
                rlim_max: 32,
            };
            if libc::setrlimit(libc::RLIMIT_NOFILE, &limit) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    command.output().expect("program must start")
}

#[test]
fn a_connected_socket_exchanges_datagrams_with_its_peer_on_both_entries() {
    // connect 一步完成绑定与设定对端：localAddr 为 127.0.0.1 与非零端口，peerAddr 为对端；对端看到的
    // 来源等于 localAddr；整数组、区间与空数组各发一个数据报；回复的 source 恒为对端。
    assert_both_native_entries(
        &format!(
            "{PRELUDE}{}",
            r#"
fun echo(): Result<Unit, NetError> {
    val server = UdpSocket.bind(loopback())?
    val at = server.localAddr()?
    val client = ConnectedUdpSocket.connect(at)?
    val local = client.localAddr()?
    val peer = client.peerAddr()?
    println("${local.ip == IpAddr.V4(127u, 0u, 0u, 1u)} ${local.port.toInt() != 0} ${peer == at}")
    client.send(counting(3))?
    var buffer = sentinel(6)
    val first = server.receiveFrom(&buffer)?
    println("whole ${first.count} ${first.source == local}" + bytes(buffer))
    client.send(counting(10), 4, 6)?
    val second = server.receiveFrom(&buffer)?
    println("range ${second.count}" + bytes(buffer))
    client.send(Array<UByte>(0, { index -> 0u }))?
    val third = server.receiveFrom(&buffer)?
    println("empty ${third.count} ${third.truncated}")
    client.send(counting(10), 7, 7)?
    val fourth = server.receiveFrom(&buffer)?
    println("empty range ${fourth.count}")
    server.sendTo(Array<UByte>(2, { index -> 42u }), first.source)?
    var reply = sentinel(4)
    val back = client.receive(&reply)?
    println("reply ${back.count} ${back.truncated} ${back.source == at}" + bytes(reply))
    client.close()?
    server.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(echo()))
}
"#
        ),
        b"true true true\n\
whole 3 true 1 2 3 99 99 99\n\
range 2 5 6 3 99 99 99\n\
empty 0 false\n\
empty range 0\n\
reply 2 false true 42 42 99 99\n\
ok\n",
    );
}

#[test]
fn receive_truncates_rejects_an_empty_buffer_and_drops_third_party_datagrams_on_both_entries() {
    // 截断与空数组规则同 receiveFrom；第三方发往客户端端点的报文被宿主丢弃，客户端只收到对端的报文。
    // 越界区间在标准库返回 InvalidInput。
    assert_both_native_entries(
        &format!(
            "{PRELUDE}{}",
            r#"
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
    println(report(client.send(counting(4), -1, 2)))
    println(report(client.send(counting(4), 3, 2)))
    println(report(client.send(counting(4), 1, 5)))
    client.close()?
    third.close()?
    server.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(filter()))
}
"#
        ),
        b"cut 4 true true 1 2 3 4\n\
invalid ConnectedUdpSocket.receive receive buffer is empty\n\
next 2 false true 42 42 99 99\n\
invalid ConnectedUdpSocket.send invalid byte range\n\
invalid ConnectedUdpSocket.send invalid byte range\n\
invalid ConnectedUdpSocket.send invalid byte range\n\
ok\n",
    );
}

#[test]
fn a_refused_peer_surfaces_connection_refused_once_and_the_socket_stays_usable_on_both_entries() {
    // 对端端口已关闭：send 成功（不表示对端存在），随后阻塞的 receive 被 ICMP 端口不可达唤醒，返回
    // ConnectionRefused，数组不变。之后同一端口重新有人监听，同一 socket 的 send 照常到达。
    // 宿主不保证报告（Guide 13 已连接 UDP），本例只作 Linux 与 macOS 的宿主证据；子进程期限 20 秒。
    assert_both_native_streams_with_child_timeout(
        &format!(
            "{PRELUDE}{}",
            r#"
fun refused(): Result<Unit, NetError> {
    val gone = UdpSocket.bind(loopback())?
    val goneAddr = gone.localAddr()?
    gone.close()?
    val client = ConnectedUdpSocket.connect(goneAddr)?
    client.send(counting(3))?
    println("sent to a closed port")
    var buffer = sentinel(4)
    println(received(client.receive(&buffer)) + " |" + bytes(buffer))
    val revived = UdpSocket.bind(goneAddr)?
    client.send(counting(2))?
    var into = sentinel(4)
    val d = revived.receiveFrom(&into)?
    println("revived ${d.count}" + bytes(into))
    client.close()?
    revived.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(refused()))
}
"#
        ),
        b"sent to a closed port\n\
refused ConnectedUdpSocket.receive connection refused | 99 99 99 99\n\
revived 2 1 2 99 99\n\
ok\n",
        b"",
        Some(Duration::from_secs(20)),
    );
}

#[test]
fn connected_sockets_release_their_descriptors() {
    // 每轮一个对端与一个已连接 socket：作用域结束关闭与显式 close 各 200 轮，漏关会在 15 轮内触到 EMFILE。
    let output = run_with_descriptor_limit(&format!(
        "{PRELUDE}{}",
        r#"
fun dropped(at: SocketAddr): Result<Unit, NetError> {
    val client = ConnectedUdpSocket.connect(at)?
    val local = client.localAddr()?
    return Ok(done())
}

fun closed(at: SocketAddr): Result<Unit, NetError> {
    val client = ConnectedUdpSocket.connect(at)?
    client.close()?
    return Ok(done())
}

fun rounds(): Result<Unit, NetError> {
    val server = UdpSocket.bind(loopback())?
    val at = server.localAddr()?
    var ok = 0
    var round = 0
    while (round < 200) {
        val a = dropped(at)
        if (a is Ok) { ok = ok + 1 }
        val b = closed(at)
        if (b is Ok) { ok = ok + 1 }
        round = round + 1
    }
    server.close()?
    println("${ok}")
    return Ok(done())
}

fun main(): Unit {
    val r = rounds()
    if (r is Err) { println("failed") }
}
"#
    ));
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(output.stdout, b"400\n", "{output:?}");
}

#[cfg(target_os = "linux")]
#[test]
fn a_failed_connect_closes_the_unpublished_descriptor() {
    // Linux 上连接 255.255.255.255（未设 SO_BROADCAST）在 connect 返回 EACCES（候选稿 §5.1 [6]）；
    // 100 次失败都关闭未发布的描述符。广播对端的结果不是公开合同，这里只借它走宿主失败路径。
    let output = run_with_descriptor_limit(&format!(
        "{PRELUDE}{}",
        r#"
fun attempt(): Result<Unit, NetError> {
    val client = ConnectedUdpSocket.connect(SocketAddr(IpAddr.V4(255u, 255u, 255u, 255u), 9u))?
    return Ok(done())
}

fun main(): Unit {
    var denied = 0
    var round = 0
    while (round < 100) {
        if (report(attempt()) == "permission-denied ConnectedUdpSocket.connect permission denied") {
            denied = denied + 1
        }
        round = round + 1
    }
    println("${denied}")
}
"#
    ));
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(output.stdout, b"100\n", "{output:?}");
}

#[test]
fn a_connect_failure_reports_the_peer_as_its_endpoint_on_both_entries() {
    // 对端端口 0 在标准库拒绝，endpoint 为请求对端。
    assert_both_native_entries(
        &format!(
            "{PRELUDE}{}",
            r#"
fun attempt(peer: SocketAddr): Result<Unit, NetError> {
    val client = ConnectedUdpSocket.connect(peer)?
    return Ok(done())
}

fun main(): Unit {
    val peer = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u)
    val r = attempt(peer)
    println(report(r))
    println(endpointOf(r, peer))
}
"#
        ),
        b"invalid ConnectedUdpSocket.connect peer port is 0\nendpoint matches\n",
    );
}

#[test]
fn a_result_entry_propagates_connected_errors_to_the_process_on_both_entries() {
    // `main(): Result<Unit, NetError>`：回显经 `?` 成功后，对端端口 0 的 connect 以 Err 结束进程：退出码 1，
    // stderr 为 NetError 的 Display（operation、请求对端与描述）。
    let directory = TestDirectory::create();
    std::fs::create_dir(directory.join("src")).unwrap();
    let source = directory.join("src/main.ko");
    std::fs::write(
        &source,
        format!(
            "{PRELUDE}{}",
            r#"
fun main(): Result<Unit, NetError> {
    val server = UdpSocket.bind(loopback())?
    val at = server.localAddr()?
    val client = ConnectedUdpSocket.connect(at)?
    client.send(counting(4), 1, 3)?
    var buffer = sentinel(4)
    val d = server.receiveFrom(&buffer)?
    println("${d.count}" + bytes(buffer))
    server.sendTo(counting(1), d.source)?
    val back = client.receive(&buffer)?
    println("${back.count} ${back.source == at}")
    client.close()?
    server.close()?
    val zero = ConnectedUdpSocket.connect(SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u))?
    println("unreachable")
    return Ok(done())
}
"#
        ),
    )
    .unwrap();
    let manifest = directory.join("project.toml");
    std::fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"native-entry\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();
    let single = run([OsStr::new("run"), source.as_os_str()]);
    let project = run([
        OsStr::new("run"),
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("main"),
    ]);
    for (mode, output) in [("single", single), ("project", project)] {
        assert_eq!(output.status.code(), Some(1), "{mode}: {output:?}");
        assert_eq!(
            output.stdout, b"2 2 3 99 99\n1 true\n",
            "{mode}: {output:?}"
        );
        assert_eq!(
            output.stderr, b"error: ConnectedUdpSocket.connect 127.0.0.1:0: peer port is 0\n",
            "{mode}: {output:?}"
        );
    }
}
