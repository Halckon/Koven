//! SPEC-0927：`TcpListener` 在真实宿主 socket 上的 bind、失败分类与描述符释放。
//!
//! 低 `RLIMIT_NOFILE` 循环放大 drop 与 bind 失败时的描述符泄漏。
//! lifecycle 在两个入口逐步观察显式关闭、同号复用及作用域结束后的描述符集合。
//!
//! NET0 共用程序集（`lang-codegen/tests/fixtures/net_listener_programs.rs`，与 sanitizer 导出、macOS
//! `leaks` 共用）在两个入口上运行；其中 bind 失败经 `?` 传播的程序另在低描述符上限下运行。活动借用
//! 期间 close 的三种写法在两个入口上都报 L0135。
use std::{
    ffi::OsStr,
    fs,
    net::{Ipv6Addr, SocketAddrV6, TcpListener as HostListener},
    os::unix::process::CommandExt,
    path::PathBuf,
    process::{Command, Output},
};

use super::{
    TestDirectory, assert_both_native_entries,
    net_listener_leaks::net_listener_programs::{PRELUDE, PROGRAMS},
    net_timeout::build_both_entries,
    run,
};

#[path = "net_listener/accept_reset.rs"]
mod accept_reset;
#[path = "net_listener/lifecycle.rs"]
mod lifecycle;

/// 低于循环次数的描述符上限；stdin/stdout/stderr 之外只够少量同时打开的 socket。
const DESCRIPTOR_LIMIT: u64 = 32;

/// 构建单文件程序，返回可执行文件路径（目录随返回值存活）。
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

/// 构建单文件程序，在 `RLIMIT_NOFILE = DESCRIPTOR_LIMIT` 下运行。
fn run_with_descriptor_limit(source_text: &str) -> Output {
    let (_directory, executable) = build(source_text);
    run_executable_with_descriptor_limit(&executable)
}

/// 在 `RLIMIT_NOFILE = DESCRIPTOR_LIMIT` 下运行已构建的程序。
fn run_executable_with_descriptor_limit(executable: &std::path::Path) -> Output {
    let mut command = Command::new(executable);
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

/// 宿主分配一个当前空闲的回环端口；返回后端口立即释放。
fn free_port() -> u16 {
    HostListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .expect("host loopback must be available")
        .port()
}

#[test]
fn bind_loopback_and_close_at_scope_end_on_both_entries() {
    assert_both_native_entries(
        r#"
import koven.net.*

fun main(): Unit {
    val r = TcpListener.bind(SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u))
    if (r is Ok) {
        println("bound")
    } else {
        println("bind failed")
    }
}
"#,
        b"bound\n",
    );
}

#[test]
fn listeners_dropped_at_scope_end_release_their_descriptors() {
    let output = run_with_descriptor_limit(
        r#"
import koven.net.*

fun main(): Unit {
    var bound = 0
    var round = 0
    while (round < 200) {
        val r = TcpListener.bind(SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u))
        if (r is Ok) {
            bound = bound + 1
        }
        round = round + 1
    }
    println("${bound}")
}
"#,
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(output.stdout, b"200\n", "{output:?}");
}

#[test]
fn bind_to_a_port_in_use_reports_address_in_use_without_leaking() {
    let port = free_port();
    let output = run_with_descriptor_limit(&format!(
        r#"
import koven.net.*

fun kindName(error: NetError): String = when (error.kind) {{
    NetErrorKind.AddressInUse -> "in-use"
    NetErrorKind.Other -> "other"
    else -> "unexpected"
}}

fun describe(error: NetError): String = kindName(error) + " | " + "${{error}}"

fun main(): Unit {{
    val addr = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), {port}u)
    val held = TcpListener.bind(addr)
    if (held is Ok) {{
        println("held")
    }}
    var inUse = 0
    var round = 0
    while (round < 100) {{
        val again = TcpListener.bind(addr)
        when (again) {{
            is Ok -> println("unexpected success")
            is Err -> if (kindName(again.error) == "in-use") {{ inUse = inUse + 1 }}
        }}
        round = round + 1
    }}
    println("${{inUse}}")
    val last = TcpListener.bind(addr)
    when (last) {{
        is Ok -> println("unexpected success")
        is Err -> println(describe(last.error))
    }}
}}
"#
    ));
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let expected =
        format!("held\n100\nin-use | TcpListener.bind 127.0.0.1:{port}: address already in use\n");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        expected,
        "{output:?}"
    );
}

