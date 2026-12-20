//! SPEC-1034：NET3 公开超时重载（`timeout: koven.time.Duration`）在真实回环 socket 上的端到端行为，
//! 单文件与项目两个入口。
//!
//! 程序文本与期望输出在 `lang-codegen/tests/fixtures/net_timeout_programs.rs`（与 macOS `leaks` 和
//! sanitizer 导出共用）。覆盖候选稿 §3 的超时后状态逐行：accept 超时不取走连接、监听器照常可用；
//! read、receiveFrom 与 ConnectedUdpSocket.receive 超时后数组不变（哨兵核对），之后到达的数据与
//! 报文照常取得（已连接 UDP 的非对端报文不结束等待）；write 有进度即 `Ok(n)`、对端恰好收到这 n
//! 字节；writeAll 在对端不读时超时，对端收到的是前缀；零与负时长立即 `TimedOut`、不调用宿主（已
//! 排队的连接与数据都还在）；`operation` 同无时限接口。「不早返回」由程序自己用 `koven.time.markNow` 计时
//! （与运行时截止时间同为 `CLOCK_MONOTONIC`）。connect 超时连一个会挂起的回环端口，并在低
//! `RLIMIT_NOFILE` 下连做 100 轮，任何未关闭的描述符都会触到上限。挂起的端口默认来自 backlog 填满的
//! 监听器（Linux 丢弃 SYN）；设了 `KOVEN_STALLED_CONNECT_PORT` 时改用宿主防火墙丢 SYN 的该端口，
//! 探测不挂起即失败（macOS CI 用 pf）。两者都没有时非 Linux 宿主打印 `skip:` 并通过，同
//! `runtime::net::deadline` 的同名测试。
//!
//! SPEC-1044 的区间读写与 UDP 发送超时重载（`timeout_range`、`timeout_udp_send`）同一程序集：UDP 发送
//! 正时限照常送达、非正时长立即 `TimedOut` 且对端收不到报文、输入错误先于时限。SPEC-1045 的带时限解析
//! （`timeout_resolve`）同一程序集；解析本身到期的情形需要阻塞的宿主解析器，见 `net_resolve_timeout_faults`。
//!
//! 每个子进程都在 `bounded_iteration_run` 的 30 秒看门狗下运行，超时即杀掉子进程并失败。
use std::{
    ffi::OsStr,
    fs,
    os::unix::process::CommandExt,
    path::PathBuf,
    process::{Command, Output, Stdio},
};

use super::{TestDirectory, assert_both_native_entries, bounded_iteration_run, run};

use super::net_timeout_leaks::net_timeout_programs::{PRELUDE, PROGRAMS};

/// 程序集中名为 `name` 的程序走两个入口（各 30 秒看门狗），stdout 逐字节等于期望。
fn assert_program(name: &str) {
    let (_, body, expected) = PROGRAMS
        .iter()
        .find(|(program, _, _)| *program == name)
        .unwrap_or_else(|| panic!("{name} is not in the program set"));
    assert_both_native_entries(&format!("{PRELUDE}{body}"), expected);
}

#[test]
fn accept_timeout_takes_no_connection_and_keeps_the_listener_on_both_entries() {
    assert_program("timeout_accept");
}

#[test]
fn read_timeout_keeps_the_buffer_and_later_data_arrives_in_order_on_both_entries() {
    assert_program("timeout_read");
}

#[test]
fn write_progresses_and_write_all_times_out_leaving_a_prefix_on_both_entries() {
    assert_program("timeout_write_prefix");
}

#[test]
fn non_positive_durations_time_out_without_calling_the_host_on_both_entries() {
    assert_program("timeout_non_positive");
}

#[test]
fn receive_from_timeout_keeps_the_buffer_and_the_later_datagram_on_both_entries() {
    assert_program("timeout_receive_from");
}

#[test]
fn connected_receive_timeout_keeps_the_buffer_and_the_later_peer_datagram_on_both_entries() {
    assert_program("timeout_connected_receive");
}

#[test]
fn range_timeouts_check_the_range_first_and_touch_only_the_range_on_both_entries() {
    assert_program("timeout_range");
}

#[test]
fn connect_host_timeouts_check_the_host_first_on_both_entries() {
    assert_program("timeout_connect_host");
}

