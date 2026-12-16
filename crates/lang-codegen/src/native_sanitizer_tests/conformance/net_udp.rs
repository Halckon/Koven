//! SPEC-0992：NET2 `UdpSocket` 回环程序导出 ASan／LSan 输入（与 NET0／NET1 同一导出器）。
//!
//! 程序取自 `lang-cli` 的 `net_udp`／`net_udp_datagram` 测试中不需要宿主对端的部分：绑定与关闭、
//! 作用域结束释放、重复绑定、数据报矩阵、发送上限与目标校验。两个入口都导出；输出不含随机端口。
use super::{ExportKind, PathBuf, TestDirectory, export_unit_ir, fs};

#[test]
fn net_udp_programs_export_verified_sanitizer_ir() {
    let temporary = TestDirectory::create();
    let directory = std::env::var_os("KOVEN_SANITIZER_NET_UDP_ARTIFACTS")
        .map_or_else(|| temporary.join("net-udp"), PathBuf::from);
    fs::create_dir(&directory).expect("net udp sanitizer export directory must be new");
    for (name, body, expected) in PROGRAMS {
        let source = format!("{PRELUDE}{body}");
        let project = format!("package app\n{source}");
        for (mode, root, path, text) in [
            ("single", "single", "main.ko", source.as_str()),
            ("project", "src", "app/main.ko", project.as_str()),
        ] {
            let label = format!("{name}-{mode}");
            let case = directory.join(&label);
            fs::create_dir(&case).unwrap();
            fs::write(case.join("main.ko"), text).unwrap();
            fs::write(case.join("expected.txt"), expected).unwrap();
            export_unit_ir(&case, &label, root, path, text, ExportKind::Net);
        }
    }
}

const PRELUDE: &str = r#"import koven.net.*

fun done(): Unit {}

fun loopback(): SocketAddr = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u)

fun sentinel(size: Int): Array<UByte> = Array<UByte>(size, { index -> 99u })

fun counting(size: Int): Array<UByte> = Array<UByte>(size, { index -> (index + 1).toUByte() })

fun kindName(error: NetError): String = when (error.kind) {
    NetErrorKind.InvalidInput -> "invalid"
    NetErrorKind.AddressInUse -> "in-use"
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
"#;

const PROGRAMS: [(&str, &str, &[u8]); 6] = [
    ("udp_lifecycle", LIFECYCLE, b"true true\nok\n"),
    ("udp_scope_drop", SCOPE_DROP, b"100\n"),
    (
        "udp_address_in_use",
        ADDRESS_IN_USE,
        b"in-use UdpSocket.bind address already in use\nok\n",
    ),
    (
        "udp_matrix",
        MATRIX,
        b"empty 0 false true 99\nshort 3 false 1 3 99\ncut 4 true 1 4\nnext 2 false 42 42 99\n\
invalid UdpSocket.receiveFrom receive buffer is empty\nkept 3 false 1 3 99\nok\n",
    ),
    (
        "udp_boundary",
        BOUNDARY,
        b"max 65507 false 7 0\ninvalid UdpSocket.sendTo datagram too large\nmarker 1 false 5 7\nok\n",
    ),
    (
        "udp_destinations",
        DESTINATIONS,
        b"invalid UdpSocket.sendTo destination port is 0\ninvalid UdpSocket.sendTo invalid argument\n\
closed port accepted\nok\n",
    ),
];

const LIFECYCLE: &str = r#"
fun lifecycle(): Result<Unit, NetError> {
    val socket = UdpSocket.bind(loopback())?
    val addr = socket.localAddr()?
    println("${addr.ip == IpAddr.V4(127u, 0u, 0u, 1u)} ${addr.port.toInt() != 0}")
    socket.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(lifecycle()))
}
"#;

const SCOPE_DROP: &str = r#"
fun pair(): Result<Unit, NetError> {
    val a = UdpSocket.bind(loopback())?
    val b = UdpSocket.bind(loopback())?
    val addr = b.localAddr()?
    return Ok(done())
}

fun main(): Unit {
    var ok = 0
    var round = 0
    while (round < 100) {
        val r = pair()
        if (r is Ok) { ok = ok + 1 }
        round = round + 1
    }
    println("${ok}")
}
"#;

const ADDRESS_IN_USE: &str = r#"
fun again(addr: SocketAddr): Result<Unit, NetError> {
    val second = UdpSocket.bind(addr)?
    return Ok(done())
}

fun twice(): Result<Unit, NetError> {
    val first = UdpSocket.bind(loopback())?
    val addr = first.localAddr()?
    println(report(again(addr)))
    first.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(twice()))
}
"#;

const MATRIX: &str = r#"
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
"#;

const BOUNDARY: &str = r#"
fun boundary(): Result<Unit, NetError> {
    val sender = UdpSocket.bind(loopback())?
    val receiver = UdpSocket.bind(loopback())?
    val to = receiver.localAddr()?
    sender.sendTo(Array<UByte>(65507, { index -> 7u }), to)?
    var buffer = Array<UByte>(65536, { index -> 0u })
    val max = receiver.receiveFrom(&buffer)?
    println("max ${max.count} ${max.truncated} ${buffer[65506]} ${buffer[65507]}")
    println(report(sender.sendTo(Array<UByte>(65508, { index -> 7u }), to)))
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
"#;

const DESTINATIONS: &str = r#"
fun destinations(): Result<Unit, NetError> {
    val socket = UdpSocket.bind(loopback())?
    val bytes = counting(3)
    println(report(socket.sendTo(bytes, SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u))))
    println(report(socket.sendTo(bytes, SocketAddr(IpAddr.V6(0u, 0u, 0u, 0u, 0u, 0u, 0u, 1u), 9u))))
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
"#;
