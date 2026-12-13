//! NET1 IPv6 独立预检（NET1 修订稿 §0、§5.2「IPv6 连通和 v6-only」）。
//!
//! 预检不依赖 NET1 实现：宿主层用 Rust 标准库与 libc 直接验证 `[::1]` 的连通与收发、
//! `IPV6_V6ONLY=1` 的通配监听拒绝 IPv4 连接（双栈监听作对照，IPv4 监听作正对照）；
//! 适配层只用 NET0 已启用的 `TcpListener.bind` 验证 IPv6 通配监听确实是 v6-only。
//! 连通与 v6-only 分开判定，不以「IPv4 连不上 `::1`」推导 v6-only。
//!
//! 宿主缺 IPv6 或无法区分对照时测试失败并以 `environment blocked:` 开头说明原因：
//! 这是环境阻塞，不是通过，也不悄悄降级为 IPv4-only。
use std::{
    ffi::OsStr,
    io::{ErrorKind, Read, Write},
    mem::size_of,
    net::{
        IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6, TcpListener, TcpStream,
    },
    os::fd::{FromRawFd, OwnedFd, RawFd},
    path::PathBuf,
    process::Command,
    time::Duration,
};

use super::{TestDirectory, run};

const IO_TIMEOUT: Duration = Duration::from_secs(5);

fn blocked(what: &str, error: impl std::fmt::Display) -> ! {
    panic!("environment blocked: {what}: {error}")
}

fn set_int_option(fd: RawFd, level: libc::c_int, name: libc::c_int, value: libc::c_int) {
    // SAFETY: fd is a live socket owned by the caller; the option value is a plain c_int.
    let status = unsafe {
        libc::setsockopt(
            fd,
            level,
            name,
            (&raw const value).cast(),
            size_of::<libc::c_int>() as libc::socklen_t,
        )
    };
    assert_eq!(status, 0, "setsockopt: {}", std::io::Error::last_os_error());
}

fn int_option(fd: RawFd, level: libc::c_int, name: libc::c_int) -> libc::c_int {
    let mut value: libc::c_int = -1;
    let mut length = size_of::<libc::c_int>() as libc::socklen_t;
    // SAFETY: fd is a live socket; value and length point to valid storage of the stated size.
    let status =
        unsafe { libc::getsockopt(fd, level, name, (&raw mut value).cast(), &raw mut length) };
    assert_eq!(status, 0, "getsockopt: {}", std::io::Error::last_os_error());
    value
}

/// 在 `[::]:port` 上建立 IPv6 通配监听，显式设定 `IPV6_V6ONLY`；与 NET0 适配层一样先设
/// `SO_REUSEADDR`。返回 bind 的宿主错误而不是 panic，供冲突对照使用。
fn ipv6_wildcard_listener(port: u16, v6_only: bool) -> std::io::Result<TcpListener> {
    // SAFETY: plain socket(2); the returned descriptor is wrapped in OwnedFd immediately.
    let raw = unsafe { libc::socket(libc::AF_INET6, libc::SOCK_STREAM, 0) };
    if raw < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: raw is a fresh descriptor that nothing else owns.
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };
    set_int_option(raw, libc::SOL_SOCKET, libc::SO_REUSEADDR, 1);
    set_int_option(
        raw,
        libc::IPPROTO_IPV6,
        libc::IPV6_V6ONLY,
        i32::from(v6_only),
    );
    assert_eq!(
        int_option(raw, libc::IPPROTO_IPV6, libc::IPV6_V6ONLY),
        i32::from(v6_only),
        "IPV6_V6ONLY must read back as set"
    );
    // SAFETY: sockaddr_in6 is plain data; zeroed is the unspecified address `::`.
    let mut address: libc::sockaddr_in6 = unsafe { std::mem::zeroed() };
    address.sin6_family = libc::AF_INET6 as libc::sa_family_t;
    address.sin6_port = port.to_be();
    #[cfg(target_os = "macos")]
    {
        address.sin6_len = size_of::<libc::sockaddr_in6>() as u8;
    }
    // SAFETY: address is a valid sockaddr_in6 for the stated length.
    let status = unsafe {
        libc::bind(
            raw,
            (&raw const address).cast(),
            size_of::<libc::sockaddr_in6>() as libc::socklen_t,
        )
    };
    if status != 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: raw is bound and still owned by fd.
    if unsafe { libc::listen(raw, 16) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(TcpListener::from(fd))
}