#[test]
fn udp_send_timeouts_deliver_or_send_nothing_and_check_inputs_first_on_both_entries() {
    assert_program("timeout_udp_send");
}

/// SPEC-1045：带时限解析与无时限解析结果逐个相同，非正时长立即 `TimedOut`，主机名规则先于时限，
/// connectHost 的解析段走带时限解析后照常连上。
#[test]
fn timed_resolve_matches_the_untimed_resolve_and_checks_the_host_first_on_both_entries() {
    assert_program("timeout_resolve");
}

/// 低于 100 轮 connect 超时会累积的描述符数；stdin/stdout/stderr 之外只够少量同时打开的 socket。
const DESCRIPTOR_LIMIT: u64 = 32;

#[test]
fn connect_timeout_against_a_full_backlog_closes_every_attempt_on_both_entries() {
    let Some((port, descriptors)) = stalled_port() else {
        if cfg!(target_os = "linux") {
            panic!("a full backlog must drop SYNs on Linux");
        }
        println!("skip: a full backlog does not stall connect on this host");
        return;
    };
    let source = format!(
        r#"
import koven.net.*
import koven.time.*

fun kindName(error: NetError): String = when (error.kind) {{
    NetErrorKind.TimedOut -> "TimedOut"
    else -> "other"
}}

fun main(): Unit {{
    val addr = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), {port}u)
    val mark = markNow()
    val first = TcpStream.connect(addr, 300.milliseconds)
    val waited = mark.elapsedNow().inWholeMilliseconds
    if (first is Err) {{ println(kindName(first.error) + " | " + "${{first.error}}") }} else {{ println("connected") }}
    if (waited >= 300L) {{ println("not early") }} else {{ println("early") }}
    var timedOut = 0
    var round = 0
    while (round < 100) {{
        val again = TcpStream.connect(addr, 10.milliseconds)
        if (again is Err) {{
            if (kindName(again.error) == "TimedOut") {{ timedOut = timedOut + 1 }}
        }}
        round = round + 1
    }}
    println("${{timedOut}}")
    val hostMark = markNow()
    val viaHost = TcpStream.connectHost("127.0.0.1", {port}u, 300.milliseconds)
    val hostWaited = hostMark.elapsedNow().inWholeMilliseconds
    if (viaHost is Err) {{ println(kindName(viaHost.error) + " | " + "${{viaHost.error}}") }} else {{ println("connected") }}
    if (hostWaited >= 300L) {{ println("not early") }} else {{ println("early") }}
    var hostTimedOut = 0
    var hostRound = 0
    while (hostRound < 50) {{
        val again = TcpStream.connectHost("127.0.0.1", {port}u, 10.milliseconds)
        if (again is Err) {{
            if (kindName(again.error) == "TimedOut") {{ hostTimedOut = hostTimedOut + 1 }}
        }}
        hostRound = hostRound + 1
    }}
    println("${{hostTimedOut}}")
}}
"#
    );
    let expected = format!(
        "TimedOut | TcpStream.connect 127.0.0.1:{port}: timed out\nnot early\n100\n\
         TimedOut | TcpStream.connectHost 127.0.0.1:{port}: timed out\nnot early\n50\n"
    );
    let directory = TestDirectory::create();
    for (label, executable) in build_both_entries(&directory, &source) {
        let mut command = Command::new(&executable);
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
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
        let output: Output = bounded_iteration_run::run_command(&mut command);
        assert_eq!(output.status.code(), Some(0), "{label}: {output:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "{label}: {output:?}"
        );
    }
    for descriptor in descriptors {
        // SAFETY: the test owns these descriptors and closes each once.
        unsafe { libc::close(descriptor) };
    }
}

