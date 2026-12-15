//! SPEC-0971：NET1 `TcpStream` 回环程序导出 ASan／LSan 输入（与 NET0 `net_listener` 同一导出器）。
//!
//! 程序取自 `lang-cli` 的 `net_stream`／`net_stream_io` 测试中不需要宿主对端的部分：握手与关闭、
//! 作用域结束释放、拒绝连接、借用监听器、提前返回与条件关闭、收发、半关闭、空数组、端点、
//! 对端关闭后写与关写后写。拒绝连接改为先 bind 再关闭得到空闲端口，输出不含随机端口；`BrokenPipe` 与对端关闭后写
//! 合为一个程序。
//! 需要宿主对端的 RST 与大块 `writeAll` 不在此列。
use super::{ExportKind, PathBuf, TestDirectory, export_unit_ir, fs};

#[test]
fn net_stream_programs_export_verified_sanitizer_ir() {
    let temporary = TestDirectory::create();
    let directory = std::env::var_os("KOVEN_SANITIZER_NET_STREAM_ARTIFACTS")
        .map_or_else(|| temporary.join("net-stream"), PathBuf::from);
    fs::create_dir(&directory).expect("net stream sanitizer export directory must be new");
    for (name, body, expected) in PROGRAMS {
        let source = format!("{PRELUDE}{body}");
        let project = format!("package app\n{source}");
        let modes = [
            ("single", "single", "main.ko", source.as_str()),
            ("project", "src", "app/main.ko", project.as_str()),
        ];
        // 条件关闭在 CLI 测试里只走单文件入口（prepared-resource 重试）；项目入口的资源准入另有
        // 条件，导出器不猜测，只导出与 CLI 测试相同的入口。
        let modes = if name == SINGLE_ENTRY_ONLY {
            &modes[..1]
        } else {
            &modes[..]
        };
        for &(mode, root, path, text) in modes {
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

fun filled(size: Int): Array<UByte> = Array<UByte>(size, { index -> 255u })
"#;

const SINGLE_ENTRY_ONLY: &str = "stream_conditional_close";

const PROGRAMS: [(&str, &str, &[u8]); 11] = [
    ("stream_handshake", HANDSHAKE, b"ok\n"),
    ("stream_scope_drop", SCOPE_DROP, b"100\n"),
    ("stream_refused", REFUSED, b"100\nTcpStream.connect\n"),
    ("stream_accept_loop", ACCEPT_LOOP, b"3\n"),
    ("stream_borrowed_listener", BORROWED_LISTENER, b"ok\n"),
    ("stream_conditional_close", CONDITIONAL_CLOSE, b"100\n"),
    ("stream_exchange", EXCHANGE, b"exchanged\nok\n"),
    (
        "stream_half_close",
        HALF_CLOSE,
        b"3\n1\nwrite refused\nok\n",
    ),
    ("stream_empties", EMPTIES, b"0 0\ndata intact\nok\n"),
    ("stream_addresses", ADDRESSES, b"match\nok\n"),
    (
        "stream_broken_pipe",
        BROKEN_PIPE,
        b"broken-pipe TcpStream.write\nbroken-pipe TcpStream.writeAll\nok\nerr\nerr\n",
    ),
];

const HANDSHAKE: &str = r#"
fun handshake(): Result<Unit, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    val client = TcpStream.connect(addr)?
    val server = listener.accept()?
    listener.close()?
    client.close()?
    server.close()?
    return Ok(done())
}

fun main(): Unit {
    val r = handshake()
    if (r is Ok) { println("ok") } else { println("err") }
}
"#;

const SCOPE_DROP: &str = r#"
fun handshake(): Result<Unit, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    val client = TcpStream.connect(addr)?
    val server = listener.accept()?
    return Ok(done())
}

fun main(): Unit {
    var ok = 0
    var round = 0
    while (round < 100) {
        val r = handshake()
        if (r is Ok) { ok = ok + 1 }
        round = round + 1
    }
    println("${ok}")
}
"#;

const REFUSED: &str = r#"
fun kindName(error: NetError): String = when (error.kind) {
    NetErrorKind.ConnectionRefused -> "refused"
    else -> "unexpected"
}

fun errorText(error: NetError): String = "${error}"

fun operationOf(error: NetError): String = "" + error.operation

fun closedPort(): Result<UShort, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    listener.close()?
    return Ok(addr.port)
}

