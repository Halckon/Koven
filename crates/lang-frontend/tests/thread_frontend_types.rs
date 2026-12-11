//! SPEC-0915：`koven.concurrent` 导出的 `Thread<T>` 的名称来源与资源归类。

use lang_frontend::{
    lexer::lex,
    name_resolution::{
        SourceUnitId, SourceUnitInput, SourceUnitKey, ValidatedCompilationUnitNames,
        index_compilation_unit, resolve_compilation_unit_names,
    },
    ownership_checking::{
        CompilationUnitOwnership, UnitDropPoint, UnitDropTarget, check_compilation_unit_ownership,
    },
    parser::{ParsedFile, parse_file},
    source::SourceMap,
    type_checking::{CompilationUnitTypes, check_compilation_unit_types, standard_environments},
};

const CONCURRENT: &str = include_str!("../../lang-std/koven/concurrent/concurrent.ko");

const HOLDER: &str = "import koven.concurrent.*\n\
class Holder(val worker: Thread<Int>)\n\
fun main(): Unit {\n    val worker = thread(move { 1 })\n}\n";

fn parse(sources: &mut SourceMap, path: &str, text: &str) -> ParsedFile {
    let source = sources.add_source(path, text).expect("source");
    let lexed = lex(sources, source).expect("lex");
    let file = parse_file(sources, &lexed).expect("parse");
    assert!(file.diagnostics().is_empty(), "{:?}", file.diagnostics());
    file
}

/// 用户源与 concurrent 标准源组成一个 unit；`authorize` 决定宿主是否授权后者。
/// 诊断返回为 `code` 与（主 span 位于用户源时的）源码片段，以区分标准源自身的诊断。
fn unit(
    user: &str,
    authorize: bool,
) -> (Vec<(String, Option<String>)>, Option<CompilationUnitTypes>) {
    let mut sources = SourceMap::new();
    let parsed = [
        parse(&mut sources, "main.ko", user),
        parse(&mut sources, "koven/concurrent/concurrent.ko", CONCURRENT),
    ];
    let (mut names, mut types) = standard_environments();
    if authorize {
        let concurrent = parsed[1].source_id();
        names
            .authorize_concurrent_source(&sources, concurrent)
            .expect("names authorization");
        types
            .authorize_concurrent_source(&sources, concurrent)
            .expect("types authorization");
    }
    let inputs = [
        SourceUnitInput::new("root", "main.ko", parsed[0].source_id(), &parsed[0]),
        SourceUnitInput::new(
            "std",
            "koven/concurrent/concurrent.ko",
            parsed[1].source_id(),
            &parsed[1],
        ),
    ];
    let index = index_compilation_unit(&sources, &inputs).expect("index");
    let resolved =
        resolve_compilation_unit_names(&sources, &inputs, &index, &names).expect("names");
    let user = parsed[0].source_id();
    let describe = |diagnostic: &lang_frontend::diagnostic::Diagnostic| {
        let span = diagnostic.primary_span();
        let text =
            (span.source_id() == user).then(|| sources.slice(span).expect("span text").to_owned());
        (diagnostic.code().to_string(), text)
    };
    let codes = resolved
        .diagnostics()
        .iter()
        .map(describe)
        .collect::<Vec<_>>();
    if !codes.is_empty() {
        return (codes, None);
    }
    let names = resolved.validate().expect("valid names");
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).expect("types");
    let codes = typed.diagnostics().iter().map(describe).collect();
    (codes, Some(typed))
}

/// 隐式 join 有可观察的阻塞效果：`Thread<T>` 与含它的 class 都是资源类型，按词法作用域析构。
#[test]
fn thread_and_its_holders_are_resource_types() {
    let (codes, typed) = unit(HOLDER, true);
    assert!(codes.is_empty(), "{codes:?}");
    let typed = typed.expect("typed unit");
    let holder = typed
        .signatures()
        .declarations()
        .iter()
        .find_map(|declaration| declaration.nominal().map(|nominal| (declaration, nominal)))
        .expect("Holder declaration");
    let field = holder.1.fields()[0].ty();
    assert_eq!(typed.is_resource_type(field), Some(true));
    assert_eq!(typed.is_resource_type(holder.0.ty()), Some(true));
}

/// 导出绑定宿主授权的实际源：同名 package 未获授权时，用户源里的 `Thread` 本身不可解析
/// （只看标准源中原语的 L0080 不够——那即便 `Thread` 泄漏也照样出现）。
#[test]
fn unauthorized_concurrent_package_exports_nothing() {
    let (codes, _) = unit(HOLDER, false);
    let unresolved_thread = ("L0080".to_owned(), Some("Thread".to_owned()));
    assert!(codes.contains(&unresolved_thread), "{codes:?}");
}