fn loopback_v4(port: u16) -> SocketAddr {
    SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))
}

fn exchange(client: &mut TcpStream, server: &mut TcpStream) {
    client.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
    server.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
    client.write_all(b"ping").unwrap();
    let mut request = [0u8; 4];
    server.read_exact(&mut request).unwrap();
    assert_eq!(&request, b"ping");
    server.write_all(b"pong").unwrap();
    let mut reply = [0u8; 4];
    client.read_exact(&mut reply).unwrap();
    assert_eq!(&reply, b"pong");
}

/// 宿主层：`[::1]:0` 绑定、连接、双向收发，对端地址为 `::1`。
#[test]
fn ipv6_preflight_host_loopback_connects_and_exchanges_bytes() {
    let listener = TcpListener::bind(SocketAddrV6::new(Ipv6Addr::LOCALHOST, 0, 0, 0))
        .unwrap_or_else(|error| blocked("bind [::1]:0", error));
    let port = listener.local_addr().unwrap().port();
    assert_ne!(port, 0);
    let target = SocketAddr::V6(SocketAddrV6::new(Ipv6Addr::LOCALHOST, port, 0, 0));
    let mut client = TcpStream::connect_timeout(&target, IO_TIMEOUT)
        .unwrap_or_else(|error| blocked("connect [::1]", error));
    let (mut server, peer) = listener.accept().unwrap();
    assert_eq!(peer.ip(), IpAddr::V6(Ipv6Addr::LOCALHOST));
    exchange(&mut client, &mut server);
}

/// 宿主层：`IPV6_V6ONLY=1` 的通配监听拒绝 IPv4 回环连接。IPv4 监听作正对照证明宿主 IPv4
/// 路径可用；同端口思路的双栈监听（`IPV6_V6ONLY=0`）作对照，证明拒绝来自该选项。
#[test]
fn ipv6_preflight_host_v6_only_wildcard_refuses_ipv4() {
    let ipv4 = TcpListener::bind(loopback_v4(0)).expect("IPv4 loopback positive control");
    let mut client = TcpStream::connect_timeout(&ipv4.local_addr().unwrap(), IO_TIMEOUT)
        .expect("IPv4 positive control must connect");
    let (mut server, _) = ipv4.accept().unwrap();
    exchange(&mut client, &mut server);

    let dual = ipv6_wildcard_listener(0, false)
        .unwrap_or_else(|error| blocked("bind dual-stack [::]:0", error));
    let dual_port = dual.local_addr().unwrap().port();
    let mut mapped = TcpStream::connect_timeout(&loopback_v4(dual_port), IO_TIMEOUT)
        .unwrap_or_else(|error| blocked("IPv4 into dual-stack listener (control)", error));
    let (mut accepted, peer) = dual.accept().unwrap();
    assert_eq!(
        peer.ip(),
        IpAddr::V6(Ipv4Addr::LOCALHOST.to_ipv6_mapped()),
        "dual-stack control must see an IPv4-mapped peer"
    );
    exchange(&mut mapped, &mut accepted);

    let only = ipv6_wildcard_listener(0, true)
        .unwrap_or_else(|error| blocked("bind v6-only [::]:0", error));
    let only_port = only.local_addr().unwrap().port();
    match TcpStream::connect_timeout(&loopback_v4(only_port), IO_TIMEOUT) {
        Err(error) => assert_eq!(
            error.kind(),
            ErrorKind::ConnectionRefused,
            "IPv4 into a v6-only listener must be refused: {error}"
        ),
        Ok(stream) => panic!(
            "IPv4 connection entered a v6-only listener (peer {:?})",
            stream.peer_addr()
        ),
    }
}

fn build(source_text: &str) -> (TestDirectory, PathBuf) {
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
    (directory, executable)
}

