//! Export verified IR from original V1 conformance programs and selected probes.
use super::{Context, MemoryBuffer, PathBuf, fs, mark_address_sanitizer};
use crate::{
    llvm::{
        entry::NativeEntryPlan, render_verified_program_with_debug,
        render_verified_program_with_entry_plan,
    },
    native::{
        NativeObjectError, ResourceEntry, const_owned_unit_process_program,
        owned_unit_process_program, prepared_resource_unit_program,
    },
    native_tests::TestDirectory,
    ssa::{
        LoweringError,
        model::{FunctionId, Program},
        unit_lower::{constant::lower_const_owned_unit_with_entry, lower_owned_unit_with_entry},
    },
};
use lang_frontend::{
    analysis::{
        UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names,
        append_builtin_display,
    },
    name_resolution::SymbolKind,
    ownership_checking::{
        check_compilation_unit_constant_ownership, const_owned_compilation_unit_view,
        owned_compilation_unit_view,
    },
    source::SourceMap,
    type_checking::{
        check_compilation_unit_types, complete_compilation_unit_types, standard_environments,
    },
};
use std::path::Path;

mod net_listener;
mod net_resolve;
mod net_stream;
mod net_timed;
mod net_timeout;
mod net_udp;
mod net_udp_connected;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod println;

const RESULT_PATH: &str = "koven/core/result.ko";
const RESULT: &str = include_str!("../../../lang-std/koven/core/result.ko");
const RANGES_PATH: &str = "koven/algorithms/ranges.ko";
const RANGES: &str = include_str!("../../../lang-std/koven/algorithms/ranges.ko");
const TEXT_PATH: &str = "koven/text/text.ko";
const TEXT: &str = include_str!("../../../lang-std/koven/text/text.ko");
const IO_PATH_PATH: &str = "koven/io/path.ko";
const IO_PATH: &str = include_str!("../../../lang-std/koven/io/path.ko");
const STDERR_PATH: &str = "koven/io/stderr.ko";
const STDERR: &str = include_str!("../../../lang-std/koven/io/stderr.ko");
const FILE_PATH: &str = "koven/io/file.ko";
const FILE: &str = include_str!("../../../lang-std/koven/io/file.ko");
const MATH_PATH: &str = "koven/math/math.ko";
const MATH: &str = include_str!("../../../lang-std/koven/math/math.ko");
const PAIR_PATH: &str = "koven/core/pair.ko";
const PAIR: &str = include_str!("../../../lang-std/koven/core/pair.ko");
const CONCURRENT_PATH: &str = "koven/concurrent/concurrent.ko";
const CONCURRENT: &str = include_str!("../../../lang-std/koven/concurrent/concurrent.ko");
const NET_PATH: &str = "koven/net/net.ko";
const NET: &str = include_str!("../../../lang-std/koven/net/net.ko");
const TIME_PATH: &str = "koven/time/time.ko";
const TIME: &str = include_str!("../../../lang-std/koven/time/time.ko");

#[derive(Clone, Copy)]
enum ExportKind {
    Ordinary,
    Abort,
    Ranges,
    Text,
    /// SPEC-0884：`koven.io.stderr` 及其依赖的 `koven/io/path.ko`。
    Stderr,
    /// SPEC-0884：`koven.math`。
    Math,
    /// SPEC-0953：独立 `import koven.io.Path`（只需 `koven/io/path.ko`）。
    Path,
    /// SPEC-0953：内建 `Pair` 与 `to`（`koven/core/pair.ko`，仅名称授权）。
    Pair,
    /// SPEC-0925：`koven.concurrent`（Thread / Channel）。
    Concurrent,
    /// SPEC-0927：`koven.net`（NetHandle 与 TcpListener）。
    Net,
    /// SPEC-1034：测试专用的 `koven/net/net.ko` 变体（原文加上转调私有入口的测试成员），授权同 `Net`。
    NetFixture(&'static str),
}

macro_rules! program {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!(
                "../../../../conformance/programs/",
                $name,
                "/main.ko"
            )),
            include_bytes!(concat!(
                "../../../../conformance/programs/",
                $name,
                "/expected.txt"
            ))
            .as_slice(),
        )
    };
}