struct CheckedConcurrentEntry {
    sources: SourceMap,
    user_parsed: ParsedFile,
    user_unit: SourceUnitId,
    names: ValidatedCompilationUnitNames,
    typed: CompilationUnitTypes,
    owned: CompilationUnitOwnership,
}

/// 在 `MemoryDocument`（单文档授权 `koven.concurrent`）与 `Rooted`（用户源 + 授权标准源）
/// 两入口运行完整名称、类型与所有权检查。
fn check_both_concurrent_entries(user_body: &str) -> [CheckedConcurrentEntry; 2] {
    [false, true].map(|rooted| {
        let mut sources = SourceMap::new();
        let (mut names_env, mut types_env) = standard_environments();
        if rooted {
            let user_text = format!("import koven.concurrent.*\n{user_body}");
            let user_parsed = parse(&mut sources, "main.ko", &user_text);
            let std_parsed = parse(&mut sources, "koven/concurrent/concurrent.ko", CONCURRENT);
            let concurrent = std_parsed.source_id();
            names_env
                .authorize_concurrent_source(&sources, concurrent)
                .expect("names authorization");
            types_env
                .authorize_concurrent_source(&sources, concurrent)
                .expect("types authorization");
            let inputs = [
                SourceUnitInput::new("root", "main.ko", user_parsed.source_id(), &user_parsed),
                SourceUnitInput::new(
                    "std",
                    "koven/concurrent/concurrent.ko",
                    concurrent,
                    &std_parsed,
                ),
            ];
            let index = index_compilation_unit(&sources, &inputs).expect("index");
            assert!(index.diagnostics().is_empty(), "{:?}", index.diagnostics());
            assert!(matches!(
                index.source_units()[0].key(),
                SourceUnitKey::Rooted { .. }
            ));
            let user_unit = index.source_units()[0].id();
            let resolved = resolve_compilation_unit_names(&sources, &inputs, &index, &names_env)
                .expect("names");
            assert!(
                resolved.diagnostics().is_empty(),
                "rooted names: {:?}",
                resolved.diagnostics()
            );
            let names = resolved.validate().expect("valid names");
            let typed =
                check_compilation_unit_types(&sources, &inputs, &names, &types_env).expect("types");
            assert!(
                typed.diagnostics().is_empty(),
                "rooted types: {:?}",
                typed.diagnostics()
            );
            let validated = typed.clone().validate().expect("valid types");
            let owned =
                check_compilation_unit_ownership(&sources, &inputs, &names, &types_env, &validated)
                    .expect("ownership");
            assert!(
                owned.diagnostics().is_empty(),
                "rooted ownership: {:?}",
                owned.diagnostics()
            );
            assert!(
                owned.deferred().is_empty(),
                "rooted deferred: {:?}",
                owned.deferred()
            );
            owned.clone().validate().expect("valid ownership");
            CheckedConcurrentEntry {
                sources,
                user_parsed,
                user_unit,
                names,
                typed,
                owned,
            }
        } else {
            let combined = format!("{CONCURRENT}\n{user_body}");
            let user_parsed = parse(&mut sources, "concurrent-memory.ko", &combined);
            let concurrent = user_parsed.source_id();
            names_env
                .authorize_concurrent_source(&sources, concurrent)
                .expect("names authorization");
            types_env
                .authorize_concurrent_source(&sources, concurrent)
                .expect("types authorization");
            let inputs = [SourceUnitInput::memory_document(concurrent, &user_parsed)];
            let index = index_compilation_unit(&sources, &inputs).expect("index");
            assert!(index.diagnostics().is_empty(), "{:?}", index.diagnostics());
            assert_eq!(
                index.source_units()[0].key(),
                &SourceUnitKey::MemoryDocument
            );
            let user_unit = index.source_units()[0].id();
            let resolved = resolve_compilation_unit_names(&sources, &inputs, &index, &names_env)
                .expect("names");
            assert!(
                resolved.diagnostics().is_empty(),
                "memory names: {:?}",
                resolved.diagnostics()
            );
            let names = resolved.validate().expect("valid names");
            let typed =
                check_compilation_unit_types(&sources, &inputs, &names, &types_env).expect("types");
            assert!(
                typed.diagnostics().is_empty(),
                "memory types: {:?}",
                typed.diagnostics()
            );
            let validated = typed.clone().validate().expect("valid types");
            let owned =
                check_compilation_unit_ownership(&sources, &inputs, &names, &types_env, &validated)
                    .expect("ownership");
            assert!(
                owned.diagnostics().is_empty(),
                "memory ownership: {:?}",
                owned.diagnostics()
            );
            assert!(
                owned.deferred().is_empty(),
                "memory deferred: {:?}",
                owned.deferred()
            );
            owned.clone().validate().expect("valid ownership");
            CheckedConcurrentEntry {
                sources,
                user_parsed,
                user_unit,
                names,
                typed,
                owned,
            }
        }
    })
}