/// 借用 listener 打印 `localAddr`；`bind` 失败时打印错误分类。
fn local_addr_program(ip: &str, port: u16) -> String {
    format!(
        r#"
import koven.net.*

fun kindName(error: NetError): String = when (error.kind) {{
    NetErrorKind.Unsupported -> "unsupported"
    NetErrorKind.AddressInUse -> "in-use"
    else -> "other"
}}

fun show(listener: TcpListener): Unit {{
    val addr = listener.localAddr()
    when (addr) {{
        is Ok -> println(formatAddr(addr.success))
        is Err -> println("localAddr " + kindName(addr.error))
    }}
}}

fun formatAddr(addr: SocketAddr): String = "${{addr}}"

fun main(): Unit {{
    val r = TcpListener.bind(SocketAddr({ip}, {port}u))
    when (r) {{
        is Ok -> show(r.success)
        is Err -> println("bind " + kindName(r.error))
    }}
}}
"#
    )
}

#[test]
fn local_addr_reports_the_kernel_assigned_ipv4_port() {
    let program = local_addr_program("IpAddr.V4(127u, 0u, 0u, 1u)", 0);
    let (_directory, executable) = build(&program);
    let output = Command::new(&executable).output().unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let port: u16 = text
        .trim_end()
        .strip_prefix("127.0.0.1:")
        .and_then(|port| port.parse().ok())
        .unwrap_or_else(|| panic!("unexpected localAddr output {text:?}"));
    assert_ne!(
        port, 0,
        "port 0 must be replaced by the kernel-assigned port"
    );

    let fixed = free_port();
    let program = local_addr_program("IpAddr.V4(127u, 0u, 0u, 1u)", fixed);
    assert_both_native_entries(&program, format!("127.0.0.1:{fixed}\n").as_bytes());
}

/// 宿主有 IPv6 回环时检查真实地址；没有 IPv6 协议族时检查 `Unsupported` 分类
/// （SPEC-0927 §5 把它记为环境阻塞，不当作 IPv6 通过）。
#[test]
fn ipv6_loopback_binds_or_reports_unsupported() {
    let program = local_addr_program("IpAddr.V6(0u, 0u, 0u, 0u, 0u, 0u, 0u, 1u)", 0);
    let (_directory, executable) = build(&program);
    let output = Command::new(&executable).output().unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    match HostListener::bind(SocketAddrV6::new(Ipv6Addr::LOCALHOST, 0, 0, 0)) {
        Ok(_) => {
            let port: u16 = text
                .trim_end()
                .strip_prefix("[::1]:")
                .and_then(|port| port.parse().ok())
                .unwrap_or_else(|| panic!("unexpected localAddr output {text:?}"));
            assert_ne!(port, 0);
        }
        Err(error) if error.raw_os_error() == Some(libc::EAFNOSUPPORT) => {
            eprintln!("environment blocked: host has no IPv6");
            assert_eq!(text, "bind unsupported\n");
        }
        Err(error) => eprintln!("environment blocked: host IPv6 loopback unavailable: {error}"),
    }
}

/// C8：`localAddr` 只把 token 共享借给受信任入口。借用参数里连读两次后，调用方仍能再读、
/// 显式关闭并在同一端口重新 bind；低描述符上限下重复 64 轮，泄漏会以 Other 失败。
#[test]
fn local_addr_borrow_ends_and_the_listener_stays_usable() {
    let output = run_with_descriptor_limit(
        r#"
import koven.net.*

fun done(): Unit {}

fun same(l: TcpListener): Boolean {
    val a = l.localAddr()
    val b = l.localAddr()
    if (a is Ok && b is Ok) {
        return a.success == b.success
    }
    return false
}

fun round(): Result<Boolean, NetError> {
    val l = TcpListener.bind(SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u))?
    val stable = same(l)
    val addr = l.localAddr()?
    l.close()?
    val again = TcpListener.bind(addr)?
    return Ok(stable && again.localAddr()? == addr)
}

fun main(): Unit {
    var index = 0
    var ok = 0
    while (index < 64) {
        val r = round()
        if (r is Ok && r.success) {
            ok = ok + 1
        }
        index = index + 1
    }
    println("${ok}")
}
"#,
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "64\n",
        "{output:?}"
    );
}

