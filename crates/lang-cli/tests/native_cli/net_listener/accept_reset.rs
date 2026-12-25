//! SPEC-1335：对端在 accept 之前已重置的连接仍由 accept 交付，重置由随后的读写报告（Guide 13）。
//!
//! 否则远端只要连接后发 RST，就能让服务端的 `accept()?` 循环退出。
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream as HostStream,
    os::{fd::AsRawFd, unix::process::CommandExt},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use super::{TestDirectory, build_both_entries};

/// 每种 accept 形态各取两条已重置的连接：一条先读后写，一条直接写。
const PROGRAM: &str = r#"
import koven.io.stdin
import koven.net.*
import koven.time.*

fun done(): Unit {}

fun kindName(error: NetError): String = when (error.kind) {
    NetErrorKind.ConnectionReset -> "reset"
    NetErrorKind.BrokenPipe -> "broken-pipe"
    else -> "unexpected"
}

fun readThenWrite(stream: TcpStream): Unit {
    var buffer = Array<UByte>(8, { index -> 255u })
    val got = stream.read(&buffer)
    when (got) {
        is Ok -> println("read ${got.success}")
        is Err -> println("read " + kindName(got.error))
    }
    val sent = stream.write(buffer)
    when (sent) {
        is Ok -> println("wrote ${sent.success}")
        is Err -> println("write " + kindName(sent.error))
    }
}

fun writeFirst(stream: TcpStream): Unit {
    val sent = stream.write(arrayOf<UByte>(1u, 2u, 3u))
    if (sent is Err && kindName(sent.error) != "unexpected") {
        println("write failed")
    } else {
        println("write did not report the reset")
    }
}

fun serve(): Result<Unit, NetError> {
    val listener = TcpListener.bind(SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u))?
    val addr = listener.localAddr()?
    println("${addr.port}")
    val gate = stdin.readLine(1)
    readThenWrite(listener.accept()?)
    writeFirst(listener.accept()?)
    readThenWrite(listener.accept(5.seconds)?)
    writeFirst(listener.accept(5.seconds)?)
    return Ok(done())
}

fun main(): Unit {
    val r = serve()
    when (r) {
        is Ok -> println("ok")
        is Err -> println("${r.error}")
    }
}
"#;

const RESET_CONNECTIONS: usize = 4;

/// 连接后以 `SO_LINGER(1, 0)` 关闭：连接已在 backlog 中，对端随即收到 RST。
fn connect_and_reset(port: u16) {
    let stream = HostStream::connect(("127.0.0.1", port)).expect("listener must be reachable");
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
}

#[test]
fn accept_delivers_connections_the_peer_already_reset_on_both_entries() {
    let directory = TestDirectory::create();
    for (label, executable) in build_both_entries(&directory, PROGRAM) {
        let mut command = Command::new(&executable);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // 默认 SIGPIPE 处置（测试进程忽略它且会被继承）：写已重置的连接不得终止程序。
        // SAFETY: signal is async-signal-safe and only touches the child process.
        unsafe {
            command.pre_exec(|| {
                if libc::signal(libc::SIGPIPE, libc::SIG_DFL) == libc::SIG_ERR {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = command.spawn().expect("program must start");
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        let port = line.trim_end().parse().expect("program prints its port");
        for _ in 0..RESET_CONNECTIONS {
            connect_and_reset(port);
        }
        // 回环上的 RST 异步送达；程序停在 stdin，等它们全部到达后才放行 accept。
        std::thread::sleep(Duration::from_millis(200));
        child.stdin.as_mut().unwrap().write_all(b"\n").unwrap();

        let start = Instant::now();
        while child.try_wait().unwrap().is_none() {
            if start.elapsed() > Duration::from_secs(30) {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("{label}: accept did not deliver every connection");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut rest = String::new();
        stdout.read_to_string(&mut rest).unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!(
            rest,
            "read reset\nwrite broken-pipe\nwrite failed\n\
             read reset\nwrite broken-pipe\nwrite failed\nok\n",
            "{label}: {output:?}"
        );
        assert_eq!(output.status.code(), Some(0), "{label}: {output:?}");
    }
}
