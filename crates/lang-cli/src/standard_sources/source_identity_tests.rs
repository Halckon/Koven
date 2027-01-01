//! 标准宿主身份避让只作用于完整键，不改变用户路径或来源权限。
use super::*;
use lang_frontend::{
    analysis::{UnitNameAnalysisError, analyze_unit_names},
    name_resolution::CompilationUnitInputError,
    type_checking::standard_environments,
};

#[test]
fn standard_source_key_collision_preserves_user_diagnostics_and_authority() {
    for (path, package) in [
        (RANGE_PATH, "koven.algorithms"),
        (RESULT_PATH, "koven.core"),
        (TEXT_PATH, "koven.text"),
        (DISPLAY_PATH, "koven.core"),
        (IO_PATH, "koven.io"),
        (PAIR_PATH, "koven.core"),
        (STDOUT_PATH, "koven.io"),
        (STDERR_PATH, "koven.io"),
        (MATH_PATH, "koven.math"),
        (CONCURRENT_PATH, "koven.concurrent"),
        (FILE_PATH, "koven.io"),
        (NET_PATH, "koven.net"),
        (SYSTEM_PATH, "koven.system"),
        (TRANSFORMS_PATH, "koven.algorithms"),
        (ITERATION_PATH, "koven.algorithms"),
        (TIME_PATH, "koven.time"),
        (MEMBERS_PATH, "koven.builtin"),
        (COLLECTIONS_PATH, "koven.collections"),
    ] {
        let mut sources = SourceMap::new();
        let (spelling, expression) = match path {
            STDOUT_PATH => ("stdOutputWrite", "stdOutputWrite(\"hidden\")"),
            STDERR_PATH => ("stdErrorWrite", "stdErrorWrite(\"hidden\")"),
            _ => ("missing", "missing"),
        };
        let text = format!("package {package}\nfun probe(): Unit {{ {expression} }}\n");
        let start = text.find(spelling).unwrap();
        let display = format!("koven-std/{path}");
        let user = sources.add_source(&display, &text).unwrap();
        let original = UnitSourceDescriptor::new("koven-std", path, user);
        let mut descriptors = vec![original.clone()];
        let (mut names, mut types) = standard_environments();
        append_all_standard_sources(&mut sources, &mut descriptors, &mut names, &mut types)
            .unwrap();
        assert_eq!(descriptors[0], original);
        for (standard, (path, text)) in descriptors[1..].iter().zip([
            (RANGE_PATH, RANGE_TEXT),
            (RESULT_PATH, RESULT_TEXT),
            (TEXT_PATH, TEXT_TEXT),
        ]) {
            assert_ne!(standard.source_id(), user);
            assert_eq!(standard.logical_path(), Some(path));
            assert_eq!(sources.source_text(standard.source_id()).unwrap(), text);
        }

        assert!(!types.is_authorized_range_source(user));
        assert!(!types.is_authorized_range_extension_source(user));
        assert!(!types.is_trusted_extension_source(user));
        assert!(!types.is_authorized_text_source(user));
        assert_eq!(names.builtin_source(), Some(descriptors[2].source_id()));
        assert!(types.is_authorized_range_source(descriptors[1].source_id()));
        assert!(types.is_authorized_range_extension_source(descriptors[1].source_id()));
        assert!(types.is_authorized_text_source(descriptors[3].source_id()));
        let [
            _,
            io,
            pair,
            stdout,
            stderr,
            math,
            concurrent,
            file,
            net,
            system,
            transforms,
            iteration,
            time,
            members,
            _big,
            environment,
            collections,
        ] = &descriptors[4..]
        else {
            panic!(
                "Display followed by the appended Path, Pair, stdout, stderr, math, concurrent, file, net, system, transforms, iteration, time and builtin members sources"
            );
        };
        // SPEC-1594：environment 源取得文本原语与环境变量身份，system 源不取得环境变量身份。
        assert_eq!(environment.logical_path(), Some(ENV_PATH));
        assert!(types.is_authorized_environment_source(environment.source_id()));
        assert!(types.is_authorized_text_source(environment.source_id()));
        assert!(!types.is_authorized_environment_source(system.source_id()));
        assert!(!types.is_authorized_system_source(environment.source_id()));
        // 纯 Koven koven.collections 不取得任何原语或可信扩展授权。
        assert_eq!(collections.logical_path(), Some(COLLECTIONS_PATH));
        assert_ne!(collections.source_id(), user);
        assert_eq!(
            sources.source_text(collections.source_id()).unwrap(),
            COLLECTIONS_TEXT
        );
        assert!(!types.is_authorized_text_source(collections.source_id()));
        assert!(!types.is_trusted_extension_source(collections.source_id()));
        // SPEC-1326：内建只读成员只取得文本原语与可信扩展身份，同键用户源不取得。
        assert_eq!(members.logical_path(), Some(MEMBERS_PATH));
        assert_ne!(members.source_id(), user);
        assert_eq!(
            sources.source_text(members.source_id()).unwrap(),
            MEMBERS_TEXT
        );
        assert!(types.is_authorized_text_source(members.source_id()));
        assert!(types.is_trusted_extension_source(members.source_id()));
        assert!(!types.is_authorized_range_source(members.source_id()));
        // L6b：同键用户源不取得时间原语或可信扩展授权。
        assert_eq!(time.logical_path(), Some(TIME_PATH));
        assert_ne!(time.source_id(), user);
        assert_eq!(sources.source_text(time.source_id()).unwrap(), TIME_TEXT);
        assert!(types.is_authorized_time_source(time.source_id()));
        assert!(!types.is_authorized_time_source(user));
        assert!(types.is_authorized_range_extension_source(time.source_id()));
        assert!(types.is_trusted_extension_source(time.source_id()));
        assert!(!types.is_authorized_range_source(time.source_id()));
        // SPEC-0980：只读集合算法源只取得范围扩展（可信扩展）身份，不取得范围 producer 或文本原语；
        // 同键用户源不取得任何授权。
        assert_eq!(transforms.logical_path(), Some(TRANSFORMS_PATH));
        assert_ne!(transforms.source_id(), user);
        assert_eq!(
            sources.source_text(transforms.source_id()).unwrap(),
            TRANSFORMS_TEXT
        );
        assert!(types.is_authorized_range_extension_source(transforms.source_id()));
        assert!(types.is_trusted_extension_source(transforms.source_id()));
        assert!(!types.is_authorized_range_source(transforms.source_id()));
        assert!(!types.is_authorized_text_source(transforms.source_id()));
        // SPEC-0972：同键用户源不取得可信扩展身份；标准 iteration 只取得扩展身份，不取得 N1a producer。
        assert_eq!(iteration.logical_path(), Some(ITERATION_PATH));
        assert_ne!(iteration.source_id(), user);
        assert_eq!(
            sources.source_text(iteration.source_id()).unwrap(),
            ITERATION_TEXT
        );
        assert!(types.is_authorized_range_extension_source(iteration.source_id()));
        assert!(types.is_trusted_extension_source(iteration.source_id()));
        assert!(!types.is_authorized_range_source(iteration.source_id()));
        assert!(!types.is_trusted_extension_source(user));
        // SPEC-0969：同键用户源不取得进程退出原语授权。
        assert_eq!(system.logical_path(), Some(SYSTEM_PATH));
        assert_ne!(system.source_id(), user);
        assert_eq!(
            sources.source_text(system.source_id()).unwrap(),
            SYSTEM_TEXT
        );
        assert!(types.is_authorized_system_source(system.source_id()));
        assert!(!types.is_authorized_system_source(user));
        assert!(!types.is_authorized_text_source(system.source_id()));
        // SPEC-0926：同键用户源不取得 file 原语或文本原语授权。
        assert_eq!(file.logical_path(), Some(FILE_PATH));
        assert_ne!(file.source_id(), user);
        assert_eq!(sources.source_text(file.source_id()).unwrap(), FILE_TEXT);
        assert!(types.is_authorized_file_source(file.source_id()));
        assert!(!types.is_authorized_file_source(user));
        assert!(types.is_authorized_text_source(file.source_id()));
        assert_eq!(net.logical_path(), Some(NET_PATH));
        assert_ne!(net.source_id(), user);
        assert_eq!(sources.source_text(net.source_id()).unwrap(), NET_TEXT);
        // SPEC-1032：net 源按字节校验主机名，同 file 源取得文本原语授权。
        assert!(types.is_authorized_text_source(net.source_id()));
        // SPEC-0927：同键用户源不取得 socket 原语授权。
        assert!(types.is_authorized_net_source(net.source_id()));
        assert!(!types.is_authorized_net_source(user));
        assert_eq!(concurrent.logical_path(), Some(CONCURRENT_PATH));
        assert_ne!(concurrent.source_id(), user);
        assert_eq!(
            sources.source_text(concurrent.source_id()).unwrap(),
            CONCURRENT_TEXT
        );
        assert!(types.is_authorized_concurrent_source(concurrent.source_id()));
        assert!(!types.is_authorized_concurrent_source(user));
        assert_eq!(math.logical_path(), Some(MATH_PATH));
        assert_ne!(math.source_id(), user);
        assert_eq!(sources.source_text(math.source_id()).unwrap(), MATH_TEXT);
        assert!(!types.is_authorized_text_source(math.source_id()));
        // SPEC-0974：math 源取得可信扩展身份（复用范围扩展身份）以声明 `pow`，但不取得 N1a producer；
        // 同键用户源仍无可信扩展身份。
        assert!(types.is_authorized_range_extension_source(math.source_id()));
        assert!(types.is_trusted_extension_source(math.source_id()));
        assert!(!types.is_authorized_range_source(math.source_id()));
        assert_eq!(stderr.logical_path(), Some(STDERR_PATH));
        assert_ne!(stderr.source_id(), user);
        assert_eq!(
            sources.source_text(stderr.source_id()).unwrap(),
            STDERR_TEXT
        );
        assert!(!types.is_authorized_text_source(stderr.source_id()));
        assert_eq!(stdout.logical_path(), Some(STDOUT_PATH));
        assert_ne!(stdout.source_id(), user);
        assert_eq!(
            sources.source_text(stdout.source_id()).unwrap(),
            STDOUT_TEXT
        );
        assert!(!types.is_authorized_text_source(stdout.source_id()));
        assert_eq!(pair.logical_path(), Some(PAIR_PATH));
        assert_ne!(pair.source_id(), user);
        assert_eq!(sources.source_text(pair.source_id()).unwrap(), PAIR_TEXT);
        assert_eq!(io.logical_path(), Some(IO_PATH));
        assert_ne!(io.source_id(), user);
        assert_eq!(sources.source_text(io.source_id()).unwrap(), IO_TEXT);
        assert!(types.is_authorized_text_source(io.source_id()));
        assert!(!types.is_authorized_range_source(io.source_id()));
        // 先通过真实 index/name 链，旧实现在此返回 DuplicateSourceKey。
        let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
        let [diagnostic] = snapshot.names().diagnostics() else {
            panic!("one unresolved user reference");
        };
        assert_eq!(diagnostic.code().to_string(), "L0080");
        assert_eq!(
            diagnostic.primary_span(),
            snapshot
                .sources()
                .span(user, start, start + spelling.len())
                .unwrap()
        );
        assert_eq!(snapshot.sources().source_name(user).unwrap(), display);
        for standard in &snapshot.descriptors()[1..] {
            assert_eq!(standard.root_identity(), Some("koven-std-1"));
        }
        let standard = snapshot
            .descriptors()
            .iter()
            .skip(1)
            .find(|item| item.logical_path() == Some(path))
            .unwrap();
        assert_eq!(
            snapshot
                .sources()
                .source_name(standard.source_id())
                .unwrap(),
            format!("{display} [standard source 1]")
        );
    }
}