/// 用户源不能命名 token 或原语、不能伪造或拆开 listener、不能读私有 token 字段，
/// 关闭后再用是 use-after-move（SPEC-0927 §3 的源码边界）。
#[test]
fn user_source_cannot_reach_the_token() {
    for (name, body, code, snippet) in [
        (
            "token type",
            "fun keep(h: NetHandle): Unit {}\nfun main(): Unit {}",
            "L0080",
            "unresolved name",
        ),
        (
            "primitives",
            "fun main(): Unit { val s = netClose(netAdopt(3L)) }",
            "L0080",
            "unresolved name",
        ),
        (
            "forged owner",
            "fun main(): Unit { val l = TcpListener(0L) }",
            "L0084",
            "does not match",
        ),
        (
            "destructuring",
            "fun take(l: TcpListener): Unit { val (h) = l }\nfun main(): Unit {}",
            "L0080",
            "destructuring field",
        ),
        (
            "token field",
            "fun token(l: TcpListener): Unit { val h = l.handle }\nfun main(): Unit {}",
            "L0080",
            "private",
        ),
        (
            "close twice",
            "fun twice(own l: TcpListener): Unit { val a = l.close(); val b = l.close() }\nfun main(): Unit {}",
            "L0131",
            "moved",
        ),
        (
            "close while borrowed",
            "fun observe(l: TcpListener, closed: Result<Unit, NetError>): Unit {}\nfun conflict(own l: TcpListener): Unit { observe(l, l.close()) }\nfun main(): Unit {}",
            "L0135",
            "move conflicts with an active loan",
        ),
    ] {
        let directory = TestDirectory::create();
        let source = directory.join("main.ko");
        std::fs::write(&source, format!("import koven.net.*\n{body}\n")).unwrap();
        let output = run([OsStr::new("check"), source.as_os_str()]);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{name}: {stderr}");
        assert!(
            stderr.contains(&format!("error[{code}]")) && stderr.contains(snippet),
            "{name}: {stderr}"
        );
    }
}

// Keep these resource paths on the ordinary user-facing run command in both layouts.
fn assert_standard_resource_runs(source_text: &str, expected: &[u8]) {
    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).expect("project source directory");
    let source = directory.join("src/main.ko");
    fs::write(&source, source_text).expect("fixture source");
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"standard-resource\"\nsource-roots = [\"src\"]\n",
    )
    .expect("project manifest");
    let single = run([OsStr::new("run"), source.as_os_str()]);
    let project = run([
        OsStr::new("run"),
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("main"),
    ]);
    for (label, output) in [("single", single), ("project", project)] {
        assert_eq!(output.status.code(), Some(0), "{label}: {output:?}");
        assert_eq!(output.stdout, expected, "{label}");
        assert!(output.stderr.is_empty(), "{label}: {output:?}");
    }
}

#[test]
fn local_addr_twice_before_consuming_close_on_both_entries() {
    let port = free_port();
    let source = r#"
import koven.net.*

fun show(addr: SocketAddr): Unit = println("${addr}")

fun check(): Result<Unit, NetError> {
    val l = TcpListener.bind(SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), PORTu))?
    val a = l.localAddr()?
    val b = l.localAddr()?
    show(a)
    show(b)
    return l.close()
}

fun main(): Unit {
    val r = check()
    if (r is Ok) { println("closed") }
}
"#
    .replace("PORT", &port.to_string());
    assert_standard_resource_runs(
        &source,
        format!("127.0.0.1:{port}\n127.0.0.1:{port}\nclosed\n").as_bytes(),
    );
}

