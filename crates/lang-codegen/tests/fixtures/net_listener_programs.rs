//! SPEC-0927：NET0 `TcpListener` 程序文本与期望 stdout，供三处共用：
//! `lang-codegen` 的 sanitizer IR 导出（`src/native_sanitizer_tests/conformance/net_listener.rs`）、
//! `lang-cli` 的 macOS `leaks` 检查（`tests/native_cli/net_listener_leaks.rs`）与端到端测试
//! （`tests/native_cli/net_listener.rs`，其中 `net0_bind_error_propagates` 另在低 `RLIMIT_NOFILE` 下运行）。
//!
//! 覆盖 NET0 的全部所有权路径：bind、两次 `localAddr`、显式 close 与作用域结束关闭（100 轮）；bind 失败
//! 经 `?` 传播到调用方（`AddressInUse`、operation 与 endpoint）而未发布的描述符被关闭（100 轮）；
//! 显式 close 后在同一地址重新 bind（64 轮）；条件关闭与词法 drop 在同一端口上交替。
//! 输出不含随机端口；两个入口都适用。

pub(crate) const PRELUDE: &str = r#"import koven.net.*

fun done(): Unit {}

fun loopback(): SocketAddr = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u)

fun kindName(error: NetError): String = when (error.kind) {
    NetErrorKind.AddressInUse -> "in-use"
    NetErrorKind.Other -> "other"
    else -> "unexpected"
}

fun report(r: Result<Unit, NetError>): String = when (r) {
    is Ok -> "ok"
    is Err -> kindName(r.error) + " " + r.error.operation + " " + r.error.description
}
"#;

pub(crate) const PROGRAMS: [(&str, &str, &[u8]); 4] = [
    ("net0_bind_close", BIND_CLOSE, b"true true true\nok\n100\n"),
    (
        "net0_bind_error_propagates",
        BIND_ERROR,
        b"100\nin-use TcpListener.bind true address already in use\nok\n",
    ),
    ("net0_rebind", REBIND, b"64\n"),
    (
        "net0_conditional_close",
        CONDITIONAL,
        b"join\njoin\njoin\nok\n",
    ),
];

/// bind 回环端口 0、两次 `localAddr` 相同且端口非 0、显式 close 为 Ok；再 bind 100 轮由作用域结束关闭。
const BIND_CLOSE: &str = r#"
fun explicit(): Result<Unit, NetError> {
    val l = TcpListener.bind(loopback())?
    val a = l.localAddr()?
    val b = l.localAddr()?
    println("${a == b} ${a.port.toInt() != 0} ${a.ip == IpAddr.V4(127u, 0u, 0u, 1u)}")
    return l.close()
}

fun scoped(): Int {
    var bound = 0
    var round = 0
    while (round < 100) {
        val r = TcpListener.bind(loopback())
        if (r is Ok) {
            bound = bound + 1
        }
        round = round + 1
    }
    return bound
}

fun main(): Unit {
    println(report(explicit()))
    println("${scoped()}")
}
"#;

/// 一个 listener 占住端口；`reopen` 以 `TcpListener.bind(addr)?` 把 `AddressInUse` 传播给调用方 100 轮，
/// 最后一次打印 kind、operation、endpoint 是否为该地址与描述。未发布的描述符泄漏会在低描述符上限下
/// 以 EMFILE（Other）出现。
const BIND_ERROR: &str = r#"
fun reopen(addr: SocketAddr): Result<SocketAddr, NetError> {
    val again = TcpListener.bind(addr)?
    return again.localAddr()
}

fun endpointIs(error: NetError, addr: SocketAddr): Boolean {
    val at = error.endpoint
    if (at == null) { return false }
    return at == addr
}

fun describe(error: NetError, addr: SocketAddr): String =
    kindName(error) + " " + error.operation + " " + "${endpointIs(error, addr)}" + " " + error.description

fun propagate(): Result<Unit, NetError> {
    val held = TcpListener.bind(loopback())?
    val addr = held.localAddr()?
    var inUse = 0
    var round = 0
    while (round < 100) {
        val r = reopen(addr)
        if (r is Err) {
            if (kindName(r.error) == "in-use") { inUse = inUse + 1 }
        }
        round = round + 1
    }
    println("${inUse}")
    val last = reopen(addr)
    when (last) {
        is Ok -> println("unexpected success")
        is Err -> println(describe(last.error, addr))
    }
    return held.close()
}

fun main(): Unit {
    println(report(propagate()))
}
"#;

/// 显式 close 后在同一地址重新 bind 得到新 owner，其 `localAddr` 等于原地址；64 轮。
const REBIND: &str = r#"
fun round(): Result<Boolean, NetError> {
    val l = TcpListener.bind(loopback())?
    val addr = l.localAddr()?
    l.close()?
    val again = TcpListener.bind(addr)?
    val same = again.localAddr()? == addr
    again.close()?
    return Ok(same)
}

fun main(): Unit {
    var ok = 0
    var index = 0
    while (index < 64) {
        val r = round()
        if (r is Ok && r.success) {
            ok = ok + 1
        }
        index = index + 1
    }
    println("${ok}")
}
"#;

/// 同一端口上交替显式 close 与作用域结束关闭：任一路径漏关都会让下一次 bind 报 `AddressInUse`。
const CONDITIONAL: &str = r#"
fun work(addr: SocketAddr, closeNow: Boolean): Result<Unit, NetError> {
    val listener = TcpListener.bind(addr)?
    if (closeNow) { listener.close()? }
    return Ok(println("join"))
}

fun pick(): Result<SocketAddr, NetError> {
    val first = TcpListener.bind(loopback())?
    val addr = first.localAddr()?
    first.close()?
    return Ok(addr)
}

fun alternate(): Result<Unit, NetError> {
    val addr = pick()?
    work(addr, true)?
    work(addr, false)?
    work(addr, true)?
    return Ok(done())
}

fun main(): Unit {
    println(report(alternate()))
}
"#;
