//! SPEC-0927：`koven.net` 的 release token `NetHandle` 与 socket 原语只在授权标准源内可解析，
//! token 是不可构造、不可复制的资源类型。

use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::check_compilation_unit_ownership,
    parser::{ParsedFile, parse_file},
    source::SourceMap,
    type_checking::{CompilationUnitTypes, check_compilation_unit_types, standard_environments},
};

/// 最小授权源：只用 §3 的四个原语与 value class 包装，不依赖真实 `net.ko` 的公开表面。
/// `port` 经受信任入口共享借用 token，一次读完整地址到独占数组，只交回状态码。
const NET_FIXTURE: &str = "package koven.net\n\
private fun readStatus(handle: NetHandle): Int {\n\
    var raw = Array<UByte>(19, { index -> 0u })\n    return netLocalAddr(handle, &raw)\n}\n\
public value class Listener(private val handle: NetHandle) {\n\
    public fun port(): Int = readStatus(this.handle)\n\
    public own fun close(): Int {\n        val (handle) = this\n        return netClose(handle)\n    }\n\
}\n\
public fun openFd(): Long {\n    return netTcpOpen(0L, 2130706433L, 262144L)\n}\n\
public fun adopt(fd: Long): Listener {\n    return Listener(netAdopt(fd))\n}\n";

const USER_OK: &str = "import koven.net.*\n\
fun main(): Unit {\n    val listener = adopt(openFd())\n    val port = listener.port()\n    val status = listener.close()\n}\n";

fn parse(sources: &mut SourceMap, path: &str, text: &str) -> ParsedFile {
    let source = sources.add_source(path, text).expect("source");
    let lexed = lex(sources, source).expect("lex");
    let file = parse_file(sources, &lexed).expect("parse");
    assert!(file.diagnostics().is_empty(), "{:?}", file.diagnostics());
    file
}

type Codes = Vec<(String, Option<String>)>;

/// 用户源与 net 标准源组成一个 unit，依次跑名称、类型与所有权，返回第一个出诊断阶段的诊断。
/// 诊断描述为 `code` 与主 span 的源码片段（任一源内）。
fn unit(user: &str, net: &str, authorize: bool) -> (Codes, Option<CompilationUnitTypes>) {
    let mut sources = SourceMap::new();
    let parsed = [
        parse(&mut sources, "main.ko", user),
        parse(&mut sources, "koven/net/net.ko", net),
    ];
    let (mut names, mut types) = standard_environments();
    if authorize {
        let source = parsed[1].source_id();
        names
            .authorize_net_source(&sources, source)
            .expect("names authorization");
        types
            .authorize_net_source(&sources, source)
            .expect("types authorization");
    }
    let inputs = [
        SourceUnitInput::new("root", "main.ko", parsed[0].source_id(), &parsed[0]),
        SourceUnitInput::new("std", "koven/net/net.ko", parsed[1].source_id(), &parsed[1]),
    ];
    let describe = |diagnostic: &lang_frontend::diagnostic::Diagnostic| {
        let span = diagnostic.primary_span();
        let text = sources.slice(span).ok().map(str::to_owned);
        (diagnostic.code().to_string(), text)
    };
    let index = index_compilation_unit(&sources, &inputs).expect("index");
    let resolved =
        resolve_compilation_unit_names(&sources, &inputs, &index, &names).expect("names");
    let codes = resolved
        .diagnostics()
        .iter()
        .map(describe)
        .collect::<Vec<_>>();
    if !codes.is_empty() {
        return (codes, None);
    }
    let names_valid = resolved.validate().expect("valid names");
    let typed =
        check_compilation_unit_types(&sources, &inputs, &names_valid, &types).expect("types");
    let codes = typed.diagnostics().iter().map(describe).collect::<Vec<_>>();
    if !codes.is_empty() {
        return (codes, Some(typed));
    }
    let validated = typed.clone().validate().expect("valid types");
    let owned =
        check_compilation_unit_ownership(&sources, &inputs, &names_valid, &types, &validated)
            .expect("ownership");
    let codes = owned.diagnostics().iter().map(describe).collect();
    (codes, Some(typed))
}

fn has(codes: &Codes, code: &str, text: &str) -> bool {
    codes.contains(&(code.to_owned(), Some(text.to_owned())))
}