/// SPEC-0917：Sender/Receiver 即使承载带 `deinit` 的资源载荷也保持非资源分类；
/// `Thread<T>` 与所有 owning 内建容器继续维持资源分类与 Aggregate 传播。
#[test]
fn channel_endpoints_are_pure_while_thread_and_containers_keep_resource_classification() {
    let source = "\
class Res(val id: Int) { deinit() { val seen: Int = id } }
value class BoxedRes(val item: Res)
class TxInt(val tx: Sender<Int>)
class RxInt(val rx: Receiver<Int>)
class TxRes(val tx: Sender<Res>)
class RxRes(val rx: Receiver<Res>)
class ChRes(val ch: Channel<Res>)
class GenericTx<T>(val tx: Sender<T>)
class GenericRx<T>(val rx: Receiver<T>)
class ThreadInt(val worker: Thread<Int>)
class ThreadRes(val worker: Thread<Res>)
class BoxResOwner(val item: Box<BoxedRes>)
class RcResOwner(val item: Rc<Res>)
class ArrayResOwner(val item: Array<Res>)
class ListResOwner(val item: List<Res>)
class MutableListResOwner(val item: MutableList<Res>)
class MapResOwner(val item: Map<String, Res>)
class MutableMapResOwner(val item: MutableMap<String, Res>)
class ListIntOwner(val item: List<Int>)
fun inspectView(view: View<Res>): Unit {}
";
    let expected: &[(&str, Option<bool>)] = &[
        ("Res", Some(true)),
        ("BoxedRes", Some(true)),
        ("TxInt", Some(false)),
        ("RxInt", Some(false)),
        ("TxRes", Some(false)),
        ("RxRes", Some(false)),
        ("ChRes", Some(false)),
        ("GenericTx", Some(false)),
        ("GenericRx", Some(false)),
        ("ThreadInt", Some(true)),
        ("ThreadRes", Some(true)),
        ("BoxResOwner", Some(true)),
        ("RcResOwner", Some(true)),
        ("ArrayResOwner", Some(true)),
        ("ListResOwner", Some(true)),
        ("MutableListResOwner", Some(true)),
        ("MapResOwner", Some(true)),
        ("MutableMapResOwner", Some(true)),
        ("ListIntOwner", Some(false)),
    ];

    for (entry_index, checked) in check_both_concurrent_entries(source).iter().enumerate() {
        for &(name, expected_resource) in expected {
            let declaration = checked
                .names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|declaration| declaration.name() == name)
                .unwrap_or_else(|| panic!("missing declaration {name}"))
                .id();
            let signature = checked
                .typed
                .signatures()
                .declaration(declaration)
                .unwrap_or_else(|| panic!("missing signature {name}"));
            assert_eq!(
                checked.typed.is_resource_type(signature.ty()),
                expected_resource,
                "entry={entry_index}, nominal={name}"
            );
            if let Some(nominal) = signature.nominal()
                && let [field] = nominal.fields()
                && !matches!(name, "Res" | "BoxedRes")
            {
                assert_eq!(
                    checked.typed.is_resource_type(field.ty()),
                    expected_resource,
                    "entry={entry_index}, field of {name}"
                );
            }
        }
        let view_param = checked
            .names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|declaration| declaration.name() == "inspectView")
            .expect("inspectView declaration")
            .id();
        let view_ty = checked
            .typed
            .signatures()
            .declaration(view_param)
            .and_then(|sig| sig.callable())
            .expect("inspectView callable")
            .parameters()[0]
            .ty();
        assert_eq!(
            checked.typed.is_resource_type(view_ty),
            Some(false),
            "entry={entry_index}, View<Res>"
        );
    }
}