#[test]
fn conditional_resource_bind_with_address_parameter_releases_both_paths() {
    // Rebinding the same port requires both the lexical drop and the explicit close.
    let program = r#"
import koven.net.*
fun work(addr: SocketAddr, closeNow: Boolean): Result<Unit, NetError> {
    val listener = TcpListener.bind(addr)?
    if (closeNow) { listener.close()? }
    return Ok(println("join"))
}
fun main(): Unit {
    val addr = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), PORT)
    val a = work(addr, true)
    val b = work(addr, false)
    val c = work(addr, true)
}
"#
    .replace("PORT", &format!("{}u", free_port()));
    assert_standard_resource_runs(&program, b"join\njoin\njoin\n");
}

#[test]
fn conditional_resource_nominal_display_is_local_to_its_own_call() {
    // No extra declaration around the join. A sibling's formatter must neither
    // block cleanup nor execute when that sibling is not called.
    for (call, sibling, prints_address) in [
        (
            "",
            r#"fun show(addr: SocketAddr): Unit = println("${addr}")"#,
            false,
        ),
        (
            "show(addr)",
            r#"fun show(addr: SocketAddr): Unit = println("${addr}")"#,
            true,
        ),
        (
            "",
            r#"fun describe(r: Result<Unit, NetError>): Unit {
    if (r is Err) { println("${r.error}") }
}"#,
            false,
        ),
    ] {
        let port = free_port();
        let source = r#"
import koven.net.*
fun work(addr: SocketAddr, closeNow: Boolean): Result<Unit, NetError> {
    val listener = TcpListener.bind(addr)?
    if (closeNow) { listener.close()? }
    return Ok(println("join"))
}
fun main(): Unit {
    val addr = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), PORT)
    val a = work(addr, true)
    val b = work(addr, false)
    val c = work(addr, true)
    CALL
}
SIBLING
"#
        .replace("PORT", &format!("{port}u"))
        .replace("CALL", call)
        .replace("SIBLING", sibling);
        let mut expected = String::from("join\njoin\njoin\n");
        if prints_address {
            expected.push_str(&format!("127.0.0.1:{port}\n"));
        }
        assert_standard_resource_runs(&source, expected.as_bytes());
    }
}

#[test]
fn conditional_resource_runs_ordinary_statements_before_and_after_the_join() {
    // The false arm keeps the listener through the continuation. Each call must
    // still release its bind before the next call reuses the same port.
    let program = r#"
import koven.net.*
fun done(flag: Boolean): Unit { println("done ${flag}") }
fun work(addr: SocketAddr, closeNow: Boolean): Result<Unit, NetError> {
    val listener = TcpListener.bind(addr)?
    println("start")
    if (closeNow) {
        listener.close()?
        println("closed early")
    }
    println("end")
    return Ok(done(closeNow))
}
fun main(): Unit {
    val addr = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), PORT)
    val a = work(addr, true)
    val b = work(addr, false)
    val c = work(addr, true)
}
"#
    .replace("PORT", &format!("{}u", free_port()));
    assert_standard_resource_runs(
        &program,
        b"start\nclosed early\nend\ndone true\nstart\nend\ndone false\nstart\nclosed early\nend\ndone true\n",
    );
}

#[test]
fn net0_borrow_address_then_conditionally_close_and_rebind_both_entries() {
    // The conditional cleanup proof accepts a literal join expression.
    // The address value itself is verified by the dedicated snapshot tests.
    let port = free_port();
    let source = r#"
import koven.net.*

fun exercise(closeNow: Boolean): Result<Unit, NetError> {
    val listener = TcpListener.bind(SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), PORTu))?
    val addr = listener.localAddr()?
    if (closeNow) { listener.close()? }
    return Ok(println("join"))
}

fun main(): Unit {
    val explicit = exercise(true)
    val lexical = exercise(false)
    val rebound = exercise(true)
}
"#
    .replace("PORT", &port.to_string());
    assert_standard_resource_runs(&source, b"join\njoin\njoin\n");
}

/// NET0 共用程序集（与 sanitizer 导出、macOS `leaks` 同一组）在两个入口上的输出。
#[test]
fn the_shared_net0_programs_print_their_expected_output_on_both_entries() {
    for (name, body, expected) in PROGRAMS {
        eprintln!("program {name}");
        assert_both_native_entries(&format!("{PRELUDE}{body}"), expected);
    }
}