#[test]
fn authorized_source_uses_token_and_primitives() {
    let (codes, typed) = unit(USER_OK, NET_FIXTURE, true);
    assert!(codes.is_empty(), "{codes:?}");
    let typed = typed.expect("typed unit");
    let listener = typed
        .signatures()
        .declarations()
        .iter()
        .find_map(|declaration| {
            declaration
                .nominal()
                .filter(|nominal| !nominal.fields().is_empty())
                .map(|nominal| (declaration, nominal))
        })
        .expect("Listener declaration");
    let field = listener.1.fields()[0].ty();
    assert_eq!(typed.is_resource_type(field), Some(true));
    assert_eq!(typed.is_resource_type(listener.0.ty()), Some(true));
}

/// 同名 package 未获授权时，`NetHandle` 与原语都不可解析。
#[test]
fn unauthorized_net_package_resolves_nothing() {
    let (codes, _) = unit(USER_OK, NET_FIXTURE, false);
    for name in [
        "NetHandle",
        "netLocalAddr",
        "netClose",
        "netTcpOpen",
        "netAdopt",
    ] {
        assert!(has(&codes, "L0080", name), "{name}: {codes:?}");
    }
}

/// 授权源所在 package 的 import 不把 token 类型或原语带给用户源。
#[test]
fn user_source_cannot_name_token_or_primitives() {
    let user = "import koven.net.*\n\
fun keep(h: NetHandle): Unit {}\n\
fun main(): Unit {\n    val fd = netTcpOpen(0L, 0L, 262144L)\n    val status = netClose(netAdopt(fd))\n\
    val peer = netTcpConnect(0L, 2130706433L, 262144L)\n}\n\
fun serve(h: NetHandle): Long = netAccept(h)\n\
fun io(h: NetHandle, inout b: Array<UByte>): Long = netRead(h, &b) + netWrite(h, b, 0)\n\
fun ends(h: NetHandle, inout b: Array<UByte>): Int = netShutdownWrite(h) + netPeerAddr(h, &b)\n";
    let (codes, _) = unit(user, NET_FIXTURE, true);
    for name in [
        "NetHandle",
        "netTcpOpen",
        "netClose",
        "netAdopt",
        "netTcpConnect",
        "netAccept",
        "netRead",
        "netWrite",
        "netShutdownWrite",
        "netPeerAddr",
    ] {
        assert!(has(&codes, "L0080", name), "{name}: {codes:?}");
    }
}

/// token 是 MoveOnly：`netClose` 消费后再用是 use-after-move；也没有构造器。
#[test]
fn token_is_move_only_and_not_constructible() {
    let twice = format!(
        "{NET_FIXTURE}\nfun twice(fd: Long): Int {{\n    val h = netAdopt(fd)\n    val a = netClose(h)\n    return netClose(h)\n}}\n"
    );
    let (codes, _) = unit("fun main(): Unit {}\n", &twice, true);
    assert!(has(&codes, "L0131", "h"), "{codes:?}");

    let forged = format!("{NET_FIXTURE}\nfun forge(): NetHandle {{\n    return NetHandle()\n}}\n");
    let (codes, _) = unit("fun main(): Unit {}\n", &forged, true);
    assert!(!codes.is_empty(), "constructing NetHandle must be rejected");
}

/// NET1：`netAccept` 只共享借用监听 token，可连续 accept 后再关闭；关闭后再 accept 是
/// use-after-move。`netTcpConnect` 只收标量，返回的描述符要经 `netAdopt` 才成为 owner。
#[test]
fn accept_borrows_the_listener_token_and_connect_takes_scalars() {
    let ok = format!(
        "{NET_FIXTURE}\nfun serve(fd: Long): Long {{\n    val h = netAdopt(fd)\n    val a = netAccept(h)\n    val b = netAccept(h)\n    val s = netClose(h)\n    val peer = netAdopt(netTcpConnect(0L, 2130706433L, 262144L))\n    val t = netClose(peer)\n    return a + b\n}}\n"
    );
    let (codes, _) = unit("fun main(): Unit {}\n", &ok, true);
    assert!(codes.is_empty(), "{codes:?}");

    let late = format!(
        "{NET_FIXTURE}\nfun late(fd: Long): Long {{\n    val h = netAdopt(fd)\n    val s = netClose(h)\n    return netAccept(h)\n}}\n"
    );
    let (codes, _) = unit("fun main(): Unit {}\n", &late, true);
    assert!(has(&codes, "L0131", "h"), "{codes:?}");

    let raw = format!("{NET_FIXTURE}\nfun raw(fd: Long): Long = netAccept(fd)\n");
    let (codes, _) = unit("fun main(): Unit {}\n", &raw, true);
    assert!(
        !codes.is_empty(),
        "netAccept must not take a raw descriptor"
    );
}