#[test]
fn standard_source_root_selection_is_bounded_and_input_order_independent() {
    for reverse in [false, true] {
        let mut sources = SourceMap::new();
        let mut descriptors = Vec::new();
        for (root, path, package) in [
            ("koven-std", RESULT_PATH, "koven.core"),
            ("koven-std-1", TEXT_PATH, "koven.text"),
            ("koven-std-2", "other.ko", ""),
        ] {
            let text = if package.is_empty() {
                String::new()
            } else {
                format!("package {package}\n")
            };
            let source = sources.add_source(format!("{root}/{path}"), text).unwrap();
            descriptors.push(UnitSourceDescriptor::new(root, path, source));
        }
        if reverse {
            descriptors.reverse();
        }
        let originals = descriptors.clone();
        let (mut names, mut types) = standard_environments();
        append_all_standard_sources(&mut sources, &mut descriptors, &mut names, &mut types)
            .unwrap();
        assert_eq!(&descriptors[..3], &originals);
        for standard in &descriptors[3..] {
            assert_eq!(standard.root_identity(), Some("koven-std-2"));
        }
        let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
        assert!(snapshot.names().diagnostics().is_empty());
    }
}

#[test]
fn noncolliding_user_path_keeps_original_standard_root() {
    let mut sources = SourceMap::new();
    let user = sources.add_source("user", "").unwrap();
    let mut descriptors = vec![UnitSourceDescriptor::new("koven-std", "other.ko", user)];
    let (mut names, mut types) = standard_environments();
    append_all_standard_sources(&mut sources, &mut descriptors, &mut names, &mut types).unwrap();
    for standard in &descriptors[1..] {
        assert_eq!(standard.root_identity(), Some("koven-std"));
    }
    let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
    assert!(snapshot.names().diagnostics().is_empty());
}