/// 用 NET0 的 `TcpListener.bind` 监听 `ip:0`，把实际端口（或错误分类）写入 `ready` 文件后保持
/// 监听，直到 `go` 文件出现才退出。用文件而非 stdout 交接，避免输出缓冲。
fn holding_program(ip: &str) -> String {
    format!(
        r#"
import koven.io.*
import koven.net.*

fun kindName(error: NetError): String = when (error.kind) {{
    NetErrorKind.AddressInUse -> "in-use"
    NetErrorKind.Unsupported -> "unsupported"
    else -> "other"
}}

fun present(path: String): Boolean {{
    val r = File.readBytes(path, 16)
    return r is Ok
}}

fun waitFor(path: String): Unit {{
    while (!present(path)) {{}}
}}

fun portOf(addr: SocketAddr): String = "${{addr.port}}"

fun portText(listener: TcpListener): String {{
    val addr = listener.localAddr()
    if (addr is Ok) {{
        return portOf(addr.success)
    }}
    return "localAddr failed"
}}

fun hold(listener: TcpListener, ready: String, go: String): Unit {{
    val written = File.writeText(ready, portText(listener))
    waitFor(go)
}}

fun main(args: Array<String>): Unit {{
    val r = TcpListener.bind(SocketAddr({ip}, 0u))
    when (r) {{
        is Ok -> hold(r.success, args[0], args[1])
        is Err -> {{
            val written = File.writeText(args[0], "bind " + kindName(r.error))
        }}
    }}
}}
"#
    )
}

/// 启动 `holding_program`，等待 `ready` 文件给出端口，在监听存活期间运行 `probe`，
/// 然后写 `go` 让程序退出并核对退出码。
fn with_holding_listener(ip: &str, probe: impl FnOnce(u16)) {
    let (directory, executable) = build(&holding_program(ip));
    let ready = directory.join("ready");
    let go = directory.join("go");
    let mut child = Command::new(&executable)
        .arg(&ready)
        .arg(&go)
        .spawn()
        .expect("program must start");
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let text = loop {
        if let Ok(text) = std::fs::read_to_string(&ready)
            && !text.is_empty()
        {
            break text;
        }
        if std::time::Instant::now() > deadline {
            let _ = child.kill();
            panic!("listener program never reported its port");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let port = text.trim().parse::<u16>().unwrap_or_else(|_| {
        let _ = child.wait();
        blocked("TcpListener.bind([::]:0)", text.trim())
    });
    assert_ne!(port, 0);
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| probe(port)));
    std::fs::write(&go, b"go").unwrap();
    let status = child.wait().unwrap();
    if let Err(panic) = outcome {
        std::panic::resume_unwind(panic);
    }
    assert!(status.success(), "{status:?}");
}

/// 适配层：`TcpListener.bind([::]:0)` 设了 `IPV6_V6ONLY`。监听存活期间，`[::1]` 连接被内核接入
/// backlog（正对照：监听确实在该端口），而 IPv4 回环连接同一端口被拒绝。宿主层测试里的双栈对照
/// 证明同一宿主上非 v6-only 的通配监听会接入 IPv4，所以拒绝来自该选项。
///
/// 不用「IPv4 通配监听占住端口后 IPv6 通配 bind 是否冲突」判定：macOS 允许双栈通配与 IPv4
/// 通配共存，该对照无法区分。
#[test]
fn ipv6_preflight_adapter_wildcard_listener_is_v6_only() {
    with_holding_listener("IpAddr.V6(0u, 0u, 0u, 0u, 0u, 0u, 0u, 0u)", |port| {
        let target = SocketAddr::V6(SocketAddrV6::new(Ipv6Addr::LOCALHOST, port, 0, 0));
        TcpStream::connect_timeout(&target, IO_TIMEOUT)
            .unwrap_or_else(|error| blocked("connect [::1] to the adapter listener", error));
        match TcpStream::connect_timeout(&loopback_v4(port), IO_TIMEOUT) {
            Err(error) => assert_eq!(
                error.kind(),
                ErrorKind::ConnectionRefused,
                "IPv4 into the adapter's [::] listener must be refused: {error}"
            ),
            Ok(stream) => panic!(
                "IPv4 connection entered TcpListener.bind([::]) (peer {:?}); IPV6_V6ONLY is not set",
                stream.peer_addr()
            ),
        }
    });
}