/// 两入口核对清理点：`Sender/Receiver<Int>` 与 `Sender/Receiver<Res>` 按最后一次使用 ASAP 析构，
/// 接收到的 `Res?` 与 `Thread<Int>`/`Thread<Res>` 保持词法作用域末尾析构。
#[test]
fn channel_endpoints_drop_asap_while_thread_waits_for_lexical_scope_in_both_unit_entries() {
    let int_body =
        "{ val (sender, receiver) = channel<Int>(); val okInt = sender.send(1); tick() }";
    let res_body = "{ val (sender, receiver) = channel<Res>(); val okRes = sender.send(Res(1)); val gotRes = receiver.receive(); tick() }";
    let unused_rx_body =
        "{ val (sender, receiver) = channel<Res>(); val okUnused = sender.send(Res(2)); tick() }";
    let thread_int_body = "{ val workerInt = thread(move { 1 }); tick() }";
    let thread_res_body = "{ val workerRes = thread(move { Res(3) }); tick() }";
    let source = format!(
        "class Res(val id: Int) {{ deinit() {{ val seen: Int = id }} }}\n\
         fun tick(): Unit {{}}\n\
         fun runInt(): Unit {int_body}\n\
         fun runRes(): Unit {res_body}\n\
         fun runUnusedRx(): Unit {unused_rx_body}\n\
         fun runThreadInt(): Unit {thread_int_body}\n\
         fun runThreadRes(): Unit {thread_res_body}\n"
    );

    for (entry_index, checked) in check_both_concurrent_entries(&source).iter().enumerate() {
        let user_text = checked
            .sources
            .source_text(checked.user_parsed.source_id())
            .unwrap();
        let user_drops: Vec<(String, &'static str, usize, usize, String)> = checked
            .owned
            .drops()
            .iter()
            .filter_map(|drop| {
                let UnitDropTarget::Named(symbol) = drop.target() else {
                    return None;
                };
                if symbol.source_unit() != checked.user_unit {
                    return None;
                }
                let name = checked.names.names().source_units()[symbol.source_unit().index()]
                    .resolution()
                    .symbols()[symbol.symbol().index()]
                .name()
                .to_owned();
                let (boundary, span) = match drop.point() {
                    UnitDropPoint::AfterStatement(id) => {
                        assert_eq!(id.source_unit(), checked.user_unit);
                        (
                            "statement",
                            checked
                                .user_parsed
                                .ast()
                                .statements()
                                .get(id.statement())
                                .unwrap()
                                .span(),
                        )
                    }
                    UnitDropPoint::CallReturn(id) => {
                        assert_eq!(id.source_unit(), checked.user_unit);
                        (
                            "call",
                            checked
                                .user_parsed
                                .ast()
                                .expressions()
                                .get(id.expression())
                                .unwrap()
                                .span(),
                        )
                    }
                    other => {
                        panic!("entry={entry_index}, unexpected drop point for {name}: {other:?}")
                    }
                };
                let text = checked.sources.slice(span).unwrap().to_owned();
                Some((name, boundary, span.start(), span.end(), text))
            })
            .collect();

        let drop_in = |binding: &str, body_snippet: &str| -> (&'static str, &str) {
            let body_start = user_text
                .find(body_snippet)
                .unwrap_or_else(|| panic!("missing body snippet {body_snippet}"));
            let body_end = body_start + body_snippet.len();
            let matches: Vec<(&'static str, &str)> = user_drops
                .iter()
                .filter(|(name, _, start, end, _)| {
                    name == binding && *start >= body_start && *end <= body_end
                })
                .map(|(_, boundary, _, _, text)| (*boundary, text.as_str()))
                .collect();
            assert_eq!(
                matches.len(),
                1,
                "entry={entry_index}, binding={binding}, body={body_snippet}, drops={user_drops:?}"
            );
            matches[0]
        };

        // Sender<Int> / Receiver<Int>：ASAP 析构
        assert_eq!(
            drop_in("sender", int_body),
            ("call", "sender.send(1)"),
            "entry={entry_index}"
        );
        assert_eq!(
            drop_in("receiver", int_body),
            ("statement", "val (sender, receiver) = channel<Int>()"),
            "entry={entry_index}"
        );

        // Sender<Res> / Receiver<Res>：端点 ASAP 关闭；接收到的 Res? 保持词法作用域末尾析构
        assert_eq!(
            drop_in("sender", res_body),
            ("call", "sender.send(Res(1))"),
            "entry={entry_index}: Sender<Res> must close right after last use, before receive()"
        );
        assert_eq!(
            drop_in("receiver", res_body),
            ("call", "receiver.receive()"),
            "entry={entry_index}: Receiver<Res> must drop right after last use, before tick()"
        );
        assert_eq!(
            drop_in("gotRes", res_body),
            ("statement", res_body),
            "entry={entry_index}: received Res? payload must remain lexical resource"
        );

        // 未使用的 Receiver<Res> 与发送后的 Sender<Res> 均 ASAP，不拖到块末
        assert_eq!(
            drop_in("receiver", unused_rx_body),
            ("statement", "val (sender, receiver) = channel<Res>()"),
            "entry={entry_index}"
        );
        assert_eq!(
            drop_in("sender", unused_rx_body),
            ("call", "sender.send(Res(2))"),
            "entry={entry_index}"
        );

        // Thread<Int> / Thread<Res>：保持词法作用域末尾析构
        assert_eq!(
            drop_in("workerInt", thread_int_body),
            ("statement", thread_int_body),
            "entry={entry_index}"
        );
        assert_eq!(
            drop_in("workerRes", thread_res_body),
            ("statement", thread_res_body),
            "entry={entry_index}"
        );
    }
}
