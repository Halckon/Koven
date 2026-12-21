//! SPEC-1032 §5「受控 hosts 的真实路径」：`SocketAddr.resolve`、带时限解析与 `TcpStream.connectHost` 经宿主
//! 真实 `getaddrinfo` 解析 CI 写入 hosts 文件的名字（不插桩、不用 `LD_PRELOAD` 垫片）。
//!
//! CI 在设 `KOVEN_CONTROLLED_HOSTS=1` 之前让 `koven-ci-multi.test` 解析为 127.0.0.1 与 127.0.0.3 两条：
//! Linux 的 Targeted Tests 作业容器以 `--add-host` 创建（作业以非 root 用户运行、不能改 `/etc/hosts`；
//! 每个作业的容器都是新的，无需恢复），macOS 一步里用 sudo 追加 `/etc/hosts`、给 `lo0` 加 127.0.0.3
//! 别名，结束时 trap 恢复。设了该变量时名字解析不到或答复不是这两条即失败（同
//! `KOVEN_STALLED_CONNECT_PORT` 的约定：设了就必须真正走到）；没设时打印 `skip:` 并通过。
//!
//! 断言：解析结果恰为配置的地址集合（顺序由宿主解析器决定，按集合比较并打印顺序）、带时限解析与无时限
//! 逐个相同、connectHost（无时限与带时限）连到 127.0.0.1 上的宿主监听器。Linux 另验证 SPEC-1044 的多地址
//! 时限划分：解析顺序中第一个地址的监听器 backlog 填满（SYN 被丢弃），第二个地址同端口有监听器，
//! `connectHost(name, port, 600.milliseconds)` 在第一个地址上只用掉约一半时限后连到第二个地址
//! （≥ 250 ms 且 < 600 ms）。macOS 的 backlog 填满不挂起 connect，这一例在 macOS 上打印 `skip:`。
use std::{
    collections::BTreeSet,
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener as HostListener, ToSocketAddrs},
};

use super::{TestDirectory, bounded_iteration_run, net_timeout::build_both_entries};

const VARIABLE: &str = "KOVEN_CONTROLLED_HOSTS";
const NAME: &str = "koven-ci-multi.test";
const CONFIGURED: [Ipv4Addr; 2] = [Ipv4Addr::new(127, 0, 0, 1), Ipv4Addr::new(127, 0, 0, 3)];

/// 设了 `KOVEN_CONTROLLED_HOSTS=1` 时返回 true；没设时打印 `skip:`；其他值是配置错误。
fn controlled() -> bool {
    match std::env::var(VARIABLE) {
        Ok(value) if value == "1" => true,
        Ok(value) if !value.is_empty() => panic!("{VARIABLE}={value:?} must be 1 or unset"),
        _ => {
            println!(
                "skip: {VARIABLE} is not set (CI sets it after adding {NAME} to the hosts file)"
            );
            false
        }
    }
}

/// 宿主解析器（Rust 标准库，同样经 `getaddrinfo`）给出的地址顺序；必须恰为配置的集合。
fn host_order() -> Vec<IpAddr> {
    let order: Vec<IpAddr> = (NAME, 0)
        .to_socket_addrs()
        .unwrap_or_else(|error| panic!("{VARIABLE}=1 but {NAME} does not resolve: {error}"))
        .map(|address| address.ip())
        .collect();
    println!("host resolver order for {NAME}: {order:?}");
    let set: BTreeSet<IpAddr> = order.iter().copied().collect();
    let expected: BTreeSet<IpAddr> = CONFIGURED.iter().copied().map(IpAddr::V4).collect();
    assert_eq!(
        set, expected,
        "{NAME} must resolve to exactly the configured addresses"
    );
    assert_eq!(order.len(), CONFIGURED.len(), "duplicates in {order:?}");
    order
}

/// 两个入口各运行一次；返回各自的 stdout（退出码须为 0、stderr 为空）。
fn run_both_entries(source: &str) -> Vec<String> {
    let directory = TestDirectory::create();
    build_both_entries(&directory, source)
        .into_iter()
        .map(|(label, executable)| {
            let output = bounded_iteration_run::run(&executable);
            assert_eq!(output.status.code(), Some(0), "{label}: {output:?}");
            assert!(output.stderr.is_empty(), "{label}: {output:?}");
            let stdout = String::from_utf8(output.stdout).unwrap();
            println!("{label}:\n{stdout}");
            stdout
        })
        .collect()
}