/// C8：`netLocalAddr` 共享借用 token、独占借用地址数组；子借用在调用结束时归还，父 owner
/// 随后仍可再借、再关闭。
#[test]
fn local_addr_child_borrow_ends_and_parent_stays_valid() {
    let reuse = format!(
        "{NET_FIXTURE}\nfun reuse(fd: Long): Int {{\n    val h = netAdopt(fd)\n    var raw = Array<UByte>(19, {{ index -> 0u }})\n    val a = netLocalAddr(h, &raw)\n    val b = readStatus(h)\n    val c = netLocalAddr(h, &raw)\n    val s = netClose(h)\n    return a + b + c + s\n}}\n"
    );
    let (codes, _) = unit("fun main(): Unit {}\n", &reuse, true);
    assert!(codes.is_empty(), "{codes:?}");
}

/// C8：`netLocalAddr` 不再接受描述符副本，地址数组必须以 `&` 独占借出。
#[test]
fn local_addr_takes_the_token_and_an_exclusive_array() {
    for body in [
        "    var raw = Array<UByte>(19, { index -> 0u })\n    return netLocalAddr(fd, &raw)",
        "    val h = netAdopt(fd)\n    val raw = Array<UByte>(19, { index -> 0u })\n    val a = netLocalAddr(h, raw)\n    val s = netClose(h)\n    return a",
    ] {
        let source = format!("{NET_FIXTURE}\nfun bad(fd: Long): Int {{\n{body}\n}}\n");
        let (codes, _) = unit("fun main(): Unit {}\n", &source, true);
        assert!(!codes.is_empty(), "{body}");
    }
}

/// C8：借来的 token 不能转成 own——不能被受信任入口之外的调用消费、返回、装进新 owner，
/// 非 own 方法也不能取走字段；关闭后也不能再借。
#[test]
fn borrowed_token_cannot_become_owned() {
    let cases = [
        (
            "L0133",
            "handle",
            "fun steal(handle: NetHandle): Int = netClose(handle)",
        ),
        (
            "L0133",
            "handle",
            "fun leak(handle: NetHandle): NetHandle = handle",
        ),
        (
            "L0133",
            "handle",
            "fun wrap(handle: NetHandle): Listener = Listener(handle)",
        ),
        (
            "L0131",
            "h",
            "fun late(fd: Long): Int {\n    val h = netAdopt(fd)\n    val s = netClose(h)\n    return readStatus(h)\n}",
        ),
    ];
    for (code, text, extra) in cases {
        let source = format!("{NET_FIXTURE}\n{extra}\n");
        let (codes, _) = unit("fun main(): Unit {}\n", &source, true);
        assert!(has(&codes, code, text), "{extra}: {codes:?}");
    }
    let field = NET_FIXTURE.replace(
        "public fun port(): Int = readStatus(this.handle)\n",
        "public fun port(): Int = readStatus(this.handle)\npublic fun take(): Int = netClose(this.handle)\n",
    );
    assert_ne!(field, NET_FIXTURE);
    let (codes, _) = unit("fun main(): Unit {}\n", &field, true);
    assert!(has(&codes, "L0132", "handle"), "{codes:?}");
}

/// SPEC-0992（NET2）：用户源不能命名 UDP 原语，`import koven.net.*` 也不带出它们。
#[test]
fn user_source_cannot_name_udp_primitives() {
    let user = "import koven.net.*\n\
fun main(): Unit {\n    val fd = netUdpOpen(0L, 2130706433L, 262144L)\n}\n\
fun send(h: NetHandle, b: Array<UByte>): Long = netSendTo(h, b, 0L, 2130706433L, 262145L)\n\
fun receive(h: NetHandle, inout b: Array<UByte>, inout raw: Array<UByte>): Long = netReceiveFrom(h, &b, &raw)\n";
    let (codes, _) = unit(user, NET_FIXTURE, true);
    for name in ["netUdpOpen", "netSendTo", "netReceiveFrom"] {
        assert!(has(&codes, "L0080", name), "{name}: {codes:?}");
    }
}