fun main(): Unit {
    val closed = closedPort()
    var port: UShort = 0u
    when (closed) {
        is Ok -> port = closed.success
        is Err -> println("setup failed")
    }
    val addr = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), port)
    var refused = 0
    var round = 0
    while (round < 100) {
        val r = TcpStream.connect(addr)
        when (r) {
            is Ok -> println("unexpected success")
            is Err -> if (kindName(r.error) == "refused") { refused = refused + 1 }
        }
        round = round + 1
    }
    println("${refused}")
    val last = TcpStream.connect(addr)
    when (last) {
        is Ok -> println("unexpected success")
        is Err -> if (errorText(last.error) != "") println(operationOf(last.error)) else println("empty")
    }
}
"#;

const ACCEPT_LOOP: &str = r#"
fun serve(rounds: Int): Result<Int, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    var served = 0
    while (served < rounds) {
        val client = TcpStream.connect(addr)?
        val server = listener.accept()?
        server.close()?
        client.close()?
        served = served + 1
    }
    return Ok(served)
}

fun main(): Unit {
    val r = serve(3)
    when (r) {
        is Ok -> println("${r.success}")
        is Err -> println("err")
    }
}
"#;

const BORROWED_LISTENER: &str = r#"
fun open(addr: SocketAddr): Result<TcpStream, NetError> {
    val client = TcpStream.connect(addr)?
    return Ok(client)
}

fun serveOnce(listener: TcpListener): Result<Unit, NetError> {
    val server = listener.accept()?
    return server.close()
}

fun session(): Result<Unit, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    val client = open(addr)?
    serveOnce(listener)?
    val again = open(addr)?
    serveOnce(listener)?
    client.close()?
    again.close()?
    return listener.close()
}

fun main(): Unit {
    val r = session()
    if (r is Ok) { println("ok") } else { println("err") }
}
"#;

const CONDITIONAL_CLOSE: &str = r#"
fun leaveEarly(listener: TcpListener, early: Boolean): Result<Unit, NetError> {
    val addr = listener.localAddr()?
    val client = TcpStream.connect(addr)?
    if (early) {
        return Ok(done())
    }
    return client.close()
}

fun maybeClose(addr: SocketAddr, closeNow: Boolean): Result<Unit, NetError> {
    val client = TcpStream.connect(addr)?
    if (closeNow) {
        client.close()?
    }
    return Ok(done())
}

fun rounds(): Result<Int, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    var round = 0
    while (round < 100) {
        leaveEarly(listener, round % 2 == 0)?
        val first = listener.accept()?
        maybeClose(addr, round % 2 == 1)?
        val second = listener.accept()?
        round = round + 1
    }
    return Ok(round)
}

fun main(): Unit {
    val r = rounds()
    when (r) {
        is Ok -> println("${r.success}")
        is Err -> println("err")
    }
}
"#;

const EXCHANGE: &str = r#"
fun exchange(): Result<Unit, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    val client = TcpStream.connect(addr)?
    val server = listener.accept()?
    val ping = arrayOf<UByte>(112u, 105u, 110u, 103u)
    val sent = client.write(ping)?
    var first = filled(8)
    val n = server.read(&first)?
    var ok = n >= 1 && n <= sent && sent == 4
    var index = 0
    while (index < 8) {
        if (index < n) {
            if (first[index] != ping[index]) { ok = false }
        } else {
            if (first[index] != 255u) { ok = false }
        }
        index = index + 1
    }
    var total = n
    while (total < 4) {
        var rest = filled(8)
        val more = server.read(&rest)?
        var at = 0
        while (at < more) {
            if (rest[at] != ping[total + at]) { ok = false }
            at = at + 1
        }
        total = total + more
        if (more == 0) { total = 4; ok = false }
    }
    server.writeAll(arrayOf<UByte>(111u, 107u))?
    var got = 0
    while (got < 2) {
        var reply = filled(2)
        val count = client.read(&reply)?
        if (count == 0) { got = 2; ok = false }
        got = got + count
    }
    if (ok) { println("exchanged") } else { println("mismatch") }
    return Ok(done())
}

fun main(): Unit {
    val r = exchange()
    if (r is Ok) { println("ok") } else { println("err") }
}
"#;