#[test]
fn v1_programs_export_verified_sanitizer_ir() {
    let temporary = TestDirectory::create();
    let directory = std::env::var_os("KOVEN_SANITIZER_CONFORMANCE_ARTIFACTS")
        .map_or_else(|| temporary.join("conformance"), PathBuf::from);
    fs::create_dir(&directory).expect("conformance sanitizer export directory must be new");
    for ((name, source, expected), kind) in [
        (program!("raii_state_machine"), ExportKind::Ordinary),
        (program!("varint_codec"), ExportKind::Ordinary),
        (program!("word_count"), ExportKind::Ordinary),
        (program!("config_parse"), ExportKind::Ordinary),
        (program!("expr_eval"), ExportKind::Ordinary),
        (program!("linked_stack"), ExportKind::Ordinary),
        (program!("text_log_summary"), ExportKind::Text),
        (program!("query_pipeline"), ExportKind::Ordinary),
        (program!("dag_refcount"), ExportKind::Ordinary),
        (program!("worker_pipeline"), ExportKind::Concurrent),
        (program!("text_pipeline_v2"), ExportKind::Text),
        (program!("enum_resource_custody"), ExportKind::Ordinary),
        (program!("net_listener_lifecycle"), ExportKind::Net),
    ] {
        let project = format!("package app\n{source}");
        for (mode, root, path, text) in [
            ("single", "single", "main.ko", source),
            ("project", "src", "app/main.ko", project.as_str()),
        ] {
            let label = format!("{name}-{mode}");
            let case = directory.join(&label);
            fs::create_dir(&case).unwrap();
            fs::write(case.join("main.ko"), text).unwrap();
            fs::write(case.join("expected.txt"), expected).unwrap();
            export_unit_ir(&case, &label, root, path, text, kind);
        }
    }
}

#[test]
fn process_result_float_reuses_interpolation_formatter_only_on_err() {
    let temporary = TestDirectory::create();
    let directory = temporary.join("float-result");
    fs::create_dir(&directory).unwrap();
    export_unit_ir(
        &directory,
        "float-result",
        "single",
        "main.ko",
        r#"fun main(): Result<Unit, Float> {
    val value = 0.1f
    println("${value}")
    return Err(value)
}
"#,
        ExportKind::Ordinary,
    );
    let context = Context::create();
    let raw = fs::read(directory.join("raw.ll")).unwrap();
    let buffer = MemoryBuffer::create_from_memory_range_copy(&raw, "float-result");
    let module = context.create_module_from_ir(buffer).unwrap();
    let calls = super::calls(&module, "koven.float.display");
    assert_eq!(
        calls.len(),
        2,
        "interpolation and Result share one formatter"
    );
    let wrapper = module.get_function("main").unwrap();
    let mut wrapper_calls = calls.iter().filter(|(caller, _)| *caller == wrapper);
    let (_, call) = wrapper_calls.next().expect("Result formatter call");
    assert!(wrapper_calls.next().is_none());
    assert_eq!(
        call.get_parent().unwrap().get_name().to_bytes(),
        b"result.err"
    );
}