#[test]
fn standard_source_key_avoidance_does_not_repair_duplicate_user_keys() {
    let mut sources = SourceMap::new();
    let mut descriptors = Vec::new();
    for display in ["first", "second"] {
        let user = sources.add_source(display, "package koven.core\n").unwrap();
        descriptors.push(UnitSourceDescriptor::new("koven-std", RESULT_PATH, user));
    }
    let (mut names, mut types) = standard_environments();
    append_all_standard_sources(&mut sources, &mut descriptors, &mut names, &mut types).unwrap();
    assert!(matches!(analyze_unit_names(sources, descriptors, names),
        Err(UnitNameAnalysisError::Input(CompilationUnitInputError::DuplicateSourceKey { root, logical_path }))
        if root == "koven-std" && logical_path == RESULT_PATH));
}

#[test]
fn embedded_assertions_move_away_from_the_user_key_without_authorizing_either_file() {
    let mut sources = SourceMap::new();
    let user = sources
        .add_source(
            "koven-std/koven/test/assert.ko",
            "package koven.test\nfun probe(): Unit { stdOutputWrite(\"forbidden\") }",
        )
        .unwrap();
    let mut descriptors = vec![UnitSourceDescriptor::new(STANDARD_ROOT, ASSERT_PATH, user)];
    let (mut names, mut types) = standard_environments();
    append_project_standard_sources(
        &mut sources,
        &mut descriptors,
        &mut names,
        &mut types,
        ProjectMode::Test,
    )
    .unwrap();
    let embedded = descriptors.last().unwrap();
    assert_eq!(embedded.logical_path(), Some(ASSERT_PATH));
    assert_eq!(embedded.root_identity(), Some("koven-std-1"));
    assert_eq!(
        sources.source_text(embedded.source_id()).unwrap(),
        ASSERT_TEXT
    );
    for source in [user, embedded.source_id()] {
        assert!(!types.is_authorized_text_source(source));
    }
    let unit = analyze_unit_names(sources, descriptors, names).unwrap();
    let [unresolved] = unit.names().diagnostics() else {
        panic!("only user intrinsic is unresolved")
    };
    assert_eq!(unresolved.code().to_string(), "L0080");
    assert_eq!(unresolved.primary_span().source_id(), user);
}

