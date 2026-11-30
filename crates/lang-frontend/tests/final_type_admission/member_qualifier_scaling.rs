//! PR #506 P2 规模回归与包名误用回归：
//! 1. 普通 `x.field` / `x.method()` 与包限定符共存时，复用有序引用表同键二分范围查询；
//! 2. 把包名当值或接收者时，返回正常源码诊断而非内部错误。

use super::*;
use lang_frontend::type_checking::{FinalTypeAdmissionError, complete_compilation_unit_types};

fn build_scaled_unit(
    member_count: usize,
) -> (SourceMap, (SourceId, ParsedFile), (SourceId, ParsedFile)) {
    let mut sources = SourceMap::new();
    let lib_text = "\
package lib
public value class Box(public val value: Int) {
    public fun get(): Int = this.value
}
public fun helper(): Int = 1
";
    let mut main_text = String::from(
        "package app\nfun main(): Int {\n    val seed = lib.Box(lib.helper())\n    var acc: Int = seed.value\n",
    );
    for i in 0..member_count {
        main_text.push_str(&format!(
            "    val x{i} = lib.Box(acc)\n    acc = x{i}.value + x{i}.get()\n"
        ));
    }
    main_text.push_str("    return acc\n}\n");
    let lib_parsed = parsed(&mut sources, "lib/lib.ko", lib_text);
    let main_parsed = parsed(&mut sources, "app/main.ko", &main_text);
    (sources, lib_parsed, main_parsed)
}

#[test]
fn scaled_ordinary_member_accesses_and_package_qualifiers_complete_cleanly() {
    let (environment, types) = standard_environments();
    let mut reference_counts = Vec::new();
    for member_count in [120usize, 480usize] {
        let (sources, (lib_source, lib_file), (main_source, main_file)) =
            build_scaled_unit(member_count);
        let inputs = [
            SourceUnitInput::new("root", "lib/lib.ko", lib_source, &lib_file),
            SourceUnitInput::new("root", "app/main.ko", main_source, &main_file),
        ];
        let index = index_compilation_unit(&sources, &inputs).expect("index");
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .expect("names")
            .validate()
            .expect("valid names");
        reference_counts.push(names.names().references().len());
        for reference in names.names().references() {
            let slice = names
                .names()
                .references_at(reference.source_unit(), reference.span());
            assert!(
                slice.contains(reference),
                "references_at binary range query must find {reference:?}"
            );
        }
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
            .expect("raw unit types");
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        let completed = complete_compilation_unit_types(&sources, &inputs, &names, &types, &typed)
            .expect("final admission must succeed for scaled member accesses");
        assert!(completed.is_same_analysis(&typed));
    }
    assert!(
        reference_counts[1] >= reference_counts[0] * 3,
        "reference table must scale with member count: {reference_counts:?}"
    );
}

#[test]
fn package_qualifier_lookup_does_not_mask_missing_member_on_ordinary_receiver() {
    let (environment, types) = standard_environments();
    let mut sources = SourceMap::new();
    let (lib_source, lib_file) = parsed(
        &mut sources,
        "lib/lib.ko",
        "package lib\npublic value class Box(public val value: Int)\npublic fun helper(): Int = 1\n",
    );
    let (main_source, main_file) = parsed(
        &mut sources,
        "app/main.ko",
        "package app\nfun main(): Int {\n    val x = lib.Box(lib.helper())\n    return x.missing\n}\n",
    );
    let inputs = [
        SourceUnitInput::new("root", "lib/lib.ko", lib_source, &lib_file),
        SourceUnitInput::new("root", "app/main.ko", main_source, &main_file),
    ];
    let index = index_compilation_unit(&sources, &inputs).expect("index");
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
        .expect("names")
        .validate()
        .expect("valid names");
    let typed =
        check_compilation_unit_types(&sources, &inputs, &names, &types).expect("raw unit types");
    let result = complete_compilation_unit_types(&sources, &inputs, &names, &types, &typed);
    let Err(FinalTypeAdmissionError::Diagnostics(diagnostics)) = result else {
        panic!("ordinary receiver with missing member must fail with diagnostics: {result:?}");
    };
    assert!(
        diagnostics.iter().any(|d| {
            d.code().to_string() == "L0165" && sources.slice(d.primary_span()) == Ok("x.missing")
        }),
        "expected L0165 on `x.missing`, got: {diagnostics:?}"
    );
}