#[test]
fn v1_run_ok_probe_batch_exports_verified_ir() {
    let temporary = TestDirectory::create();
    let (directory, selection) = match std::env::var_os("KOVEN_SANITIZER_RUN_OK_ARTIFACTS") {
        Some(path) => {
            let path = PathBuf::from(path);
            let selection = fs::read_to_string(path.join("probe-selection.txt")).unwrap();
            (path.join("probe-fixtures"), selection)
        }
        None => (
            temporary.join("probe-fixtures"),
            concat!(
                "p16_result_q\np28_companion\np35_value_eq\n",
                "q12_companion_const\ny01_import_take_for_sum\n",
                "z06_text_lines_split\nz10_main_result_ok\n"
            )
            .to_owned(),
        ),
    };
    fs::create_dir(&directory).expect("run_ok sanitizer export directory must be new");
    assert!(!selection.is_empty(), "select at least one original probe");
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/probes");
    for name in selection.lines() {
        assert!(
            !name.is_empty()
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_'),
            "invalid probe name: {name:?}"
        );
        let single_path = format!("{name}.ko");
        let source = fs::read_to_string(corpus.join(&single_path)).unwrap();
        let project = format!("package app\n{source}");
        let kind = match name {
            "y01_import_take_for_sum"
            | "y03_method_take_for"
            | "y04_take_for_println"
            | "y05_take_borrow_val_call"
            | "y06_take_borrow_val_for" => ExportKind::Ranges,
            "z06_text_lines_split"
            | "z31_text_search_trim"
            | "z32_build_string"
            | "z41_std_error_display" => ExportKind::Text,
            "z12_stderr_write" => ExportKind::Stderr,
            "z13_math_basics" => ExportKind::Math,
            "z07_io_path_join" => ExportKind::Path,
            "s02_pair_builtin" | "s03_to_pair" => ExportKind::Pair,
            "p27_thread" => ExportKind::Concurrent,
            "z42_net_listener_loopback" | "z44_net_borrowed_addr_before_close" => ExportKind::Net,
            _ => ExportKind::Ordinary,
        };
        for (mode, root, path, text) in [
            ("single", "single", single_path.as_str(), source.as_str()),
            ("project", "src", "app/main.ko", project.as_str()),
        ] {
            let label = format!("{name}-{mode}");
            let case = directory.join(&label);
            fs::create_dir(&case).unwrap();
            fs::write(case.join("main.ko"), text).unwrap();
            export_unit_ir(&case, &label, root, path, text, kind);
        }
    }
}

/// SPEC-0927：真实 socket 程序（loopback bind、scope 结束关闭、localAddr 文本与 AddressInUse
/// 的 `NetError` 显示）导出 ASan 输入；输出不含随机端口。
#[test]
fn net_listener_program_exports_verified_sanitizer_ir() {
    let temporary = TestDirectory::create();
    let directory = std::env::var_os("KOVEN_SANITIZER_NET_ARTIFACTS")
        .map_or_else(|| temporary.join("net"), PathBuf::from);
    fs::create_dir(&directory).expect("net sanitizer export directory must be new");
    let source = NET_LISTENER_PROGRAM;
    let project = format!("package app\n{source}");
    for (mode, root, path, text) in [
        ("single", "single", "main.ko", source),
        ("project", "src", "app/main.ko", project.as_str()),
    ] {
        let label = format!("net_listener-{mode}");
        let case = directory.join(&label);
        fs::create_dir(&case).unwrap();
        fs::write(case.join("main.ko"), text).unwrap();
        fs::write(case.join("expected.txt"), NET_LISTENER_EXPECTED).unwrap();
        export_unit_ir(&case, &label, root, path, text, ExportKind::Net);
    }
}

const NET_LISTENER_EXPECTED: &[u8] = b"20\n127.0.0.1\nin-use\n";
const NET_LISTENER_PROGRAM: &str = r#"import koven.net.*

fun kindName(error: NetError): String = when (error.kind) {
    NetErrorKind.AddressInUse -> "in-use"
    else -> "other"
}

fun errorText(error: NetError): String = "${error}"

fun hostText(addr: SocketAddr): String = "${addr.ip}"

fun bindAgain(addr: SocketAddr): Unit {
    val again = TcpListener.bind(addr)
    when (again) {
        is Ok -> println("unexpected success")
        is Err -> if (errorText(again.error) != "") println(kindName(again.error)) else println("empty")
    }
}

fun inspect(listener: TcpListener): Unit {
    val addr = listener.localAddr()
    when (addr) {
        is Ok -> println(hostText(addr.success))
        is Err -> println("localAddr " + kindName(addr.error))
    }
    val again = listener.localAddr()
    when (again) {
        is Ok -> bindAgain(again.success)
        is Err -> println("localAddr " + kindName(again.error))
    }
}