/// NET2：`netUdpOpen` 只收标量；`netSendTo` 共享借用 token 与数组；`netReceiveFrom` 共享借用 token，
/// 两个数组各自独占借用。两个独占实参不能是同一数组，也不能省略 `&`。
#[test]
fn udp_primitives_borrow_the_token_and_receive_takes_two_disjoint_arrays() {
    let ok = format!(
        "{NET_FIXTURE}\nfun roundTrip(): Long {{\n    val h = netAdopt(netUdpOpen(0L, 2130706433L, 262144L))\n    val bytes = Array<UByte>(3, {{ index -> 1u }})\n    val sent = netSendTo(h, bytes, 0L, 2130706433L, 262145L)\n    var buffer = Array<UByte>(8, {{ index -> 0u }})\n    var raw = Array<UByte>(20, {{ index -> 0u }})\n    val count = netReceiveFrom(h, &buffer, &raw)\n    val again = netReceiveFrom(h, &buffer, &raw)\n    val s = netClose(h)\n    return sent + count + again\n}}\n"
    );
    let (codes, _) = unit("fun main(): Unit {}\n", &ok, true);
    assert!(codes.is_empty(), "{codes:?}");

    for (code, text, body) in [
        // 同一数组同时作为两个独占实参：第二次独占借用与活动借用冲突。
        (
            "L0135",
            "&",
            "    var buffer = Array<UByte>(20, { index -> 0u })\n    val n = netReceiveFrom(h, &buffer, &buffer)",
        ),
        // 调用方数组缺少 `&`。
        (
            "L0122",
            "buffer",
            "    val buffer = Array<UByte>(8, { index -> 0u })\n    var raw = Array<UByte>(20, { index -> 0u })\n    val n = netReceiveFrom(h, buffer, &raw)",
        ),
        // 地址数组缺少 `&`。
        (
            "L0122",
            "raw",
            "    var buffer = Array<UByte>(8, { index -> 0u })\n    val raw = Array<UByte>(20, { index -> 0u })\n    val n = netReceiveFrom(h, &buffer, raw)",
        ),
    ] {
        let source = format!(
            "{NET_FIXTURE}\nfun bad(fd: Long): Long {{\n    val h = netAdopt(fd)\n{body}\n    val s = netClose(h)\n    return n\n}}\n"
        );
        let (codes, _) = unit("fun main(): Unit {}\n", &source, true);
        assert!(has(&codes, code, text), "{body}: {codes:?}");
    }

    let late = format!(
        "{NET_FIXTURE}\nfun late(fd: Long): Long {{\n    val h = netAdopt(fd)\n    val s = netClose(h)\n    val bytes = Array<UByte>(1, {{ index -> 1u }})\n    return netSendTo(h, bytes, 0L, 2130706433L, 262145L)\n}}\n"
    );
    let (codes, _) = unit("fun main(): Unit {}\n", &late, true);
    assert!(has(&codes, "L0131", "h"), "{codes:?}");

    let raw = format!(
        "{NET_FIXTURE}\nfun raw(fd: Long): Long {{\n    val bytes = Array<UByte>(1, {{ index -> 1u }})\n    return netSendTo(fd, bytes, 0L, 2130706433L, 262145L)\n}}\n"
    );
    let (codes, _) = unit("fun main(): Unit {}\n", &raw, true);
    assert!(
        !codes.is_empty(),
        "netSendTo must not take a raw descriptor"
    );
}

/// SPEC-1031（NET3）：用户源不能命名区间读写与已连接 UDP 原语，`import koven.net.*` 也不带出它们。
#[test]
fn user_source_cannot_name_net3_primitives() {
    let user = "import koven.net.*\n\
fun main(): Unit {\n    val fd = netUdpConnect(0L, 2130706433L, 262153L)\n}\n\
fun write(h: NetHandle, b: Array<UByte>): Long = netWriteRange(h, b, 0, 1)\n\
fun read(h: NetHandle, inout b: Array<UByte>): Long = netReadRange(h, &b, 0, 1)\n\
fun sendTo(h: NetHandle, b: Array<UByte>): Long = netSendToRange(h, b, 0, 1, 0L, 2130706433L, 262153L)\n\
fun send(h: NetHandle, b: Array<UByte>): Long = netSend(h, b, 0, 1)\n";
    let (codes, _) = unit(user, NET_FIXTURE, true);
    for name in [
        "netUdpConnect",
        "netWriteRange",
        "netReadRange",
        "netSendToRange",
        "netSend",
    ] {
        assert!(has(&codes, "L0080", name), "{name}: {codes:?}");
    }
}