const RESOLVE_AND_CONNECT: &str = r#"
import koven.net.*
import koven.time.*

fun done(): Unit {}

fun text(addr: SocketAddr): String = "${addr}"

fun check(): Result<Unit, NetError> {
    val plain = SocketAddr.resolve("NAME", PORTu)?
    for (addr in plain) { println("plain " + text(addr)) }
    val timed = SocketAddr.resolve("NAME", PORTu, 5.seconds)?
    for (addr in timed) { println("timed " + text(addr)) }
    val stream = TcpStream.connectHost("NAME", PORTu)?
    val peer = stream.peerAddr()?
    println("connected " + text(peer))
    stream.close()?
    val timedStream = TcpStream.connectHost("NAME", PORTu, 5.seconds)?
    val timedPeer = timedStream.peerAddr()?
    println("connected-timed " + text(timedPeer))
    timedStream.close()?
    return Ok(done())
}

fun main(): Unit {
    val r = check()
    when (r) {
        is Ok -> println("ok")
        is Err -> println("err " + "${r.error}")
    }
}
"#;

/// 名字解析为配置的两条地址（集合相等、打印顺序），带时限解析与无时限逐个相同；127.0.0.3 上没有监听器，
/// 127.0.0.1 上有：无论解析顺序如何，connectHost 都连到 127.0.0.1。
#[test]
fn controlled_hosts_resolve_to_the_configured_set_and_connect_on_both_entries() {
    if !controlled() {
        return;
    }
    let order = host_order();
    let listener = HostListener::bind("127.0.0.1:0").expect("host loopback must be available");
    let port = listener.local_addr().unwrap().port();
    let source = RESOLVE_AND_CONNECT
        .replace("NAME", NAME)
        .replace("PORT", &port.to_string());
    let outputs = run_both_entries(&source);
    assert_eq!(outputs[0], outputs[1], "both entries must agree");
    let lines: Vec<&str> = outputs[0].lines().collect();
    let addresses = |prefix: &str| -> Vec<SocketAddr> {
        lines
            .iter()
            .filter_map(|line| line.strip_prefix(prefix))
            .map(|text| text.parse().unwrap_or_else(|_| panic!("{text:?}")))
            .collect()
    };
    let plain = addresses("plain ");
    let expected: Vec<SocketAddr> = order.iter().map(|ip| SocketAddr::new(*ip, port)).collect();
    println!("koven resolve order: {plain:?}");
    assert_eq!(
        plain.iter().copied().collect::<BTreeSet<_>>(),
        expected.iter().copied().collect::<BTreeSet<_>>(),
        "{lines:?}"
    );
    assert_eq!(plain.len(), expected.len(), "{lines:?}");
    assert_eq!(addresses("timed "), plain, "{lines:?}");
    let host = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
    assert_eq!(addresses("connected "), [host], "{lines:?}");
    assert_eq!(addresses("connected-timed "), [host], "{lines:?}");
    assert_eq!(lines.last(), Some(&"ok"), "{lines:?}");
    drop(listener);
}

const SPLIT: &str = r#"
import koven.net.*
import koven.time.*

fun done(): Unit {}

fun text(addr: SocketAddr): String = "${addr}"

fun split(): Result<Unit, NetError> {
    val addrs = SocketAddr.resolve("NAME", PORTu)?
    println("first " + text(addrs[0]))
    val mark = markNow()
    val stream = TcpStream.connectHost("NAME", PORTu, 600.milliseconds)?
    val waited = mark.elapsedNow().inWholeMilliseconds
    val peer = stream.peerAddr()?
    println("connected " + text(peer))
    println("waited ${waited}")
    stream.close()?
    return Ok(done())
}

fun main(): Unit {
    val r = split()
    when (r) {
        is Ok -> println("ok")
        is Err -> println("err " + "${r.error}")
    }
}
"#;