#[test]
fn standard_path_spelling_does_not_grant_the_byte_writer_primitive() {
    for (path, name) in [
        (STDOUT_PATH, "stdOutputWriteBytes"),
        (STDERR_PATH, "stdErrorWriteBytes"),
    ] {
        let mut sources = SourceMap::new();
        let text = format!("package koven.io\nfun probe(data: Array<UByte>): Int = {name}(data)\n");
        let user = sources
            .add_source(format!("koven-std/{path}"), &text)
            .unwrap();
        let mut descriptors = vec![UnitSourceDescriptor::new(STANDARD_ROOT, path, user)];
        let (mut names, mut types) = standard_environments();
        append_all_standard_sources(&mut sources, &mut descriptors, &mut names, &mut types)
            .unwrap();
        let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
        let [error] = snapshot.names().diagnostics() else {
            panic!("only the hidden byte writer should be unresolved");
        };
        let start = text.find(name).unwrap();
        assert_eq!(error.code().to_string(), "L0080");
        assert_eq!(
            error.primary_span(),
            snapshot
                .sources()
                .span(user, start, start + name.len())
                .unwrap()
        );
    }
}

/// SPEC-1590：big 源只在用户源导入时追加；同键用户源不取得 big 身份，标准 big 源只取得构造身份，
/// 不取得浮点、文本或可信扩展身份。
#[test]
fn big_number_source_is_demanded_by_imports_and_keeps_its_own_identity() {
    for (text, expected) in [
        ("fun main(): Unit {}\n", false),
        ("import koven.math.abs\nfun main(): Unit {}\n", false),
        (
            "// import koven.math.*\nfun main(): Unit { val s = \"import koven.math.*\" }\n",
            false,
        ),
        ("import koven.math.*\nfun main(): Unit {}\n", true),
        (
            "import koven.math.BigDecimal as Money\nfun main(): Unit {}\n",
            true,
        ),
        (
            "import koven.math.RoundingMode\nfun main(): Unit {}\n",
            true,
        ),
        // 复审 P2：同名前缀下的用户子包不是 big 源的名称。
        (
            "import koven.math.BigInt.Helper\nfun main(): Unit {}\n",
            false,
        ),
        ("import koven.math.BigInt.*\nfun main(): Unit {}\n", false),
        ("import koven.math.sub.*\nfun main(): Unit {}\n", false),
        (
            "import koven.math.MathError\nimport koven.math.BigInt.Helper\n",
            true,
        ),
    ] {
        let mut sources = SourceMap::new();
        let user = sources.add_source("main.ko", text).unwrap();
        let mut descriptors = vec![UnitSourceDescriptor::new("single", "main.ko", user)];
        let (mut names, mut types) = standard_environments();
        append_standard_sources(&mut sources, &mut descriptors, &mut names, &mut types).unwrap();
        let big = descriptors
            .iter()
            .find(|descriptor| descriptor.logical_path() == Some(BIG_PATH));
        assert_eq!(big.is_some(), expected, "{text}");
        if let Some(big) = big {
            assert_eq!(descriptors.last(), Some(big));
            assert_eq!(sources.source_text(big.source_id()).unwrap(), BIG_TEXT);
            assert!(types.is_authorized_big_number_source(big.source_id()));
            assert!(!types.is_authorized_text_source(big.source_id()));
            assert!(!types.is_trusted_extension_source(big.source_id()));
        }
        assert!(!types.is_authorized_big_number_source(user));
    }
    // 项目中只要有一份用户源导入就追加；冒充 big 路径与包名的用户源不取得身份。
    let mut sources = SourceMap::new();
    let forged = sources
        .add_source(
            "src/koven/math/big.ko",
            "package koven.math\nfun forged(): Unit {}\n",
        )
        .unwrap();
    let importer = sources
        .add_source("src/main.ko", "import koven.math.*\nfun main(): Unit {}\n")
        .unwrap();
    let mut descriptors = vec![
        UnitSourceDescriptor::new("src", BIG_PATH, forged),
        UnitSourceDescriptor::new("src", "main.ko", importer),
    ];
    let (mut names, mut types) = standard_environments();
    append_project_standard_sources(
        &mut sources,
        &mut descriptors,
        &mut names,
        &mut types,
        ProjectMode::Production,
    )
    .unwrap();
    let big = descriptors.last().unwrap();
    assert_eq!(big.logical_path(), Some(BIG_PATH));
    assert_ne!(big.source_id(), forged);
    assert!(types.is_authorized_big_number_source(big.source_id()));
    assert!(!types.is_authorized_big_number_source(forged));
    assert!(!types.is_authorized_big_number_source(importer));
}