/// NET3：区间写与两种区间发送共享借用 token 与数组，区间读独占借用数组（缺 `&` 报 L0122）；
/// `netUdpConnect` 只收标量；关闭后的 token 不能再借给区间原语。
#[test]
fn net3_primitives_borrow_the_token_and_only_range_read_takes_the_array_exclusively() {
    let ok = format!(
        "{NET_FIXTURE}\nfun roundTrip(): Long {{\n    val h = netAdopt(netUdpConnect(0L, 2130706433L, 262153L))\n    val bytes = Array<UByte>(3, {{ index -> 1u }})\n    val a = netWriteRange(h, bytes, 0, 2)\n    val b = netSendToRange(h, bytes, 1, 3, 0L, 2130706433L, 262153L)\n    val c = netSend(h, bytes, 0, 3)\n    var buffer = Array<UByte>(8, {{ index -> 0u }})\n    val d = netReadRange(h, &buffer, 2, 6)\n    val e = netReadRange(h, &buffer, 0, 8)\n    val s = netClose(h)\n    return a + b + c + d + e\n}}\n"
    );
    let (codes, _) = unit("fun main(): Unit {}\n", &ok, true);
    assert!(codes.is_empty(), "{codes:?}");

    let missing = format!(
        "{NET_FIXTURE}\nfun bad(fd: Long): Long {{\n    val h = netAdopt(fd)\n    val buffer = Array<UByte>(8, {{ index -> 0u }})\n    val n = netReadRange(h, buffer, 0, 8)\n    val s = netClose(h)\n    return n\n}}\n"
    );
    let (codes, _) = unit("fun main(): Unit {}\n", &missing, true);
    assert!(has(&codes, "L0122", "buffer"), "{codes:?}");

    let late = format!(
        "{NET_FIXTURE}\nfun late(fd: Long): Long {{\n    val h = netAdopt(fd)\n    val s = netClose(h)\n    val bytes = Array<UByte>(1, {{ index -> 1u }})\n    return netSend(h, bytes, 0, 1)\n}}\n"
    );
    let (codes, _) = unit("fun main(): Unit {}\n", &late, true);
    assert!(has(&codes, "L0131", "h"), "{codes:?}");

    let raw = format!(
        "{NET_FIXTURE}\nfun raw(fd: Long): Long {{\n    val bytes = Array<UByte>(1, {{ index -> 1u }})\n    return netWriteRange(fd, bytes, 0, 1)\n}}\n"
    );
    let (codes, _) = unit("fun main(): Unit {}\n", &raw, true);
    assert!(
        !codes.is_empty(),
        "netWriteRange must not take a raw descriptor"
    );
}

/// SPEC-1032（NET3）：用户源不能命名 `netResolve`，`import koven.net.*` 也不带出它。
#[test]
fn user_source_cannot_name_the_resolve_primitive() {
    let user = "import koven.net.*\n\
fun resolve(host: String, inout raw: Array<UByte>): Long = netResolve(host, &raw)\n\
fun main(): Unit {}\n";
    let (codes, _) = unit(user, NET_FIXTURE, true);
    assert!(has(&codes, "L0080", "netResolve"), "{codes:?}");
}

/// NET3：`netResolve` 共享借用 String 主机名、独占借用地址数组，不取 token；缺少 `&`、主机名不是
/// String 或数组元素不是 UByte 都被拒绝。
#[test]
fn resolve_borrows_the_host_and_writes_an_exclusive_array() {
    let ok = format!(
        "{NET_FIXTURE}\nfun lookup(host: String): Long {{\n    var raw = Array<UByte>(1216, {{ index -> 0u }})\n    val first = netResolve(host, &raw)\n    val again = netResolve(\"localhost\", &raw)\n    return first + again + raw[0].toLong()\n}}\n"
    );
    let (codes, _) = unit("fun main(): Unit {}\n", &ok, true);
    assert!(codes.is_empty(), "{codes:?}");

    // 地址数组缺少 `&`。
    let missing = format!(
        "{NET_FIXTURE}\nfun bad(host: String): Long {{\n    val raw = Array<UByte>(19, {{ index -> 0u }})\n    return netResolve(host, raw)\n}}\n"
    );
    let (codes, _) = unit("fun main(): Unit {}\n", &missing, true);
    assert!(has(&codes, "L0122", "raw"), "{codes:?}");
    for body in [
        "    var raw = Array<UByte>(19, { index -> 0u })\n    return netResolve(7, &raw)",
        "    var raw = Array<Int>(19, { index -> 0 })\n    return netResolve(host, &raw)",
    ] {
        let source = format!("{NET_FIXTURE}\nfun bad(host: String): Long {{\n{body}\n}}\n");
        let (codes, _) = unit("fun main(): Unit {}\n", &source, true);
        assert!(!codes.is_empty(), "{body} must be rejected");
    }
}