/// 单文件与项目两个入口各构建一次（同 `assert_both_native_entries` 的布局）。
pub(super) fn build_both_entries(
    directory: &TestDirectory,
    source_text: &str,
) -> [(&'static str, PathBuf); 2] {
    fs::create_dir(directory.join("src")).unwrap();
    let source = directory.join("src/main.ko");
    fs::write(&source, source_text).unwrap();
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"native-entry\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();
    let single = directory.join("single");
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        single.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "single: {built:?}");
    let project = directory.join("project");
    let built = run([
        OsStr::new("build"),
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("main"),
        OsStr::new("-o"),
        project.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "project: {built:?}");
    [("single", single), ("project", project)]
}

/// 宿主防火墙丢 SYN 的回环端口（macOS CI 用 pf，见 ci.yml 的 SPEC-1034 步骤）。设了即必须挂起。
const STALLED_PORT_VARIABLE: &str = "KOVEN_STALLED_CONNECT_PORT";

/// 返回会挂起 connect 的回环端口与要保持打开的描述符（同 `runtime/net/timed_driver.c` 的
/// `stalled_port`）。设了 `KOVEN_STALLED_CONNECT_PORT` 时用该端口并要求探测挂起；否则用 backlog 为 0
/// 的回环监听器，以非阻塞客户端填满，某个客户端 300 ms 内仍未连上即说明此后的 SYN 被丢弃。造不出
/// 挂起的连接时关闭全部描述符并返回 None。
fn stalled_port() -> Option<(u16, Vec<libc::c_int>)> {
    let mut descriptors = Vec::new();
    if let Some(configured) =
        std::env::var_os(STALLED_PORT_VARIABLE).filter(|value| !value.is_empty())
    {
        let port: u16 = configured
            .to_str()
            .and_then(|text| text.parse().ok())
            .filter(|port| *port != 0)
            .unwrap_or_else(|| panic!("{STALLED_PORT_VARIABLE}={configured:?} is not a port"));
        assert!(
            connect_hangs(port, &mut descriptors),
            "{STALLED_PORT_VARIABLE}={port} does not stall connect"
        );
        println!("stalled connect via {STALLED_PORT_VARIABLE}={port}");
        return Some((port, descriptors));
    }
    // SAFETY: plain socket calls on a descriptor this function owns; it is handed to the caller or
    // closed below.
    let port = unsafe {
        let listener = libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0);
        assert!(listener >= 0, "socket");
        descriptors.push(listener);
        let address = loopback(0);
        let length = std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t;
        assert_eq!(
            libc::bind(listener, (&raw const address).cast(), length),
            0,
            "bind"
        );
        assert_eq!(libc::listen(listener, 0), 0, "listen");
        local_port(listener)
    };
    for _ in 0..16 {
        if connect_hangs(port, &mut descriptors) {
            return Some((port, descriptors));
        }
    }
    for descriptor in descriptors {
        // SAFETY: every descriptor was opened above and is closed once.
        unsafe { libc::close(descriptor) };
    }
    None
}

/// 非阻塞地连 127.0.0.1:port，300 ms 内仍未连上（也未被拒绝）即视为挂起；客户端记入 `descriptors`。
fn connect_hangs(port: u16, descriptors: &mut Vec<libc::c_int>) -> bool {
    let address = loopback(port);
    let length = std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t;
    // SAFETY: plain socket calls on a descriptor recorded in `descriptors`, which the caller closes.
    unsafe {
        let client = libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0);
        assert!(client >= 0, "client socket");
        descriptors.push(client);
        let flags = libc::fcntl(client, libc::F_GETFL);
        libc::fcntl(client, libc::F_SETFL, flags | libc::O_NONBLOCK);
        if libc::connect(client, (&raw const address).cast(), length) == 0 {
            return false;
        }
        let mut wait = libc::pollfd {
            fd: client,
            events: libc::POLLOUT,
            revents: 0,
        };
        libc::poll(&mut wait, 1, 300) == 0
    }
}

fn loopback(port: u16) -> libc::sockaddr_in {
    // SAFETY: sockaddr_in is plain data; all-zero is a valid value before the fields are set.
    let mut address: libc::sockaddr_in = unsafe { std::mem::zeroed() };
    address.sin_family = libc::AF_INET as libc::sa_family_t;
    address.sin_addr.s_addr = u32::from_be_bytes([127, 0, 0, 1]).to_be();
    address.sin_port = port.to_be();
    address
}

fn local_port(fd: libc::c_int) -> u16 {
    // SAFETY: getsockname writes at most `length` bytes into the zeroed address.
    unsafe {
        let mut address: libc::sockaddr_in = std::mem::zeroed();
        let mut length = std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t;
        assert_eq!(
            libc::getsockname(fd, (&raw mut address).cast(), &mut length),
            0,
            "getsockname"
        );
        u16::from_be(address.sin_port)
    }
}