/// SPEC-1044 多地址时限划分的真实路径（Linux）：第一个地址挂起，connectHost 在它上面只等约一半时限
/// （剩余时间按剩余地址数平分），随后连上第二个地址。
#[test]
fn connect_host_splits_the_timeout_across_controlled_addresses_on_both_entries() {
    if !controlled() {
        return;
    }
    let order = host_order();
    if !cfg!(target_os = "linux") {
        println!(
            "skip: a full backlog does not stall connect on this host; the split runs on Linux"
        );
        return;
    }
    let (IpAddr::V4(first), IpAddr::V4(second)) = (order[0], order[1]) else {
        panic!("{order:?}");
    };
    let listener = HostListener::bind((second, 0)).expect("listener on the second address");
    let port = listener.local_addr().unwrap().port();
    let stall = stall(first, port)
        .unwrap_or_else(|| panic!("a full backlog on {first}:{port} must drop SYNs on Linux"));
    println!("stalled {first}:{port}, listening on {second}:{port}");
    let source = SPLIT
        .replace("NAME", NAME)
        .replace("PORT", &port.to_string());
    for output in run_both_entries(&source) {
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(
            lines.first(),
            Some(&format!("first {first}:{port}").as_str()),
            "{lines:?}"
        );
        assert_eq!(
            lines.get(1),
            Some(&format!("connected {second}:{port}").as_str()),
            "{lines:?}"
        );
        let waited: u64 = lines
            .get(2)
            .and_then(|line| line.strip_prefix("waited "))
            .and_then(|text| text.parse().ok())
            .unwrap_or_else(|| panic!("{lines:?}"));
        assert!(
            (250..600).contains(&waited),
            "the first address must take about half of 600 ms, waited {waited} ms: {lines:?}"
        );
        assert_eq!(lines.get(3), Some(&"ok"), "{lines:?}");
    }
    for descriptor in stall {
        // SAFETY: the test owns these descriptors and closes each once.
        unsafe { libc::close(descriptor) };
    }
    drop(listener);
}

/// 在 `ip:port` 上开 backlog 为 0 的监听器，用非阻塞客户端填满，直到某个客户端 300 ms 内仍未连上
/// （此后的 SYN 被丢弃）；返回要保持打开的描述符。造不出挂起时关闭全部描述符并返回 None。
/// 同 `net_timeout::stalled_port`，但绑定在指定地址与端口上。
fn stall(ip: Ipv4Addr, port: u16) -> Option<Vec<libc::c_int>> {
    let address = socket_address(ip, port);
    let length = std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t;
    let mut descriptors = Vec::new();
    // SAFETY: plain socket calls on descriptors recorded in `descriptors`, closed by the caller or below.
    unsafe {
        let listener = libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0);
        assert!(listener >= 0, "socket");
        descriptors.push(listener);
        assert_eq!(
            libc::bind(listener, (&raw const address).cast(), length),
            0,
            "bind {ip}:{port}: {}",
            std::io::Error::last_os_error()
        );
        assert_eq!(libc::listen(listener, 0), 0, "listen");
        for _ in 0..16 {
            let client = libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0);
            assert!(client >= 0, "client socket");
            descriptors.push(client);
            let flags = libc::fcntl(client, libc::F_GETFL);
            libc::fcntl(client, libc::F_SETFL, flags | libc::O_NONBLOCK);
            if libc::connect(client, (&raw const address).cast(), length) == 0 {
                continue;
            }
            let mut wait = libc::pollfd {
                fd: client,
                events: libc::POLLOUT,
                revents: 0,
            };
            if libc::poll(&mut wait, 1, 300) == 0 {
                return Some(descriptors);
            }
        }
        for descriptor in descriptors {
            libc::close(descriptor);
        }
    }
    None
}

fn socket_address(ip: Ipv4Addr, port: u16) -> libc::sockaddr_in {
    // SAFETY: sockaddr_in is plain data; all-zero is a valid value before the fields are set.
    let mut address: libc::sockaddr_in = unsafe { std::mem::zeroed() };
    address.sin_family = libc::AF_INET as libc::sa_family_t;
    address.sin_addr.s_addr = u32::from(ip).to_be();
    address.sin_port = port.to_be();
    address
}
