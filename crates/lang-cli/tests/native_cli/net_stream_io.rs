//! NET1 第 2 步：`TcpStream.read`、`write`、`writeAll`、`shutdownWrite`、`localAddr`、`peerAddr`
//! 在真实回环 socket 上的行为（Guide v0.87，SPEC-0971）。
//!
//! 单线程程序里收发双方都在同一进程：先写后读，数据量远小于 socket 缓冲区。大块 `writeAll` 由
//! 测试进程的线程作为对端并发读，校验内容与总量。不以两次 send 推断两次 read：精确长度用循环累计。
use std::{
    ffi::OsStr,
    io::Read,
    net::TcpListener as HostListener,
    os::{fd::AsRawFd, unix::process::CommandExt},
    process::{Command, Output},
    thread,
};

use super::{TestDirectory, assert_both_native_entries, run};

const PRELUDE: &str = r#"
import koven.net.*

fun done(): Unit {}

fun loopback(): SocketAddr = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u)

fun filled(size: Int): Array<UByte> = Array<UByte>(size, { index -> 255u })
"#;

#[test]
fn bytes_written_by_one_side_are_read_by_the_other_on_both_entries() {
    // 客户端写 4 字节，服务端单次读入 8 字节数组：n 在 1..=4，前 n 字节为数据，其后哨兵不变；
    // 余下字节循环读完。服务端再用 writeAll 回写，客户端累计读到 2 字节。
    assert_both_native_entries(
        &format!(
            "{PRELUDE}{}",
            r#"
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
"#
        ),
        b"exchanged\nok\n",
    );
}

#[test]
fn shutdown_write_gives_the_peer_eof_and_keeps_the_reverse_direction_on_both_entries() {
    // 客户端发 3 字节后 shutdownWrite：服务端读尽 3 字节后读到 0；反向回写仍成功；
    // 客户端此后发送非空数据得到 Err，不因 SIGPIPE 终止进程。
    assert_both_native_entries(
        &format!(
            "{PRELUDE}{}",
            r#"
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
"#
        ),
        b"3\n1\nwrite refused\nok\n",
    );
}

#[test]
fn empty_arrays_return_zero_without_touching_the_host_on_both_entries() {
    // 无数据可读时空数组读立即返回 0（若调用了宿主 recv 会阻塞）；空写与空全写同样不调用宿主。
    assert_both_native_entries(
        &format!(
            "{PRELUDE}{}",
            r#"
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
"#
        ),
        b"0 0\ndata intact\nok\n",
    );
}

#[test]
fn local_and_peer_addresses_match_across_the_connection_on_both_entries() {
    // 客户端的对端是监听地址；服务端的对端端口等于客户端本端端口，反之亦然。
    assert_both_native_entries(
        &format!(
            "{PRELUDE}{}",
            r#"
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
"#
        ),
        b"match\nok\n",
    );
}