/// SPEC-0927 §5：`TcpListener.bind(addr)?` 的 `AddressInUse` 经 `?` 传播到调用方（kind、operation、
/// endpoint 与描述），未发布的描述符被关闭。两个入口都在 `RLIMIT_NOFILE = 32` 下运行 100 轮以上：
/// 失败路径每轮漏一个描述符就会在几十轮内遇到 EMFILE（Other），计数不再是 100。
#[test]
fn bind_failure_propagates_through_question_mark_without_leaking_on_both_entries() {
    let (_, body, expected) = PROGRAMS
        .iter()
        .find(|(name, _, _)| *name == "net0_bind_error_propagates")
        .expect("the program set has the propagation program");
    let directory = TestDirectory::create();
    for (label, executable) in build_both_entries(&directory, &format!("{PRELUDE}{body}")) {
        let output = run_executable_with_descriptor_limit(&executable);
        assert_eq!(output.status.code(), Some(0), "{label}: {output:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(expected),
            "{label}: {output:?}"
        );
        assert!(output.stderr.is_empty(), "{label}: {output:?}");
    }
}

/// `kovenc check` 单文件与 `--project` 两个入口；返回各自的退出码与 stderr。
fn check_both_entries(source_text: &str) -> [(&'static str, Option<i32>, String); 2] {
    let directory = TestDirectory::create();
    let single = directory.join("main.ko");
    fs::write(&single, source_text).unwrap();
    fs::create_dir(directory.join("src")).unwrap();
    fs::write(directory.join("src/main.ko"), source_text).unwrap();
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"net0-check\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();
    let single = run([OsStr::new("check"), single.as_os_str()]);
    let project = run([
        OsStr::new("check"),
        OsStr::new("--project"),
        manifest.as_os_str(),
    ]);
    [("single", single), ("project", project)].map(|(label, output)| {
        (
            label,
            output.status.code(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    })
}

/// SPEC-0927 §5 compile-fail：活动借用期间 close（消费 `own this`）报 L0135，标出冲突借用的起点。
/// 三种借用：`borrow` 返回值仍在之后使用、同一调用里先借用的实参、捕获 listener 的 lambda 之后仍被
/// 调用。对照：借用在 close 之前结束时两个入口都通过检查。
#[test]
fn close_during_an_active_borrow_is_rejected_on_both_entries() {
    for (name, body) in [
        (
            "borrow return",
            "fun view(borrow owner: TcpListener): borrow TcpListener from owner = owner\n\
             fun f(own l: TcpListener): Unit {\n    borrow val v = view(l)\n    val c = l.close()\n    val a = v.localAddr()\n}",
        ),
        (
            "borrowed argument",
            "fun both(borrow a: TcpListener, own b: Result<Unit, NetError>): Unit {}\n\
             fun f(own l: TcpListener): Unit {\n    both(l, l.close())\n}",
        ),
        (
            "captured by a lambda",
            "fun f(own l: TcpListener): Unit {\n    val show = { -> l.localAddr() }\n    val c = l.close()\n    val a = show()\n}",
        ),
    ] {
        let source = format!("import koven.net.*\n{body}\nfun main(): Unit {{}}\n");
        for (entry, code, stderr) in check_both_entries(&source) {
            assert_eq!(code, Some(1), "{name} ({entry}): {stderr}");
            assert!(
                stderr.contains("error[L0135]")
                    && stderr.contains("move conflicts with an active loan")
                    && stderr.contains("conflicting loan starts here"),
                "{name} ({entry}): {stderr}"
            );
        }
    }
    let ended = "import koven.net.*\n\
        fun view(borrow owner: TcpListener): borrow TcpListener from owner = owner\n\
        fun f(own l: TcpListener): Unit {\n    borrow val v = view(l)\n    val a = v.localAddr()\n    val c = l.close()\n}\n\
        fun main(): Unit {}\n";
    for (entry, code, stderr) in check_both_entries(ended) {
        assert_eq!(
            code,
            Some(0),
            "borrow ended before close ({entry}): {stderr}"
        );
    }
}
