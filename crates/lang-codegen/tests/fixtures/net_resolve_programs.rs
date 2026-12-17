//! SPEC-1032：NET3 主机名解析程序文本与期望 stdout，供两处共用：
//! `lang-codegen` 的 sanitizer IR 导出（`src/native_sanitizer_tests/conformance/net_resolve.rs`）与
//! `lang-cli` 的 macOS `leaks` 检查（`tests/native_cli/net_resolve_leaks.rs`）。
//!
//! 只依赖两宿主都成立的解析结果：数字字符串（宿主直接转换、不查询 DNS）与 `localhost` 含 127.0.0.1；
//! `.invalid` 名字只断言失败（沙箱与 CI 的 DNS 可能报 HostNotFound 或 Other）。覆盖宿主成功（
//! `freeaddrinfo` 路径）、宿主失败、标准库校验拒绝（不调用宿主）与 connectHost 的成功、全部失败。
//! 输出不含随机端口；两个入口都适用。

pub(crate) const PRELUDE: &str = r#"import koven.net.*

fun done(): Unit {}

fun kindName(error: NetError): String = when (error.kind) {
    NetErrorKind.InvalidInput -> "invalid"
    NetErrorKind.HostNotFound -> "not-found"
    NetErrorKind.Unsupported -> "unsupported"
    NetErrorKind.ConnectionRefused -> "refused"
    NetErrorKind.Other -> "other"
    else -> "unexpected"
}

fun report(r: Result<Unit, NetError>): String = when (r) {
    is Ok -> "ok"
    is Err -> kindName(r.error) + " " + r.error.operation + " " + r.error.description
}
"#;

pub(crate) const PROGRAMS: [(&str, &str, &[u8]); 5] = [
    (
        "resolve_numeric",
        NUMERIC,
        b"1 127.0.0.1:80\n1 [::1]:443\n1 0.0.0.0:0\nok\n",
    ),
    ("resolve_localhost", LOCALHOST, b"true true\n100\nok\n"),
    (
        "resolve_rejects",
        REJECTS,
        b"invalid SocketAddr.resolve host name is empty\n\
invalid SocketAddr.resolve host name contains NUL\n\
invalid SocketAddr.resolve host name is not ASCII\n\
invalid SocketAddr.resolve host name starts with a bracket\n\
invalid SocketAddr.resolve host name is longer than 253 bytes\n\
invalid TcpStream.connectHost host name is empty true\nok\n",
    ),
    ("resolve_unknown", UNKNOWN, b"failed true\nok\n"),
    (
        "resolve_connect_host",
        CONNECT_HOST,
        b"ok ok\nrefused true\nok\n",
    ),
];

const NUMERIC: &str = r#"
fun first(host: String, port: UShort): Result<Unit, NetError> {
    val addrs = SocketAddr.resolve(host, port)?
    println("${addrs.size} ${addrs[0]}")
    return Ok(done())
}

fun all(): Result<Unit, NetError> {
    first("127.0.0.1", 80u)?
    first("::1", 443u)?
    first("0.0.0.0", 0u)?
    return Ok(done())
}

fun main(): Unit {
    println(report(all()))
}
"#;

const LOCALHOST: &str = r#"
fun loopback(): SocketAddr = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 8080u)

fun check(): Result<Unit, NetError> {
    val addrs = SocketAddr.resolve("localhost", 8080u)?
    var found = false
    var ports = true
    for (addr in addrs) {
        if (addr == loopback()) { found = true }
        if (addr.port.toInt() != 8080) { ports = false }
    }
    println("${found} ${ports}")
    var rounds = 0
    while (rounds < 100) {
        val again = SocketAddr.resolve("localhost", 1u)?
        if (again.size > 0) { rounds = rounds + 1 }
    }
    println("${rounds}")
    return Ok(done())
}

fun main(): Unit {
    println(report(check()))
}
"#;

const REJECTS: &str = r#"
fun resolved(host: String): Result<Unit, NetError> {
    val addrs = SocketAddr.resolve(host, 80u)?
    println("resolved ${addrs.size}")
    return Ok(done())
}

fun connected(host: String): Result<Unit, NetError> {
    val stream = TcpStream.connectHost(host, 80u)?
    stream.close()?
    return Ok(done())
}

fun noEndpoint(error: NetError): Boolean {
    val at = error.endpoint
    return at == null
}

fun endpointIsNull(r: Result<Unit, NetError>): Boolean = when (r) {
    is Ok -> false
    is Err -> noEndpoint(r.error)
}

fun repeat(count: Int): String {
    var text = ""
    var index = 0
    while (index < count) {
        text = text + "a"
        index = index + 1
    }
    return text
}

fun main(): Unit {
    println(report(resolved("")))
    println(report(resolved("local\0host")))
    println(report(resolved("bücher.example")))
    println(report(resolved("[::1]")))
    println(report(resolved(repeat(254))))
    val c = connected("")
    println(report(c) + " " + "${endpointIsNull(c)}")
    println(report(Ok(done())))
}
"#;

const UNKNOWN: &str = r#"
fun failed(error: NetError): String {
    val at = error.endpoint
    val kind = kindName(error)
    if (kind == "not-found" || kind == "other") {
        return "failed " + "${at == null}"
    }
    return "unexpected " + error.description
}

fun lookup(): Result<Unit, NetError> {
    val addrs = SocketAddr.resolve("koven-net3-no-such-host.invalid", 80u)?
    println("resolved ${addrs.size}")
    return Ok(done())
}

fun main(): Unit {
    val r = lookup()
    when (r) {
        is Ok -> println("resolved")
        is Err -> println(failed(r.error))
    }
    println(report(Ok(done())))
}
"#;

const CONNECT_HOST: &str = r#"
fun loopback(): SocketAddr = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u)

fun sameEndpoint(error: NetError, addr: SocketAddr): Boolean {
    val at = error.endpoint
    if (at == null) { return false }
    return at == addr
}

fun connectBoth(): Result<SocketAddr, NetError> {
    val listener = TcpListener.bind(loopback())?
    val bound = listener.localAddr()?
    val numeric = TcpStream.connectHost("127.0.0.1", bound.port)?
    val named = TcpStream.connectHost("localhost", bound.port)?
    val one = listener.accept()?
    val two = listener.accept()?
    println("ok ok")
    numeric.close()?
    named.close()?
    one.close()?
    two.close()?
    listener.close()?
    return Ok(bound)
}

fun attemptAt(port: UShort): Result<Unit, NetError> {
    val stream = TcpStream.connectHost("127.0.0.1", port)?
    stream.close()?
    return Ok(done())
}

fun refusedAt(addr: SocketAddr): String {
    val r = attemptAt(addr.port)
    return when (r) {
        is Ok -> "connected"
        is Err -> kindName(r.error) + " " + "${sameEndpoint(r.error, addr)}"
    }
}

fun main(): Unit {
    val r = connectBoth()
    when (r) {
        is Ok -> {
            println(refusedAt(r.success))
            println(report(Ok(done())))
        }
        is Err -> println(report(Err(r.error)))
    }
}
"#;
