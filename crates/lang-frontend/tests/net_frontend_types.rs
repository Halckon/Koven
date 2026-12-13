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
const NET_FIXTURE: &str = "package koven.net\n\
public value class Listener(private val handle: NetHandle, private val fd: Long) {\n\
    public fun port(): Long {\n        return netLocalAddr(this.fd, 0)\n    }\n\
    public own fun close(): Int {\n        val (handle, fd) = this\n        return netClose(handle)\n    }\n\
}\n\
public fun openFd(): Long {\n    return netTcpOpen(0L, 2130706433L, 262144)\n}\n\
public fun adopt(fd: Long): Listener {\n    return Listener(netAdopt(fd), fd)\n}\n";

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
fun main(): Unit {\n    val fd = netTcpOpen(0L, 0L, 262144)\n    val status = netClose(netAdopt(fd))\n}\n";
    let (codes, _) = unit(user, NET_FIXTURE, true);
    for name in ["NetHandle", "netTcpOpen", "netClose", "netAdopt"] {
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

/// `netLocalAddr` 读描述符副本，不取 token（C8 前的过渡）；只有 `netClose` 改变 token 所有权。
#[test]
fn local_addr_reads_descriptor_copy_not_token() {
    let reuse = format!(
        "{NET_FIXTURE}\nfun reuse(fd: Long): Long {{\n    val h = netAdopt(fd)\n    val a = netLocalAddr(fd, 0)\n    val b = netLocalAddr(fd, 1)\n    val s = netClose(h)\n    return a + b\n}}\n"
    );
    let (codes, _) = unit("fun main(): Unit {}\n", &reuse, true);
    assert!(codes.is_empty(), "{codes:?}");

    let token = format!(
        "{NET_FIXTURE}\nfun viaToken(fd: Long): Long {{\n    val h = netAdopt(fd)\n    val a = netLocalAddr(h, 0)\n    val s = netClose(h)\n    return a\n}}\n"
    );
    let (codes, _) = unit("fun main(): Unit {}\n", &token, true);
    assert!(
        !codes.is_empty(),
        "netLocalAddr must not accept a NetHandle"
    );
}