fun main(): Unit {
    var bound = 0
    var round = 0
    while (round < 20) {
        val r = TcpListener.bind(SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u))
        if (r is Ok) {
            bound = bound + 1
        }
        round = round + 1
    }
    println("${bound}")
    val listener = TcpListener.bind(SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u))
    when (listener) {
        is Ok -> inspect(listener.success)
        is Err -> println("bind " + kindName(listener.error))
    }
}
"#;

#[test]
fn v1_abort_probes_export_verified_sanitizer_ir() {
    let temporary = TestDirectory::create();
    let directory = std::env::var_os("KOVEN_SANITIZER_ABORT_ARTIFACTS")
        .map_or_else(|| temporary.join("abort-probes"), PathBuf::from);
    fs::create_dir(&directory).expect("abort sanitizer export directory must be new");
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/probes");
    for name in [
        "p04_overflow",
        "p45_abort_message",
        "v12_convert_abort",
        "z17_float_to_int_abort",
    ] {
        let single_path = format!("{name}.ko");
        let source = fs::read_to_string(corpus.join(&single_path)).unwrap();
        let project = format!("package app\n{source}");
        for (mode, root, path, text) in [
            ("single", "single", single_path.as_str(), source.as_str()),
            ("project", "src", "app/main.ko", project.as_str()),
        ] {
            let label = format!("{name}-{mode}");
            let case = directory.join(&label);
            fs::create_dir(&case).unwrap();
            fs::write(case.join("main.ko"), text).unwrap();
            export_unit_ir(&case, &label, root, path, text, ExportKind::Abort);
        }
    }
}