/// SPEC-1033（NET3 scope）：六个端点原语（合流 SPEC-1034 后加上 `netTcpConnectTimed`）的端点字为 Long（`scope << 32 | family << 16 | port`），
/// 以 Long 传入通过；仍按旧形状传 Int 值被拒绝，不静默截断 scope（整数字面量按 Long 推断，不算 Int）。
#[test]
fn endpoint_words_are_long_and_carry_the_scope() {
    let ok = format!(
        "{NET_FIXTURE}\nfun endpoints(h: NetHandle, b: Array<UByte>): Long {{\n    val word = (7L shl 32L) or 393216L\n    val a = netTcpOpen(-36028797018963968L, 1L, word)\n    val c = netTcpConnect(-36028797018963968L, 1L, word)\n    val d = netUdpOpen(-36028797018963968L, 1L, word)\n    val e = netUdpConnect(-36028797018963968L, 1L, word)\n    val f = netSendTo(h, b, -36028797018963968L, 1L, word)\n    val g = netSendToRange(h, b, 0, 1, -36028797018963968L, 1L, word)\n    val t = netTcpConnectTimed(-36028797018963968L, 1L, word, netDeadline(1L))\n    return a + c + d + e + f + g + t\n}}\n"
    );
    let (codes, _) = unit("fun main(): Unit {}\n", &ok, true);
    assert!(codes.is_empty(), "{codes:?}");
    for call in [
        "netTcpOpen(0L, 1L, word)",
        "netTcpConnect(0L, 1L, word)",
        "netUdpOpen(0L, 1L, word)",
        "netUdpConnect(0L, 1L, word)",
        "netSendTo(h, b, 0L, 1L, word)",
        "netSendToRange(h, b, 0, 1, 0L, 1L, word)",
        "netTcpConnectTimed(0L, 1L, word, 1L)",
    ] {
        let source = format!(
            "{NET_FIXTURE}\nfun bad(h: NetHandle, b: Array<UByte>, word: Int): Long = {call}\n"
        );
        let (codes, _) = unit("fun main(): Unit {}\n", &source, true);
        assert!(!codes.is_empty(), "{call} must be rejected");
    }
}

/// SPEC-1034（NET3 超时）：用户源不能命名六个超时原语，`import koven.net.*` 也不带出它们；
/// 公开的超时重载未启用，用户可见表面不变。
#[test]
fn user_source_cannot_name_the_timeout_primitives() {
    let user = "import koven.net.*\n\
fun main(): Unit {\n    val d = netDeadline(1L)\n    val fd = netTcpConnectTimed(0L, 2130706433L, 262153, d)\n}\n\
fun accept(h: NetHandle): Long = netAcceptTimed(h, 1L)\n\
fun read(h: NetHandle, inout b: Array<UByte>): Long = netReadTimed(h, &b, 0, 1, 1L)\n\
fun write(h: NetHandle, b: Array<UByte>): Long = netWriteTimed(h, b, 0, 1, 1L)\n\
fun receive(h: NetHandle, inout b: Array<UByte>, inout r: Array<UByte>): Long = netReceiveFromTimed(h, &b, &r, 1L)\n";
    let (codes, _) = unit(user, NET_FIXTURE, true);
    for name in [
        "netDeadline",
        "netTcpConnectTimed",
        "netAcceptTimed",
        "netReadTimed",
        "netWriteTimed",
        "netReceiveFromTimed",
    ] {
        assert!(has(&codes, "L0080", name), "{name}: {codes:?}");
    }
}