const HALF_CLOSE: &str = r#"
fun halfClose(): Result<Unit, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    val client = TcpStream.connect(addr)?
    val server = listener.accept()?
    client.writeAll(arrayOf<UByte>(1u, 2u, 3u))?
    client.shutdownWrite()?
    var total = 0
    var reading = true
    while (reading) {
        var chunk = filled(16)
        val n = server.read(&chunk)?
        if (n == 0) { reading = false }
        total = total + n
    }
    println("${total}")
    server.writeAll(arrayOf<UByte>(9u))?
    var back = filled(4)
    val got = client.read(&back)?
    println("${got}")
    val again = client.write(arrayOf<UByte>(7u))
    if (again is Ok) { println("wrote after shutdown") } else { println("write refused") }
    return Ok(done())
}

fun main(): Unit {
    val r = halfClose()
    if (r is Ok) { println("ok") } else { println("err") }
}
"#;

const EMPTIES: &str = r#"
fun empties(): Result<Unit, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    val client = TcpStream.connect(addr)?
    val server = listener.accept()?
    var empty = filled(0)
    val read = server.read(&empty)?
    val wrote = client.write(filled(0))?
    client.writeAll(filled(0))?
    println("${read} ${wrote}")
    client.writeAll(arrayOf<UByte>(5u))?
    var one = filled(1)
    val n = server.read(&one)?
    if (n == 1 && one[0] == 5u) { println("data intact") } else { println("data lost") }
    return Ok(done())
}

fun main(): Unit {
    val r = empties()
    if (r is Ok) { println("ok") } else { println("err") }
}
"#;

const ADDRESSES: &str = r#"
fun addresses(): Result<Unit, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    val client = TcpStream.connect(addr)?
    val server = listener.accept()?
    val clientLocal = client.localAddr()?
    val clientPeer = client.peerAddr()?
    val serverLocal = server.localAddr()?
    val serverPeer = server.peerAddr()?
    val same = clientPeer.port == addr.port && serverLocal.port == addr.port &&
        serverPeer.port == clientLocal.port && clientLocal.port != addr.port
    if (same) { println("match") } else { println("mismatch") }
    return Ok(done())
}

fun main(): Unit {
    val r = addresses()
    if (r is Ok) { println("ok") } else { println("err") }
}
"#;

/// 关写后写得到 `BrokenPipe`；对端关闭后反复写最终得到 `Err`（运行时须保持默认 SIGPIPE 处置）。
const BROKEN_PIPE: &str = r#"
fun kindName(error: NetError): String = when (error.kind) {
    NetErrorKind.BrokenPipe -> "broken-pipe"
    else -> "unexpected"
}

fun describe(error: NetError): String = kindName(error) + " " + error.operation

fun closedWriter(): Result<Unit, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    val client = TcpStream.connect(addr)?
    val server = listener.accept()?
    client.shutdownWrite()?
    val once = client.write(arrayOf<UByte>(1u))
    when (once) {
        is Ok -> println("unexpected success")
        is Err -> println(describe(once.error))
    }
    val all = client.writeAll(arrayOf<UByte>(1u, 2u))
    when (all) {
        is Ok -> println("unexpected success")
        is Err -> println(describe(all.error))
    }
    return Ok(done())
}

fun pour(stream: TcpStream): Unit {
    val chunk = filled(1024)
    var rounds = 0
    var failed = false
    while (rounds < 10000) {
        val r = stream.write(chunk)
        if (r is Err) {
            failed = true
            rounds = 10000
        }
        rounds = rounds + 1
    }
    if (failed) { println("err") } else { println("no error") }
}

fun clientSide(): Result<Unit, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    val client = TcpStream.connect(addr)?
    val server = listener.accept()?
    server.close()?
    pour(client)
    return Ok(done())
}

fun serverSide(): Result<Unit, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    val client = TcpStream.connect(addr)?
    val server = listener.accept()?
    client.close()?
    pour(server)
    return Ok(done())
}

fun main(): Unit {
    val r = closedWriter()
    if (r is Ok) { println("ok") } else { println("err") }
    val a = clientSide()
    if (a is Err) { println("setup failed") }
    val b = serverSide()
    if (b is Err) { println("setup failed") }
}
"#;