#[test]
fn package_name_as_value_or_receiver_reports_source_diagnostics_instead_of_internal_error() {
    let (environment, types) = standard_environments();
    let lib_text = "\
package lib
public fun overloaded(a: Int): Int = a
public fun overloaded(a: String): Int = 0
public fun helper(): Int = 1
";
    let sub_text = "package lib.sub\npublic fun leaf(): Int = 2\n";

    // 1. 名称解析有效但将包名作为重载成员值表达式的接收者（lib.overloaded）
    {
        let mut sources = SourceMap::new();
        let (lib_source, lib_file) = parsed(&mut sources, "lib/lib.ko", lib_text);
        let (main_source, main_file) = parsed(
            &mut sources,
            "app/main.ko",
            "package app\nfun main(): Int {\n    val bad = lib.overloaded\n    return 0\n}\n",
        );
        let inputs = [
            SourceUnitInput::new("root", "lib/lib.ko", lib_source, &lib_file),
            SourceUnitInput::new("root", "app/main.ko", main_source, &main_file),
        ];
        let index = index_compilation_unit(&sources, &inputs).expect("index");
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .expect("names")
            .validate()
            .expect("valid names");
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
            .expect("package receiver on overloaded value must not return UnsupportedBody");
        assert!(
            typed
                .diagnostics()
                .iter()
                .any(|d| d.code().to_string() == "L0080"),
            "expected L0080 source diagnostic, got: {:?}",
            typed.diagnostics()
        );
        let admission = complete_compilation_unit_types(&sources, &inputs, &names, &types, &typed);
        assert!(
            matches!(admission, Err(FinalTypeAdmissionError::Diagnostics(_))),
            "expected FinalTypeAdmissionError::Diagnostics, got: {admission:?}"
        );
    }

    // 2. 名称解析报错恢复场景下把包名当值/接收者/安全调用接收者，不得在 body/ownership 检查报内部错误
    for body in [
        "val x = lib\n    0",
        "val x = lib.missing\n    0",
        "val x = lib.sub\n    0",
        "val x = lib.sub.missing\n    0",
        "val x = (lib).helper()\n    0",
        "val x = lib?.helper()\n    0",
    ] {
        let mut sources = SourceMap::new();
        let lib_id = sources.add_source("lib/lib.ko", lib_text).expect("lib");
        let sub_id = sources.add_source("lib/sub/sub.ko", sub_text).expect("sub");
        let main_text = format!("package app\nfun main(): Int {{\n    {body}\n}}\n");
        let main_id = sources.add_source("app/main.ko", &main_text).expect("main");
        let descriptors = vec![
            lang_frontend::analysis::UnitSourceDescriptor::new("root", "lib/lib.ko", lib_id),
            lang_frontend::analysis::UnitSourceDescriptor::new("root", "lib/sub/sub.ko", sub_id),
            lang_frontend::analysis::UnitSourceDescriptor::new("root", "app/main.ko", main_id),
        ];
        let snapshot =
            lang_frontend::analysis::analyze_unit_names(sources, descriptors, environment.clone())
                .expect("unit name snapshot");
        assert!(
            !snapshot.names().diagnostics().is_empty(),
            "expected name diagnostic for `{body}`"
        );
        let (typed, _owned) = lang_frontend::analysis::analyze_unit_recovery(&snapshot, &types)
            .unwrap_or_else(|err| {
                panic!("package misuse `{body}` must not trigger internal error: {err:?}")
            });
        assert!(
            snapshot
                .names()
                .diagnostics()
                .iter()
                .chain(typed.diagnostics())
                .any(|d| d.code().to_string() == "L0080"),
            "expected L0080 for `{body}`"
        );
    }
}

#[test]
fn package_qualified_non_callable_call_reports_l0119_without_package_as_value() {
    let (environment, types) = standard_environments();
    let mut sources = SourceMap::new();
    let (lib_source, lib_file) = parsed(
        &mut sources,
        "lib/lib.ko",
        "package lib\n\
         public object Singleton { public fun hi(): Int = 1 }\n\
         public const val TOP_CONST: Int = 7\n",
    );
    let (sub_source, sub_file) = parsed(
        &mut sources,
        "lib/sub/sub.ko",
        "package lib.sub\n\
         public object Nested { public fun hi(): Int = 2 }\n",
    );
    let (main_source, main_file) = parsed(
        &mut sources,
        "app/main.ko",
        "package app\n\
         fun ok(): Int = lib.Singleton.hi() + lib.sub.Nested.hi()\n\
         fun badObj(): Unit { lib.Singleton() }\n\
         fun badConst(): Unit { lib.TOP_CONST() }\n\
         fun badNested(): Unit { lib.sub.Nested() }\n",
    );
    let inputs = [
        SourceUnitInput::new("root", "lib/lib.ko", lib_source, &lib_file),
        SourceUnitInput::new("root", "lib/sub/sub.ko", sub_source, &sub_file),
        SourceUnitInput::new("root", "app/main.ko", main_source, &main_file),
    ];
    let index = index_compilation_unit(&sources, &inputs).expect("index");
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
        .expect("names")
        .validate()
        .expect("valid names");
    let typed =
        check_compilation_unit_types(&sources, &inputs, &names, &types).expect("raw unit types");
    assert_eq!(
        typed
            .body_diagnostics()
            .iter()
            .map(|diagnostic| (
                diagnostic.code().to_string(),
                sources.slice(diagnostic.primary_span()).unwrap(),
            ))
            .collect::<Vec<_>>(),
        [
            ("L0119".to_owned(), "lib.Singleton"),
            ("L0119".to_owned(), "lib.TOP_CONST"),
            ("L0119".to_owned(), "lib.sub.Nested"),
        ]
    );
    assert!(typed.validate().is_err());
}