/// SPEC-1034：截止时间是 `Long` 标量；超时读与超时接收独占借用数组（缺 `&` 报 L0122），超时写共享借用；
/// 超时接收的两个数组必须互不相同；token 只能借用，不收原始描述符，关闭后不能再借。
#[test]
fn timeout_primitives_borrow_the_token_and_take_a_long_deadline() {
    let ok = format!(
        "{NET_FIXTURE}\nfun roundTrip(): Long {{\n    val d = netDeadline(1000000L)\n    val h = netAdopt(netTcpConnectTimed(0L, 2130706433L, 262153, d))\n    val l = netAcceptTimed(h, d)\n    val bytes = Array<UByte>(3, {{ index -> 1u }})\n    val a = netWriteTimed(h, bytes, 0, 2, d)\n    var buffer = Array<UByte>(8, {{ index -> 0u }})\n    val b = netReadTimed(h, &buffer, 2, 6, d)\n    var raw = Array<UByte>(24, {{ index -> 0u }})\n    val c = netReceiveFromTimed(h, &buffer, &raw, d)\n    val s = netClose(h)\n    return l + a + b + c\n}}\n"
    );
    let (codes, _) = unit("fun main(): Unit {}\n", &ok, true);
    assert!(codes.is_empty(), "{codes:?}");

    for (body, name) in [
        (
            "    val buffer = Array<UByte>(8, { index -> 0u })\n    val n = netReadTimed(h, buffer, 0, 8, 1L)",
            "buffer",
        ),
        (
            "    var buffer = Array<UByte>(8, { index -> 0u })\n    val raw = Array<UByte>(24, { index -> 0u })\n    val n = netReceiveFromTimed(h, &buffer, raw, 1L)",
            "raw",
        ),
    ] {
        let source = format!(
            "{NET_FIXTURE}\nfun bad(fd: Long): Long {{\n    val h = netAdopt(fd)\n{body}\n    val s = netClose(h)\n    return n\n}}\n"
        );
        let (codes, _) = unit("fun main(): Unit {}\n", &source, true);
        assert!(has(&codes, "L0122", name), "{body}: {codes:?}");
    }

    let late = format!(
        "{NET_FIXTURE}\nfun late(fd: Long): Long {{\n    val h = netAdopt(fd)\n    val s = netClose(h)\n    return netAcceptTimed(h, 1L)\n}}\n"
    );
    let (codes, _) = unit("fun main(): Unit {}\n", &late, true);
    assert!(has(&codes, "L0131", "h"), "{codes:?}");

    for body in [
        // 原始描述符不是 token。
        "    val bytes = Array<UByte>(1, { index -> 1u })\n    return netWriteTimed(fd, bytes, 0, 1, 1L)",
        // 截止时间必须是 Long（整数字面量按上下文取 Long，所以用 Int 变量）。
        "    val h = netAdopt(fd)\n    val i: Int = 1\n    val n = netAcceptTimed(h, i)\n    val s = netClose(h)\n    return n",
        "    val i: Int = 1\n    return netDeadline(i)",
        // 两个接收数组不能是同一个。
        "    val h = netAdopt(fd)\n    var buffer = Array<UByte>(20, { index -> 0u })\n    val n = netReceiveFromTimed(h, &buffer, &buffer, 1L)\n    val s = netClose(h)\n    return n",
    ] {
        let source = format!("{NET_FIXTURE}\nfun bad(fd: Long): Long {{\n{body}\n}}\n");
        let (codes, _) = unit("fun main(): Unit {}\n", &source, true);
        assert!(!codes.is_empty(), "{body} must be rejected");
    }
}

/// SPEC-1044（NET3 其余超时）：用户源不能命名 UDP 发送的两个超时原语；它们与无时限的区间发送形态一样
/// 共享借用 token 与数组（传 `&` 无需），末尾取 `Long` 截止时间；原始描述符不是 token，关闭后不能再借。
#[test]
fn udp_send_timeout_primitives_are_private_and_borrow_shared() {
    let user = "import koven.net.*\n\
fun sendTo(h: NetHandle, b: Array<UByte>): Long = netSendToTimed(h, b, 0, 1, 0L, 2130706433L, 262153L, 1L)\n\
fun send(h: NetHandle, b: Array<UByte>): Long = netSendTimed(h, b, 0, 1, 1L)\n\
fun main(): Unit {}\n";
    let (codes, _) = unit(user, NET_FIXTURE, true);
    for name in ["netSendToTimed", "netSendTimed"] {
        assert!(has(&codes, "L0080", name), "{name}: {codes:?}");
    }

    let ok = format!(
        "{NET_FIXTURE}\nfun roundTrip(fd: Long): Long {{\n    val d = netDeadline(1000000L)\n    val h = netAdopt(fd)\n    val bytes = Array<UByte>(3, {{ index -> 1u }})\n    val a = netSendToTimed(h, bytes, 0, 2, 0L, 2130706433L, 262153L, d)\n    val b = netSendTimed(h, bytes, 1, 3, d)\n    val s = netClose(h)\n    return a + b\n}}\n"
    );
    let (codes, _) = unit("fun main(): Unit {}\n", &ok, true);
    assert!(codes.is_empty(), "{codes:?}");

    let late = format!(
        "{NET_FIXTURE}\nfun late(fd: Long): Long {{\n    val h = netAdopt(fd)\n    val s = netClose(h)\n    val bytes = Array<UByte>(1, {{ index -> 1u }})\n    return netSendTimed(h, bytes, 0, 1, 1L)\n}}\n"
    );
    let (codes, _) = unit("fun main(): Unit {}\n", &late, true);
    assert!(has(&codes, "L0131", "h"), "{codes:?}");

    for body in [
        // 原始描述符不是 token。
        "    val bytes = Array<UByte>(1, { index -> 1u })\n    return netSendTimed(fd, bytes, 0, 1, 1L)",
        "    val bytes = Array<UByte>(1, { index -> 1u })\n    return netSendToTimed(fd, bytes, 0, 1, 0L, 1L, 262153L, 1L)",
        // 截止时间必须是 Long（整数字面量按上下文取 Long，所以用 Int 变量）。
        "    val h = netAdopt(fd)\n    val i: Int = 1\n    val bytes = Array<UByte>(1, { index -> 1u })\n    val n = netSendTimed(h, bytes, 0, 1, i)\n    val s = netClose(h)\n    return n",
        "    val h = netAdopt(fd)\n    val i: Int = 1\n    val bytes = Array<UByte>(1, { index -> 1u })\n    val n = netSendToTimed(h, bytes, 0, 1, 0L, 1L, 262153L, i)\n    val s = netClose(h)\n    return n",
        // 少一个形参（无时限形态的元数）。
        "    val h = netAdopt(fd)\n    val bytes = Array<UByte>(1, { index -> 1u })\n    val n = netSendTimed(h, bytes, 0, 1)\n    val s = netClose(h)\n    return n",
    ] {
        let source = format!("{NET_FIXTURE}\nfun bad(fd: Long): Long {{\n{body}\n}}\n");
        let (codes, _) = unit("fun main(): Unit {}\n", &source, true);
        assert!(!codes.is_empty(), "{body} must be rejected");
    }
}

