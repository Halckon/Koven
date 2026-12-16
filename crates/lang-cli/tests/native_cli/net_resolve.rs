//! SPEC-1032（NET3）：`SocketAddr.resolve` 与 `TcpStream.connectHost` 在真实宿主解析器上的行为。
//!
//! 只依赖两宿主都成立的结果：数字字符串由宿主直接转换、`localhost` 含 127.0.0.1，`.invalid` 名字只断言
//! 失败。宿主答复的分类、顺序、去重、上限与带 scope 结果的跳过由 `net_resolve_faults` 的垫片确定性覆盖。
use std::{
    io::Read,
    net::{Shutdown, TcpListener as HostListener},
    time::Duration,
};

use super::assert_both_native_entries;

use super::net_resolve_leaks::net_resolve_programs::{PRELUDE, PROGRAMS};

#[test]
fn the_shared_resolve_programs_print_their_expected_output_on_both_entries() {
    // 与 sanitizer 导出、macOS leaks 同一程序集：数字字符串、localhost 与 100 轮重复、校验拒绝、
    // `.invalid` 失败、connectHost 成功与全部失败（endpoint 为最后尝试的地址）。
    for (name, body, expected) in PROGRAMS {
        eprintln!("program {name}");
        assert_both_native_entries(&format!("{PRELUDE}{body}"), expected);
    }
}

const WRITER: &str = r#"
fun send(): Result<Unit, NetError> {
    val stream = TcpStream.connectHost("localhost", PORTu)?
    val peer = stream.peerAddr()?
    println("${peer.ip == IpAddr.V4(127u, 0u, 0u, 1u)} ${peer.port.toInt() == PORT}")
    stream.writeAll(Array<UByte>(3, { index -> (index + 7).toUByte() }))?
    stream.close()?
    return Ok(done())
}

fun main(): Unit {
    println(report(send()))
}
"#;

#[test]
fn connect_host_delivers_a_working_stream_to_a_host_listener_on_both_entries() {
    // 宿主监听 127.0.0.1；Koven 按名字连接，对端地址为 127.0.0.1:PORT，写出的字节逐个到达。
    let host = HostListener::bind("127.0.0.1:0").expect("host loopback must be available");
    let port = host.local_addr().unwrap().port();
    let source = format!("{PRELUDE}{WRITER}").replace("PORT", &port.to_string());
    let reader = std::thread::spawn(move || {
        let mut received = Vec::new();
        for _ in 0..2 {
            let (mut stream, _) = host.accept().expect("the program must connect");
            stream
                .set_read_timeout(Some(Duration::from_secs(30)))
                .unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).unwrap();
            let _ = stream.shutdown(Shutdown::Both);
            received.push(bytes);
        }
        received
    });
    assert_both_native_entries(&source, b"true true\nok\n");
    assert_eq!(reader.join().unwrap(), [vec![7, 8, 9], vec![7, 8, 9]]);
}
