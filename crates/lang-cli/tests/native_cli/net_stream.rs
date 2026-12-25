//! NET1 第 1 步：`TcpStream.connect`、`TcpListener.accept` 与 `TcpStream.close` 在真实宿主 socket 上的
//! 回环握手、失败分类与描述符释放（Guide v0.87，SPEC-0971）。
//!
//! 程序按 NET1 的真实写法：`?` 取出 owner，显式 close 或由作用域结束关闭。描述符泄漏用低
//! `RLIMIT_NOFILE` 观察：若 accept、connect 失败路径或 drop 漏关描述符，循环会在几十次内遇到
//! EMFILE。条件关闭只覆盖 #855 已支持的形状（函数内只有一个资源、if 前后无 `val` 声明）。
use std::{
    ffi::OsStr,
    net::TcpListener as HostListener,
    os::unix::process::CommandExt,
    process::{Command, Output},
};

use super::{TestDirectory, assert_both_native_entries, run};

/// 低于循环里打开的描述符总数；stdin/stdout/stderr 之外只够少量同时打开的 socket。
const DESCRIPTOR_LIMIT: u64 = 32;

/// 构建单文件程序并在 `RLIMIT_NOFILE = DESCRIPTOR_LIMIT` 下运行。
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
                rlim_cur: DESCRIPTOR_LIMIT as libc::rlim_t,
                rlim_max: DESCRIPTOR_LIMIT as libc::rlim_t,
            };
            if libc::setrlimit(libc::RLIMIT_NOFILE, &limit) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    command.output().expect("program must start")
}

/// 宿主分配一个当前空闲的回环端口；返回后端口立即释放，没有监听者。
fn free_port() -> u16 {
    HostListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .expect("host loopback must be available")
        .port()
}

const PRELUDE: &str = r#"
import koven.net.*

fun done(): Unit {}

fun loopback(): SocketAddr = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u)
"#;

#[test]
fn connect_accept_and_close_each_owner_on_both_entries() {
    // 监听器先于两个流关闭：已接受的流各自持有 token，不受监听器关闭影响。
    assert_both_native_entries(
        &format!(
            "{PRELUDE}{}",
            r#"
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
"#
        ),
        b"ok\n",
    );
}

#[test]
fn streams_dropped_at_scope_end_release_their_descriptors() {
    // 每轮打开监听器、客户端、服务端三个描述符，全部由作用域结束关闭。
    let output = run_with_descriptor_limit(&format!(
        "{PRELUDE}{}",
        r#"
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
"#
    ));
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(output.stdout, b"100\n", "{output:?}");
}

#[test]
fn refused_connect_reports_connection_refused_and_closes_its_socket() {
    let port = free_port();
    let output = run_with_descriptor_limit(&format!(
        r#"
import koven.net.*

fun kindName(error: NetError): String = when (error.kind) {{
    NetErrorKind.ConnectionRefused -> "refused"
    else -> "unexpected"
}}

fun main(): Unit {{
    val addr = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), {port}u)
    var refused = 0
    var round = 0
    while (round < 100) {{
        val r = TcpStream.connect(addr)
        when (r) {{
            is Ok -> println("unexpected success")
            is Err -> if (kindName(r.error) == "refused") {{ refused = refused + 1 }}
        }}
        round = round + 1
    }}
    println("${{refused}}")
    val last = TcpStream.connect(addr)
    when (last) {{
        is Ok -> println("unexpected success")
        is Err -> println("${{last.error}}")
    }}
}}
"#
    ));
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let expected = format!("100\nTcpStream.connect 127.0.0.1:{port}: connection refused\n");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        expected,
        "{output:?}"
    );
}

#[test]
fn accept_in_a_loop_with_explicit_close_on_both_entries() {
    assert_both_native_entries(
        &format!(
            "{PRELUDE}{}",
            r#"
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
"#
        ),
        b"3\n",
    );
}