/// 构建单文件程序并以默认 SIGPIPE 处置运行（测试进程本身忽略 SIGPIPE，子进程会继承忽略）。
fn run_with_default_sigpipe(source_text: &str) -> Output {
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
    // SAFETY: signal is async-signal-safe and only touches the child process.
    unsafe {
        command.pre_exec(|| {
            if libc::signal(libc::SIGPIPE, libc::SIG_DFL) == libc::SIG_ERR {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    command.output().expect("program must start")
}

#[test]
fn writes_after_the_peer_closes_fail_without_sigpipe() {
    // 默认 SIGPIPE 处置下：对端关闭后反复写，最终得到普通 Err，进程正常退出。connect 得到的流与
    // accept 得到的流各验证一次。
    let output = run_with_default_sigpipe(&format!(
        "{PRELUDE}{}",
        r#"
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
    val a = clientSide()
    if (a is Err) { println("setup failed") }
    val b = serverSide()
    if (b is Err) { println("setup failed") }
}
"#
    ));
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(output.stdout, b"err\nerr\n", "{output:?}");
}

#[test]
fn writing_after_shutdown_write_reports_broken_pipe_on_both_entries() {
    // 本端关写后再发非空数据：宿主报 EPIPE，公开为 BrokenPipe，operation 为发起的接口。
    assert_both_native_entries(
        &format!(
            "{PRELUDE}{}",
            r#"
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

fun main(): Unit {
    val r = closedWriter()
    if (r is Ok) { println("ok") } else { println("err") }
}
"#
        ),
        b"broken-pipe TcpStream.write\nbroken-pipe TcpStream.writeAll\nok\n",
    );
}

#[test]
fn a_reset_from_the_peer_reports_connection_reset() {
    // 测试进程作对端：accept 后以 SO_LINGER(1, 0) 关闭，宿主发 RST；程序的阻塞 read 得到 ECONNRESET，
    // 公开为 ConnectionReset，不当作 EOF。
    let host = HostListener::bind("127.0.0.1:0").expect("host loopback must be available");
    let port = host.local_addr().unwrap().port();
    let resetter = thread::spawn(move || {
        let (stream, _) = host.accept().expect("program must connect");
        let linger = libc::linger {
            l_onoff: 1,
            l_linger: 0,
        };
        // SAFETY: the descriptor is owned by `stream` and outlives this call.
        let status = unsafe {
            libc::setsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_LINGER,
                (&raw const linger).cast(),
                std::mem::size_of::<libc::linger>() as libc::socklen_t,
            )
        };
        assert_eq!(status, 0, "{}", std::io::Error::last_os_error());
        drop(stream);
    });
    let output = run_with_default_sigpipe(
        &format!(
            "{PRELUDE}{}",
            r#"
fun kindName(error: NetError): String = when (error.kind) {
    NetErrorKind.ConnectionReset -> "reset"
    else -> "unexpected"
}

fun describe(error: NetError): String = kindName(error) + " " + error.operation

fun receive(): Result<Unit, NetError> {
    val stream = TcpStream.connect(SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), PORTu))?
    var buffer = filled(16)
    val r = stream.read(&buffer)
    when (r) {
        is Ok -> println("read ok")
        is Err -> println(describe(r.error))
    }
    return Ok(done())
}

fun main(): Unit {
    val r = receive()
    if (r is Ok) { println("ok") } else { println("err") }
}
"#
        )
        .replace("PORT", &port.to_string()),
    );
    resetter.join().expect("resetter thread");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(output.stdout, b"reset TcpStream.read\nok\n", "{output:?}");
}

#[test]
fn write_all_delivers_a_large_block_to_a_concurrent_reader() {
    // 4 MiB 远超回环 socket 缓冲区：writeAll 必须循环推进剩余后缀。测试进程的线程并发读到 EOF，
    // 校验总量与逐字节内容（index % 251）。
    const SIZE: usize = 4 * 1024 * 1024;
    let host = HostListener::bind("127.0.0.1:0").expect("host loopback must be available");
    let port = host.local_addr().unwrap().port();
    let reader = thread::spawn(move || {
        let (mut stream, _) = host.accept().expect("program must connect");
        let mut received = Vec::with_capacity(SIZE);
        stream.read_to_end(&mut received).expect("read to EOF");
        received
    });
    let source_text = format!(
        "{PRELUDE}{}",
        r#"
fun send(): Result<Unit, NetError> {
    val stream = TcpStream.connect(SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), PORTu))?
    val block = Array<UByte>(SIZE, { index -> (index % 251).toUByte() })
    stream.writeAll(block)?
    stream.shutdownWrite()?
    return Ok(done())
}

fun main(): Unit {
    val r = send()
    if (r is Ok) { println("sent") } else { println("err") }
}
"#
    )
    .replace("PORT", &port.to_string())
    .replace("SIZE", &SIZE.to_string());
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
    let output = Command::new(&executable)
        .output()
        .expect("program must start");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(output.stdout, b"sent\n", "{output:?}");
    let received = reader.join().expect("reader thread");
    assert_eq!(received.len(), SIZE);
    assert!(
        received
            .iter()
            .enumerate()
            .all(|(index, &byte)| byte == (index % 251) as u8),
        "received bytes must match the block"
    );
}