/// SPEC-1591：只有内建环境与 ranges 常驻；其余标准 package 在用户源以 import 或绝对限定名引用时追加，
/// 依赖随之补全（net 带 time，time 带 math，big 带 text）；注释、字符串与 `koven` 之外的前缀不算。
#[test]
fn standard_packages_are_demanded_by_imports_and_qualified_names() {
    let resident = [
        RANGE_PATH,
        RESULT_PATH,
        DISPLAY_PATH,
        PAIR_PATH,
        MEMBERS_PATH,
        TRANSFORMS_PATH,
    ];
    let with_environment: &[&str] = &[
        IO_PATH,
        STDOUT_PATH,
        STDERR_PATH,
        FILE_PATH,
        SYSTEM_PATH,
        ENV_PATH,
    ];
    let cases: [(&str, &[&str]); 21] = [
        ("fun main(): Unit {}\n", &[]),
        (
            "// koven.net koven.io\nfun main(): Unit { val s = \"koven.text\" }\n",
            &[],
        ),
        (
            "import koven.io.stdout\nfun main(): Unit {}\n",
            &[IO_PATH, STDOUT_PATH, STDERR_PATH, FILE_PATH],
        ),
        (
            "fun main(): Unit { println(\"${koven.math.abs(-3)}\") }\n",
            &[MATH_PATH],
        ),
        (
            "import koven.net.*\nfun main(): Unit {}\n",
            &[MATH_PATH, NET_PATH, TIME_PATH],
        ),
        (
            "import koven.time.Duration\nfun main(): Unit {}\n",
            &[MATH_PATH, TIME_PATH],
        ),
        (
            "import koven.math.BigInt\nfun main(): Unit {}\n",
            &[TEXT_PATH, MATH_PATH, BIG_PATH],
        ),
        (
            "import koven.algorithms.take\nimport koven.concurrent.*\nimport koven.system.exitProcess\n",
            &[CONCURRENT_PATH, SYSTEM_PATH, ITERATION_PATH],
        ),
        ("fun main(): Unit { val x = mykoven.io.y }\n", &[]),
        // SPEC-1594：只有引用 getenv（导入、限定名或通配）才追加 environment 源并带上 koven.io。
        (
            "import koven.system.getenv\nfun main(): Unit {}\n",
            with_environment,
        ),
        (
            "fun main(): Unit { val v = koven.system.getenv(\"A\") }\n",
            with_environment,
        ),
        (
            "import koven.system.*\nfun main(): Unit {}\n",
            with_environment,
        ),
        (
            "import koven.system.exitProcess\nfun main(): Unit {}\n",
            &[SYSTEM_PATH],
        ),
        (
            "import koven.system.getenv as env\nfun main(): Unit {}\n",
            with_environment,
        ),
        // 同名前缀的其他名称与子路径不是 getenv。
        (
            "import koven.system.getenvX\nfun main(): Unit {}\n",
            &[SYSTEM_PATH],
        ),
        (
            "import koven.system.getenv.sub.*\nfun main(): Unit {}\n",
            &[SYSTEM_PATH],
        ),
        (
            "import koven.collections.*\nfun main(): Unit {}\n",
            &[TEXT_PATH, COLLECTIONS_PATH],
        ),
        // SPEC-1600：调用名与工作目录同样由 environment 源提供。
        (
            "import koven.system.invocationName\nfun main(): Unit {}\n",
            with_environment,
        ),
        (
            "fun main(): Unit { val d = koven.system.currentDirectory() }\n",
            with_environment,
        ),
        (
            "import koven.system.currentDirectory as cwd\nfun main(): Unit {}\n",
            with_environment,
        ),
        (
            "import koven.system.invocationNameX\nfun main(): Unit {}\n",
            &[SYSTEM_PATH],
        ),
    ];
    for (text, demanded) in cases {
        let mut sources = SourceMap::new();
        let user = sources.add_source("main.ko", text).unwrap();
        let mut descriptors = vec![UnitSourceDescriptor::new("single", "main.ko", user)];
        let (mut names, mut types) = standard_environments();
        append_standard_sources(&mut sources, &mut descriptors, &mut names, &mut types).unwrap();
        let mut loaded: Vec<&str> = descriptors[1..]
            .iter()
            .filter_map(UnitSourceDescriptor::logical_path)
            .collect();
        loaded.sort_unstable();
        let mut expected: Vec<&str> = resident.iter().chain(demanded).copied().collect();
        expected.sort_unstable();
        assert_eq!(loaded, expected, "{text}");
    }
}