#[test]
fn accept_through_a_borrowed_listener_and_return_a_stream() {
    // accept 只共享借用监听器；connect 得到的流按值从函数返回。
    assert_both_native_entries(
        &format!(
            "{PRELUDE}{}",
            r#"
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
"#
        ),
        b"ok\n",
    );
}

#[test]
fn early_return_and_conditional_close_release_every_stream() {
    // 两种 #855 已支持的条件形状：提前返回时活着的流由析构关闭；函数内唯一的流按条件显式关闭，
    // 另一条路径由析构关闭。各 100 轮，任何泄漏都会触到描述符上限。
    let output = run_with_descriptor_limit(&format!(
        "{PRELUDE}{}",
        r#"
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

// 不插值 NetError：同一 unit 里对 Display 值的插值会让条件资源证明整体回退（已整理给 C1 线）。
fun main(): Unit {
    val r = rounds()
    when (r) {
        is Ok -> println("${r.success}")
        is Err -> println("err")
    }
}
"#
    ));
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(output.stdout, b"100\n", "{output:?}");
}

#[test]
fn accept_read_loop_uses_actual_continue_and_break_edges_on_both_entries() {
    // One byte, already written before each read. A fresh client/server pair is
    // live in each round; continue consumes only server explicitly, while break
    // retains both fresh owners for lexical cleanup. The listener survives until
    // the post-loop close. Different outputs distinguish all three edges.
    assert_both_native_entries(
        &format!(
            "{PRELUDE}{}",
            r#"
fun serve(): Result<Int, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    var served = 0
    var round = 0
    while (round < 4) {
        round = round + 1
        val client = TcpStream.connect(addr)?
        val server = listener.accept()?
        client.writeAll(arrayOf<UByte>(13u))?
        var buffer = arrayOf<UByte>(0u)
        val count = server.read(&buffer)?
        if (count == 1 && buffer[0] == 13u) {
            served = served + 1
            println("read ${round}")
        } else {
            println("bad read")
        }
        if (round == 2) {
            server.close()?
            continue
        }
        if (round == 3) { break }
        println("tail ${round}")
    }
    listener.close()?
    return Ok(served)
}

fun main(): Unit {
    val r = serve()
    when (r) {
        is Ok -> println("served ${r.success}")
        is Err -> println("err")
    }
}
"#
        ),
        b"read 1\ntail 1\nread 2\nread 3\nserved 3\n",
    );
}

#[test]
fn accept_read_loop_propagates_write_error_before_later_effects_on_both_entries() {
    // NET1 failure without a timeout, range overload, fault injector, or an
    // external peer: after a successful one-byte read, the write side shuts down.
    // The nonempty writeAll must return Err, and ? must exit the enclosing
    // function, not just the arm or iteration. The successful run is a control.
    assert_both_native_entries(
        &format!(
            "{PRELUDE}{}",
            r#"
fun serve(fail: Boolean): Result<Int, NetError> {
    val listener = TcpListener.bind(loopback())?
    val addr = listener.localAddr()?
    var round = 0
    while (round < 2) {
        round = round + 1
        val client = TcpStream.connect(addr)?
        val server = listener.accept()?
        client.writeAll(arrayOf<UByte>(13u))?
        var buffer = arrayOf<UByte>(0u)
        val count = server.read(&buffer)?
        if (count == 1 && buffer[0] == 13u) {
            println("read ${round}")
        } else {
            println("bad read")
        }
        if (fail && round == 2) {
            client.shutdownWrite()?
            client.writeAll(arrayOf<UByte>(7u))?
            println("unexpected write")
        }
        println("tail ${round}")
    }
    println("complete")
    return Ok(round)
}

fun describe(error: NetError): String = "err " + error.operation

fun show(r: Result<Int, NetError>): Unit {
    when (r) {
        is Ok -> println("served ${r.success}")
        is Err -> println(describe(r.error))
    }
}

fun main(): Unit {
    show(serve(false))
    show(serve(true))
}
"#
        ),
        b"read 1\ntail 1\nread 2\ntail 2\ncomplete\nserved 2\nread 1\ntail 1\nread 2\nerr TcpStream.writeAll\n",
    );
}