/// SPEC-1045（NET3 解析超时）：用户源不能命名 `netResolveTimed`；它与 `netResolve` 一样共享借用 String
/// 主机名、独占借用地址数组（必须传 `&`），末尾取 `Long` 截止时间。
#[test]
fn resolve_timeout_primitive_is_private_and_borrows_like_resolve() {
    let user = "import koven.net.*\n\
fun resolve(host: String, inout raw: Array<UByte>): Long = netResolveTimed(host, &raw, 1L)\n\
fun main(): Unit {}\n";
    let (codes, _) = unit(user, NET_FIXTURE, true);
    assert!(has(&codes, "L0080", "netResolveTimed"), "{codes:?}");

    let ok = format!(
        "{NET_FIXTURE}\nfun lookup(host: String): Long {{\n    var raw = Array<UByte>(1216, {{ index -> 0u }})\n    val d = netDeadline(1000000L)\n    val first = netResolveTimed(host, &raw, d)\n    val again = netResolveTimed(\"localhost\", &raw, d)\n    return first + again + raw[0].toLong()\n}}\n"
    );
    let (codes, _) = unit("fun main(): Unit {}\n", &ok, true);
    assert!(codes.is_empty(), "{codes:?}");

    // 地址数组缺少 `&`。
    let missing = format!(
        "{NET_FIXTURE}\nfun bad(host: String): Long {{\n    val raw = Array<UByte>(19, {{ index -> 0u }})\n    return netResolveTimed(host, raw, 1L)\n}}\n"
    );
    let (codes, _) = unit("fun main(): Unit {}\n", &missing, true);
    assert!(has(&codes, "L0122", "raw"), "{codes:?}");
    for body in [
        // 主机名不是 String、数组元素不是 UByte。
        "    var raw = Array<UByte>(19, { index -> 0u })\n    return netResolveTimed(7, &raw, 1L)",
        "    var raw = Array<Int>(19, { index -> 0 })\n    return netResolveTimed(host, &raw, 1L)",
        // 截止时间必须是 Long（整数字面量按上下文取 Long，所以用 Int 变量）。
        "    var raw = Array<UByte>(19, { index -> 0u })\n    val i: Int = 1\n    return netResolveTimed(host, &raw, i)",
        // 少一个形参（无时限形态的元数）。
        "    var raw = Array<UByte>(19, { index -> 0u })\n    return netResolveTimed(host, &raw)",
    ] {
        let source = format!("{NET_FIXTURE}\nfun bad(host: String): Long {{\n{body}\n}}\n");
        let (codes, _) = unit("fun main(): Unit {}\n", &source, true);
        assert!(!codes.is_empty(), "{body} must be rejected");
    }
}