/// SPEC-1591：静态依赖表与标准源实际引用的 `koven.<package>` 一致，按需追加不会漏掉标准源之间的依赖。
#[test]
fn standard_dependencies_match_sources() {
    let on_demand = [
        ("text", TEXT_TEXT),
        ("io", IO_TEXT),
        ("io", STDOUT_TEXT),
        ("io", STDERR_TEXT),
        ("io", FILE_TEXT),
        ("math", MATH_TEXT),
        ("concurrent", CONCURRENT_TEXT),
        ("net", NET_TEXT),
        ("system", SYSTEM_TEXT),
        ("algorithms", ITERATION_TEXT),
        ("time", TIME_TEXT),
        ("collections", COLLECTIONS_TEXT),
    ];
    // 常驻源只可引用自身所在 package（ranges 的 `package koven.algorithms`）。
    let resident = [
        (RANGE_TEXT, Some("algorithms")),
        (RESULT_TEXT, None),
        (PAIR_TEXT, None),
        (MEMBERS_TEXT, None),
        (TRANSFORMS_TEXT, Some("algorithms")),
    ];
    let references = |text: &str| {
        let mut sources = SourceMap::new();
        let id = sources.add_source("std.ko", text).unwrap();
        demand::demand(&sources, &[id]).unwrap()
    };
    for (text, own) in resident {
        let found = references(text);
        for other in demand::ON_DEMAND_PACKAGES {
            assert_eq!(
                found.package(other),
                Some(other) == own,
                "resident source references koven.{other}"
            );
        }
    }
    // 每份按需源引用到的 package（已按依赖表补全）都必须落在“导入本 package”的闭包内。
    for (package, text) in on_demand {
        let found = references(text);
        let closure = references(&format!("import koven.{package}.*\n"));
        for other in demand::ON_DEMAND_PACKAGES {
            assert!(
                !found.package(other) || closure.package(other),
                "{package} references koven.{other} without a dependency entry"
            );
        }
    }
    // SPEC-1594：environment 源只引用 koven.io（及自身 package），由 environment 的判定直接带上 io。
    let environment = references(ENV_TEXT);
    for other in demand::ON_DEMAND_PACKAGES {
        assert_eq!(
            environment.package(other),
            other == "io" || other == "system",
            "{other}"
        );
    }
    // big 源只读 koven.text，由 big 的判定直接带上。
    let big = references(BIG_TEXT);
    for other in demand::ON_DEMAND_PACKAGES {
        assert_eq!(
            big.package(other),
            other == "text" || other == "math",
            "{other}"
        );
    }
}