fn export_unit_ir(
    directory: &Path,
    label: &str,
    root: &str,
    path: &str,
    text: &str,
    kind: ExportKind,
) {
    // Both layouts use real rooted Unit inputs. In particular varint_codec needs the
    // actual built-in Result source, which cannot be appended to a lone MemoryDocument.
    let mut sources = SourceMap::new();
    let with_abort_location = matches!(kind, ExportKind::Abort);
    let source_name = if with_abort_location && root != "single" {
        format!("{root}/{path}")
    } else {
        path.to_owned()
    };
    let source = sources.add_source(source_name, text).unwrap();
    let result = sources.add_source(RESULT_PATH, RESULT).unwrap();
    let mut descriptors = vec![
        UnitSourceDescriptor::new(root, path, source),
        UnitSourceDescriptor::new("koven-std", RESULT_PATH, result),
    ];
    let (mut names, mut types) = standard_environments();
    // 与 CLI 标准源一致的授权；每份输入同时写出 artifact 供发布证据逐字节核对。
    let net_fixture;
    let standard: &[(&str, &str, &str)] = match kind {
        ExportKind::Ranges => &[(RANGES_PATH, RANGES, "ranges.ko")],
        ExportKind::Text => &[(TEXT_PATH, TEXT, "text.ko")],
        ExportKind::Stderr => &[
            (IO_PATH_PATH, IO_PATH, "path.ko"),
            (STDERR_PATH, STDERR, "stderr.ko"),
            // SPEC-1594：stderr 的 info() 用 file 源声明的 StreamInfo/StreamKind，次序同 CLI。
            (FILE_PATH, FILE, "file.ko"),
        ],
        ExportKind::Math => &[(MATH_PATH, MATH, "math.ko")],
        ExportKind::Path => &[(IO_PATH_PATH, IO_PATH, "path.ko")],
        ExportKind::Pair => &[(PAIR_PATH, PAIR, "pair.ko")],
        ExportKind::Concurrent => &[(CONCURRENT_PATH, CONCURRENT, "concurrent.ko")],
        // SPEC-1034：net.ko 的超时重载 import koven.time.Duration，time.ko 又 import koven.math；
        // 次序同 CLI（math、net、time）。
        ExportKind::Net => &[
            (MATH_PATH, MATH, "math.ko"),
            (NET_PATH, NET, "net.ko"),
            (TIME_PATH, TIME, "time.ko"),
        ],
        ExportKind::NetFixture(text) => {
            net_fixture = [
                (MATH_PATH, MATH, "math.ko"),
                (NET_PATH, text, "net.ko"),
                (TIME_PATH, TIME, "time.ko"),
            ];
            &net_fixture
        }
        ExportKind::Ordinary | ExportKind::Abort => &[],
    };
    for &(path, text, artifact) in standard {
        let source = sources
            .add_source(format!("koven-std/{path}"), text)
            .unwrap();
        match (kind, path) {
            (ExportKind::Ranges, _) => {
                types.authorize_range_source(&sources, source).unwrap();
                types
                    .authorize_range_extension_source(&sources, source)
                    .unwrap();
            }
            (ExportKind::Stderr | ExportKind::Path, IO_PATH_PATH) => {
                names.authorize_path_text_source(&sources, source).unwrap();
                types.authorize_text_source(&sources, source).unwrap();
            }
            (ExportKind::Stderr, FILE_PATH) => {
                types.authorize_text_source(&sources, source).unwrap();
                types.authorize_file_source(&sources, source).unwrap();
                names
                    .authorize_file_handle_source(&sources, source)
                    .unwrap();
            }
            (ExportKind::Stderr, _) => {
                names.authorize_stderr_source(&sources, source).unwrap();
                types.authorize_stderr_source(&sources, source).unwrap();
            }
            // SPEC-0974：与宿主一致，math 源另取可信扩展身份以声明 `pow`。
            (ExportKind::Math, _) | (ExportKind::Net | ExportKind::NetFixture(_), MATH_PATH) => {
                types.authorize_math_source(&sources, source).unwrap();
                types
                    .authorize_range_extension_source(&sources, source)
                    .unwrap();
            }
            (ExportKind::Pair, _) => names.authorize_pair_source(&sources, source).unwrap(),
            (ExportKind::Concurrent, _) => {
                names.authorize_concurrent_source(&sources, source).unwrap();
                types.authorize_concurrent_source(&sources, source).unwrap();
            }
            // L6b：与宿主一致，time 源授予时间原语与可信扩展身份。
            (ExportKind::Net | ExportKind::NetFixture(_), TIME_PATH) => {
                types.authorize_time_source(&sources, source).unwrap();
                types
                    .authorize_range_extension_source(&sources, source)
                    .unwrap();
            }
            (ExportKind::Net | ExportKind::NetFixture(_), _) => {
                names.authorize_net_source(&sources, source).unwrap();
                types.authorize_net_source(&sources, source).unwrap();
                // SPEC-1032：与宿主一致，net 源另取文本原语（主机名校验）。
                types.authorize_text_source(&sources, source).unwrap();
            }
            _ => types.authorize_text_source(&sources, source).unwrap(),
        }
        descriptors.push(UnitSourceDescriptor::new("koven-std", path, source));
        fs::write(directory.join(artifact), text).unwrap();
    }
    names.authorize_builtin_source(&sources, result).unwrap();
    append_builtin_display(&mut sources, &mut descriptors, &mut names, "koven-std").unwrap();
    let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
    assert!(
        snapshot.names().diagnostics().is_empty(),
        "{label}: {:?}",
        snapshot.names().diagnostics()
    );
    let sources = snapshot.sources();
    let names = snapshot.validated_names().unwrap();
    let inputs = snapshot.inputs();
    let typed = check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
    assert!(
        typed.diagnostics().is_empty(),
        "{label}: {:?}",
        typed.diagnostics()
    );
    complete_compilation_unit_types(sources, &inputs, names, &types, &typed)
        .unwrap_or_else(|error| panic!("{label}: final type admission failed: {error:?}"));
    let declaration = main_entry(names, source);
    let admission = analyze_basic_unit_ownership(sources, &inputs, names, &types, typed)
        .unwrap()
        .into_result();
    // Abort probes keep the debug rendering; ordinary programs reuse the production
    // process-entry planning, including a user Display route for `Result` errors.
    let render_abort = |lowered: Result<(Program, FunctionId), LoweringError>| {
        let (program, entry) = lowered
            .unwrap_or_else(|error| panic!("{label}: actual Unit lowering failed: {error:?}"));
        render_verified_program_with_debug(&program, sources, entry).unwrap()
    };
    let render_process = |planned: Result<(Program, NativeEntryPlan), NativeObjectError>| {
        let (program, plan) = planned
            .unwrap_or_else(|error| panic!("{label}: process program planning failed: {error:?}"));
        render_verified_program_with_entry_plan(&program, plan).unwrap()
    };
    let original = match admission {
        Ok((typed, owned)) => {
            assert!(
                owned.diagnostics().is_empty(),
                "{label}: {:?}",
                owned.diagnostics()
            );
            match owned.validate() {
                Ok(owned) => {
                    let view = owned_compilation_unit_view(
                        sources, &inputs, names, &types, &typed, &owned,
                    )
                    .unwrap();
                    if with_abort_location {
                        render_abort(lower_owned_unit_with_entry(&view, declaration))
                    } else {
                        render_process(owned_unit_process_program(&view, declaration.into()))
                    }
                }
                // 与 kovenc 生产路径一致：deferred 资源生命周期走 prepared-resource 重试，
                // 与生产共用同一程序（覆盖 SPEC-0935/SPEC-0971/SPEC-0997 的单文件与项目入口）。
                Err(owned) if !with_abort_location => {
                    render_process(prepared_resource_unit_program(
                        sources,
                        &inputs,
                        names,
                        &types,
                        &typed,
                        &owned,
                        ResourceEntry::Process(declaration.into()),
                    ))
                }
                Err(owned) => panic!("{label}: deferred ownership: {:?}", owned.deferred()),
            }
        }
        Err(typed) => {
            // Match the public driver's fallback for sources that need constant evaluation.
            let typed = typed.validate_constants().unwrap_or_else(|_| {
                panic!("{label}: Unit did not admit the constant capability");
            });
            let owned =
                check_compilation_unit_constant_ownership(sources, &inputs, names, &types, &typed)
                    .unwrap();
            assert!(
                owned.ownership().diagnostics().is_empty(),
                "{label}: {:?}",
                owned.ownership().diagnostics()
            );
            let owned = owned.validate().unwrap_or_else(|owned| {
                panic!(
                    "{label}: deferred constant ownership: {:?}",
                    owned.ownership().deferred()
                );
            });
            let view =
                const_owned_compilation_unit_view(sources, &inputs, names, &types, &typed, &owned)
                    .unwrap();
            if with_abort_location {
                render_abort(lower_const_owned_unit_with_entry(&view, declaration))
            } else {
                render_process(const_owned_unit_process_program(&view, declaration.into()))
            }
        }
    };
    fs::write(directory.join("raw.ll"), &original).unwrap();
    let context = Context::create();
    let buffer = MemoryBuffer::create_from_memory_range_copy(original.as_bytes(), label);
    let module = context.create_module_from_ir(buffer).unwrap();
    let functions = mark_address_sanitizer(&context, &module);
    module.verify().unwrap();
    fs::write(
        directory.join("asan.ll"),
        module.print_to_string().to_bytes(),
    )
    .unwrap();
    fs::write(directory.join("functions.txt"), functions.join("\n")).unwrap();
}

fn main_entry(
    names: &lang_frontend::name_resolution::ValidatedCompilationUnitNames,
    source: lang_frontend::source::SourceId,
) -> lang_frontend::name_resolution::DeclarationId {
    let entries = names
        .names()
        .index()
        .declarations()
        .iter()
        .filter(|declaration| {
            declaration.name() == "main"
                && declaration.kind() == SymbolKind::Function
                && declaration.name_span().source_id() == source
        })
        .collect::<Vec<_>>();
    let [entry] = entries.as_slice() else {
        panic!("exactly one real program main is required")
    };
    entry.id()
}
