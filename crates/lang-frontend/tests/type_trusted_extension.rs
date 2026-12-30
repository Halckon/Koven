//! SPEC-0966（Guide v0.89 可信扩展声明）：统一准入、来源拒绝与查找规则。
//!
//! 准入只看可信标准源 + receiver 类型集合 + `borrow` + owned 结果，不再看函数名白名单；
//! 用户源码中的扩展声明一律 L0176。
use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    parser::parse_file,
    source::SourceMap,
    type_checking::{
        CallableResultSource, CompilationUnitTypes, UnitCallTarget, check_compilation_unit_types,
        standard_environments,
    },
};

/// 构造一个编译单元：`trusted` 中的每个源都授予可信扩展身份（文本源授权），`application` 为用户源。
fn unit(trusted: &[&str], application: &str) -> CompilationUnitTypes {
    let mut sources = SourceMap::new();
    let mut ids = trusted
        .iter()
        .enumerate()
        .map(|(index, text)| {
            sources
                .add_source(format!("koven-std/koven/ext/ext{index}.ko"), *text)
                .unwrap()
        })
        .collect::<Vec<_>>();
    let trusted_count = ids.len();
    ids.push(sources.add_source("app.ko", application).unwrap());
    let parsed = ids
        .iter()
        .map(|id| parse_file(&sources, &lex(&sources, *id).unwrap()).unwrap())
        .collect::<Vec<_>>();
    for file in &parsed {
        assert!(file.diagnostics().is_empty(), "{:?}", file.diagnostics());
    }
    let (environment, mut types) = standard_environments();
    for id in &ids[..trusted_count] {
        types.authorize_text_source(&sources, *id).unwrap();
    }
    let paths = (0..trusted_count)
        .map(|index| format!("koven/ext/ext{index}.ko"))
        .collect::<Vec<_>>();
    let mut inputs = ids[..trusted_count]
        .iter()
        .zip(&parsed)
        .zip(&paths)
        .map(|((id, file), path)| SourceUnitInput::new("std", path, *id, file))
        .collect::<Vec<_>>();
    inputs.push(SourceUnitInput::new(
        "app",
        "app/Main.ko",
        ids[trusted_count],
        &parsed[trusted_count],
    ));
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
        .unwrap()
        .validate()
        .unwrap();
    check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap()
}

fn codes(unit: &CompilationUnitTypes) -> Vec<String> {
    unit.diagnostics()
        .iter()
        .map(|d| d.code().to_string())
        .collect()
}

/// 已发布 receiver 调用指向的可信扩展名。
fn receiver_call_names(unit: &CompilationUnitTypes) -> Vec<String> {
    unit.calls()
        .iter()
        .filter(|call| call.receiver().is_some())
        .filter_map(|call| match call.target() {
            UnitCallTarget::Declaration(id) => unit
                .signatures()
                .declaration(id)
                .and_then(|d| d.callable())
                .filter(|c| c.trusted_extension().is_some())
                .map(|c| c.name().to_owned()),
            _ => None,
        })
        .collect()
}

#[test]
fn trusted_sources_admit_every_listed_receiver_without_a_name_whitelist() {
    let std = r#"package koven.ext
borrow fun Int.twice(): Int = this * 2
borrow fun Long.half(): Long = this / 2L
borrow fun Double.negated(): Double = -this
borrow fun Boolean.flipped(): Boolean = !this
borrow fun Char.same(): Char = this
borrow fun String.arbitrary(): Int = 1
borrow fun <T> Array<T>.count(): Int = this.size
borrow fun MutableList<Int>.total(): Long = 0L
borrow fun <T> View<T>.width(): Int = this.size
"#;
    let app = r#"package app
import koven.ext.*
fun run(xs: Array<String>, ys: MutableList<Int>): Int {
    val a = 3.twice()
    val b = 10L.half()
    val c = 1.5.negated()
    val d = true.flipped()
    val e = 'x'.same()
    val f = "s".arbitrary()
    val g = xs.count()
    val h = ys.total()
    return a + f + g
}"#;
    let unit = unit(&[std], app);
    assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
    let mut names = receiver_call_names(&unit);
    names.sort();
    assert_eq!(
        names,
        [
            "arbitrary",
            "count",
            "flipped",
            "half",
            "negated",
            "same",
            "total",
            "twice"
        ]
    );
    for callable in unit
        .signatures()
        .declarations()
        .iter()
        .filter_map(|d| d.callable())
        .filter(|c| c.receiver().is_some())
    {
        let binding = callable
            .trusted_extension()
            .unwrap_or_else(|| panic!("{} must bind", callable.name()));
        assert_eq!(binding.callable(), callable.target());
        assert_eq!(binding.receiver_type(), callable.receiver().unwrap().ty());
        assert_eq!(callable.result_source(), CallableResultSource::Owned);
        assert!(callable.extension_receiver_symbol().is_some());
    }
}

#[test]
fn user_source_extensions_report_l0176_whatever_the_receiver_or_mode() {
    for declaration in [
        "fun Int.twice(): Int = this * 2",
        "borrow fun Int.twice(): Int = this * 2",
        "borrow fun String.size(): Int = 0",
        "borrow fun <T> List<T>.first2(): Int = 0",
        "own fun String.take2(): Int = 0",
        "borrow fun String.view(): borrow String from this = this",
    ] {
        let unit = unit(&[], &format!("package app\n{declaration}"));
        let codes = codes(&unit);
        assert!(
            codes.contains(&"L0176".to_owned()),
            "{declaration}: {codes:?}"
        );
        assert!(
            !codes.contains(&"L0164".to_owned()),
            "{declaration}: {codes:?}"
        );
        assert!(
            unit.signatures()
                .declarations()
                .iter()
                .filter_map(|d| d.callable())
                .all(|c| c.trusted_extension().is_none() && c.range_extension().is_none())
        );
    }
}

#[test]
fn trusted_sources_still_reject_shapes_outside_the_admitted_set_with_l0164() {
    for declaration in [
        "borrow fun String.view(): borrow String from this = this",
        "own fun String.take2(): Int = 0",
        "borrow fun <T> T.itself(): Int = 0",
        "borrow fun Rc<Int>.shared(): Int = 0",
    ] {
        let unit = unit(
            &[&format!("package koven.ext\n{declaration}")],
            "package app",
        );
        let codes = codes(&unit);
        assert!(
            codes.contains(&"L0164".to_owned()),
            "{declaration}: {codes:?}"
        );
        assert!(
            !codes.contains(&"L0176".to_owned()),
            "{declaration}: {codes:?}"
        );
    }
}

#[test]
fn members_win_without_falling_back_to_extensions() {
    // `toLong` 是 Int 的内建成员：同名可信扩展不参与，结果仍是 Long。
    let unit = unit(
        &["package koven.ext\nborrow fun Int.toLong(): Int = 0"],
        "package app\nimport koven.ext.*\nfun run(x: Int): Long = x.toLong()",
    );
    assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
    assert!(receiver_call_names(&unit).is_empty());
}

#[test]
fn extensions_are_invisible_until_their_package_is_imported() {
    let std = "package koven.ext\nborrow fun Int.twice(): Int = this * 2";
    // 未 import 时与不存在相同：不发布 receiver 调用（与既有 String 扩展一致，恢复可保持 deferred）。
    let hidden = unit(&[std], "package app\nfun run(): Int = 3.twice()");
    assert!(receiver_call_names(&hidden).is_empty());
    for import in ["import koven.ext.twice", "import koven.ext.*"] {
        let visible = unit(
            &[std],
            &format!("package app\n{import}\nfun run(): Int = 3.twice()"),
        );
        assert!(
            visible.diagnostics().is_empty(),
            "{import}: {:?}",
            visible.diagnostics()
        );
        assert_eq!(receiver_call_names(&visible), ["twice"]);
    }
}

#[test]
fn receiver_types_match_structurally_without_list_and_mutable_list_cross_matching() {
    let std = "package koven.ext\nborrow fun <T> List<T>.firstOr(fallback: Int): Int = fallback";
    let list = unit(
        &[std],
        "package app\nimport koven.ext.*\nfun run(xs: List<String>): Int = xs.firstOr(0)",
    );
    assert!(list.diagnostics().is_empty(), "{:?}", list.diagnostics());
    assert_eq!(receiver_call_names(&list), ["firstOr"]);
    let mutable = unit(
        &[std],
        "package app\nimport koven.ext.*\nfun run(xs: MutableList<String>): Int = xs.firstOr(0)",
    );
    assert!(receiver_call_names(&mutable).is_empty());
    // 不做可空解包与数值 widening。
    let nullable = unit(
        &["package koven.ext\nborrow fun Int.twice(): Int = this * 2"],
        "package app\nimport koven.ext.*\nfun run(x: Int?, y: Short): Int { val a = x.twice(); return y.twice() }",
    );
    assert!(receiver_call_names(&nullable).is_empty());
}

#[test]
fn two_applicable_trusted_extensions_are_an_l0124_ambiguity() {
    // Int 实参对 `Int` 与 `Int?` 形参都适用；不按“更具体”打破歧义。
    let std = "package koven.ext\nborrow fun Int.pick(x: Int): Int = 1\nborrow fun Int.pick(x: Int?): Int = 2";
    let unit = unit(
        &[std],
        "package app\nimport koven.ext.*\nfun run(y: Int): Int = 3.pick(y)",
    );
    assert!(
        codes(&unit).contains(&"L0124".to_owned()),
        "{:?}",
        codes(&unit)
    );
}

// SPEC-0972（Guide v0.91）：Map/MutableMap 进入 receiver 集合，两者互不匹配，键仍受 Hashable 准入。
#[test]
fn map_and_mutable_map_receivers_bind_without_cross_matching() {
    let std = r#"package koven.ext
borrow fun <K : Hashable, V> Map<K, V>.entryCount(): Int = this.size
borrow fun <K : Hashable, V> MutableMap<K, V>.mutableEntryCount(): Int = this.size
borrow fun Map<String, Int>.concrete(): Int = 0
"#;
    let unit_ok = unit(
        &[std],
        r#"package app
import koven.ext.*
fun run(m: Map<String, Int>, n: MutableMap<Int, String?>): Int = m.entryCount() + n.mutableEntryCount() + m.concrete()"#,
    );
    assert!(
        unit_ok.diagnostics().is_empty(),
        "{:?}",
        unit_ok.diagnostics()
    );
    let mut names = receiver_call_names(&unit_ok);
    names.sort();
    assert_eq!(names, ["concrete", "entryCount", "mutableEntryCount"]);
    // Map 扩展不匹配 MutableMap receiver，反之亦然。
    let crossed = unit(
        &[std],
        r#"package app
import koven.ext.*
fun run(m: Map<String, Int>, n: MutableMap<String, Int>): Int { val a = n.entryCount(); return m.mutableEntryCount() }"#,
    );
    assert!(receiver_call_names(&crossed).is_empty());
    // 具体键值类型逐项结构匹配。
    let mismatched = unit(
        &[std],
        "package app\nimport koven.ext.*\nfun run(m: Map<String, Long>): Int = m.concrete()",
    );
    assert!(receiver_call_names(&mismatched).is_empty());
}

#[test]
fn map_receiver_members_win_over_trusted_extensions() {
    let std = "package koven.ext\nborrow fun <K : Hashable, V> Map<K, V>.contains(key: K): Int = 0";
    let unit = unit(
        &[std],
        "package app\nimport koven.ext.*\nfun run(m: Map<String, Int>): Boolean = m.contains(\"a\")",
    );
    assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
    assert!(receiver_call_names(&unit).is_empty());
}

#[test]
fn map_receiver_keys_without_hashable_bound_keep_l0161() {
    let unit = unit(
        &["package koven.ext\nborrow fun <K, V> Map<K, V>.entryCount(): Int = 0"],
        "package app",
    );
    let codes = codes(&unit);
    assert!(codes.contains(&"L0161".to_owned()), "{codes:?}");
    assert!(!codes.contains(&"L0176".to_owned()), "{codes:?}");
}

#[test]
fn user_source_map_extensions_report_l0176() {
    let unit = unit(
        &[],
        "package app\nborrow fun <K : Hashable, V> Map<K, V>.entryCount(): Int = 0",
    );
    let codes = codes(&unit);
    assert!(codes.contains(&"L0176".to_owned()), "{codes:?}");
    assert!(!codes.contains(&"L0164".to_owned()), "{codes:?}");
}

// Guide v0.94：可信扩展属性（`val [type_params] R.name: T get() = e`）
#[test]
fn trusted_extension_properties_bind_and_resolve_for_scalars_move_only_and_generics() {
    let std = r#"package koven.ext
val Int.doubled: Int get() = this * 2
val Long.doubled: Long get() = this * 2L
val Double.halved: Double get() = this / 2.0
val String.tag: Int get() = if (this == "") 0 else 5
val <T> List<T>.count: Int get() = this.size
"#;
    let app = r#"package app
import koven.ext.*
fun run(s: String, xs: List<Int>): Int {
    val a = 5.doubled
    val b = (-3).doubled
    val c = 10L.doubled
    val d = 4.0.halved
    val e = s.tag
    val f = xs.count
    return a + b + e + f
}"#;
    let unit = unit(&[std], app);
    assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
    let mut names = receiver_call_names(&unit);
    names.sort();
    assert_eq!(
        names,
        ["count", "doubled", "doubled", "doubled", "halved", "tag"]
    );
    for callable in unit
        .signatures()
        .declarations()
        .iter()
        .filter_map(|d| d.callable())
        .filter(|c| c.receiver().is_some())
    {
        let binding = callable
            .trusted_extension()
            .unwrap_or_else(|| panic!("{} must bind", callable.name()));
        assert!(
            binding.is_property(),
            "{} must mark is_property=true",
            callable.name()
        );
    }
}

#[test]
fn user_source_extension_properties_report_l0176_and_outside_receiver_reports_l0164() {
    let user = unit(&[], "package app\nval Int.doubled: Int get() = this * 2");
    let user_codes = codes(&user);
    assert!(user_codes.contains(&"L0176".to_owned()), "{user_codes:?}");
    assert!(!user_codes.contains(&"L0164".to_owned()), "{user_codes:?}");

    let outside = unit(
        &["package koven.ext\nval Rc<Int>.count: Int get() = 0"],
        "package app",
    );
    let outside_codes = codes(&outside);
    assert!(
        outside_codes.contains(&"L0164".to_owned()),
        "{outside_codes:?}"
    );
    assert!(
        !outside_codes.contains(&"L0176".to_owned()),
        "{outside_codes:?}"
    );
}

#[test]
fn extension_properties_and_extension_functions_do_not_cross_match() {
    let std = r#"package koven.ext
val Int.prop: Int get() = this + 1
borrow fun Int.func(): Int = this + 2
"#;
    // 扩展属性不得作为扩展函数以 `3.prop()` 直接调用（求值 `3.prop` 得 Int 后不可调用）
    let prop_as_call = unit(
        &[std],
        "package app\nimport koven.ext.*\nfun run(): Int = 3.prop()",
    );
    assert!(
        !prop_as_call.diagnostics().is_empty(),
        "calling extension property with () must fail"
    );

    // 扩展函数不得省略 `()` 作为属性读取（未匹配到扩展属性，保持 deferred 且不发布 receiver 调用）
    let func_as_prop = unit(
        &[std],
        "package app\nimport koven.ext.*\nfun run(): Int = 3.func",
    );
    assert!(receiver_call_names(&func_as_prop).is_empty());
}

#[test]
fn extension_property_members_win_and_ambiguous_imports_report_l0124() {
    // 内建成员 `Char.code` 与 `List.size` 优先于同名可信扩展属性
    let member_wins = unit(
        &[
            "package koven.ext\nval Char.code: Long get() = 0L\nval <T> List<T>.size: Long get() = 0L",
        ],
        "package app\nimport koven.ext.*\nfun run(c: Char, xs: List<Int>): Int = c.code + xs.size",
    );
    assert!(
        member_wins.diagnostics().is_empty(),
        "{:?}",
        member_wins.diagnostics()
    );
    assert!(receiver_call_names(&member_wins).is_empty());

    // 未 import 时不可见（与扩展函数一致，不发布 receiver 调用）
    let hidden = unit(
        &["package koven.ext\nval Int.doubled: Int get() = this * 2"],
        "package app\nfun run(): Int = 3.doubled",
    );
    assert!(receiver_call_names(&hidden).is_empty());

    // 两个同时匹配 `List<Int>` 的扩展属性 -> L0124
    let ambiguous = unit(
        &[
            "package koven.ext\nval <T> List<T>.dup: Int get() = 1\nval List<Int>.dup: Int get() = 2",
        ],
        "package app\nimport koven.ext.*\nfun run(xs: List<Int>): Int = xs.dup",
    );
    assert!(
        codes(&ambiguous).contains(&"L0124".to_owned()),
        "{:?}",
        codes(&ambiguous)
    );
}

#[test]
fn extension_property_rejects_duplicate_type_parameter_conflict_before_ambiguity() {
    let only_same = r#"package koven.ext
val <K : Hashable> Map<K, K>.same: Int get() = 1
"#;
    let mismatched = unit(
        &[only_same],
        "package app\nimport koven.ext.*\nfun run(m: Map<Int, String>): Int = m.same",
    );
    assert!(
        receiver_call_names(&mismatched).is_empty(),
        "Map<K, K>.same must not match Map<Int, String>"
    );

    let with_general = r#"package koven.ext
val <K : Hashable> Map<K, K>.same: Int get() = 1
val <K : Hashable, V> Map<K, V>.same: Int get() = 2
"#;
    // 对 Map<Int, String> 仅第二个候选合法，不得误报 L0124。
    let resolved = unit(
        &[with_general],
        "package app\nimport koven.ext.*\nfun run(m: Map<Int, String>): Int = m.same",
    );
    assert!(
        resolved.diagnostics().is_empty(),
        "{:?}",
        resolved.diagnostics()
    );
    assert_eq!(receiver_call_names(&resolved), ["same"]);

    // 对 Map<Int, Int> 两个候选同时合法，应报 L0124。
    let ambiguous = unit(
        &[with_general],
        "package app\nimport koven.ext.*\nfun run(m: Map<Int, Int>): Int = m.same",
    );
    assert!(
        codes(&ambiguous).contains(&"L0124".to_owned()),
        "{:?}",
        codes(&ambiguous)
    );
}

#[test]
fn safe_call_reads_trusted_extension_properties_on_nullable_and_non_null_receivers() {
    let std = r#"package koven.ext
val Int.doubled: Int get() = this * 2
"#;
    let app = r#"package app
import koven.ext.*
fun f(x: Int?): Int? = x?.doubled
fun g(x: Int): Int? = x?.doubled
"#;
    let checked = unit(&[std], app);
    assert!(
        checked.diagnostics().is_empty(),
        "{:?}",
        checked.diagnostics()
    );
    assert_eq!(receiver_call_names(&checked), ["doubled", "doubled"]);
}

#[test]
fn trusted_nominal_extension_admission_is_limited_to_duration_properties() {
    let time_source = r#"package koven.time
value class Duration(val nanos: Long)
value class TimeMark(val nanos: Long)
value class Instant(val secs: Long)
val Duration.okProp: Long get() = this.nanos
borrow fun Duration.badFunc(): Long = this.nanos
val TimeMark.badMarkProp: Long get() = this.nanos
val Instant.badInstantProp: Long get() = this.secs
"#;
    let mut sources = SourceMap::new();
    let time_id = sources
        .add_source("koven-std/koven/time/time.ko", time_source)
        .unwrap();
    let app_id = sources.add_source("app.ko", "package app").unwrap();
    let time_parsed = parse_file(&sources, &lex(&sources, time_id).unwrap()).unwrap();
    let app_parsed = parse_file(&sources, &lex(&sources, app_id).unwrap()).unwrap();
    let (environment, mut types) = standard_environments();
    types.authorize_time_source(&sources, time_id).unwrap();
    types.authorize_text_source(&sources, time_id).unwrap();
    let inputs = [
        SourceUnitInput::new("std", "koven/time/time.ko", time_id, &time_parsed),
        SourceUnitInput::new("app", "app/Main.ko", app_id, &app_parsed),
    ];
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
        .unwrap()
        .validate()
        .unwrap();
    let checked = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
    let l0164_count = codes(&checked)
        .iter()
        .filter(|c| c.as_str() == "L0164")
        .count();
    assert_eq!(
        l0164_count,
        3,
        "Duration function, TimeMark property, and Instant property must each report L0164: {:?}",
        codes(&checked)
    );
    let bound: Vec<&str> = checked
        .signatures()
        .declarations()
        .iter()
        .filter_map(|d| d.callable())
        .filter(|c| c.trusted_extension().is_some())
        .map(|c| c.name())
        .collect();
    assert_eq!(bound, ["okProp"]);
}

#[test]
fn trusted_sequential_and_view_extensions_admit_borrow_from_this_and_reject_out_of_scope_shapes() {
    let std = r#"package koven.algorithms
borrow fun <T> Array<T>.head(): borrow T from this = this[0]
borrow fun <T> List<T>.head(): borrow T from this = this[0]
borrow fun <T> MutableList<T>.head(): borrow T from this = this[0]
borrow fun <T> View<T>.head(): borrow T from this = this[0]
"#;
    let mut sources = SourceMap::new();
    let std_id = sources
        .add_source("koven-std/koven/algorithms/ranges.ko", std)
        .unwrap();
    let app_id = sources
        .add_source(
            "app.ko",
            r#"package app
import koven.algorithms.*
fun peek(borrow s: String): Int = 1
fun run(a: Array<String>, l: List<String>, m: MutableList<String>, v: View<String>): Int =
    peek(a.head()) + peek(l.head()) + peek(m.head()) + peek(v.head())
"#,
        )
        .unwrap();
    let std_parsed = parse_file(&sources, &lex(&sources, std_id).unwrap()).unwrap();
    let app_parsed = parse_file(&sources, &lex(&sources, app_id).unwrap()).unwrap();
    let (environment, mut types) = standard_environments();
    types.authorize_range_source(&sources, std_id).unwrap();
    types
        .authorize_range_extension_source(&sources, std_id)
        .unwrap();
    let inputs = [
        SourceUnitInput::new("std", "koven/algorithms/ranges.ko", std_id, &std_parsed),
        SourceUnitInput::new("app", "app/Main.ko", app_id, &app_parsed),
    ];
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
        .unwrap()
        .validate()
        .unwrap();
    let checked = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
    assert!(
        checked.diagnostics().is_empty(),
        "{:?}",
        checked.diagnostics()
    );
    assert_eq!(
        receiver_call_names(&checked),
        ["head", "head", "head", "head"]
    );
    assert_eq!(checked.range_element_places().len(), 1);

    // Out-of-scope trusted borrow-return shapes report L0164.
    for declaration in [
        "borrow fun <T> List<T>.fromParam(borrow other: T): borrow T from other = other",
        "borrow fun <K : Hashable, V> Map<K, V>.badMap(borrow k: K): borrow V from this = this[k]",
    ] {
        let rejected = unit(
            &[&format!("package koven.ext\n{declaration}")],
            "package app",
        );
        let diag_codes = codes(&rejected);
        assert!(
            diag_codes.contains(&"L0164".to_owned()),
            "{declaration}: {diag_codes:?}"
        );
        assert!(
            !diag_codes.contains(&"L0176".to_owned()),
            "{declaration}: {diag_codes:?}"
        );
    }

    // SPEC-1336：用户源码按值读取 Copyable 元素；MoveOnly 元素仍不能取出。
    let copyable = unit(&[], "package app\nfun first(v: View<Int>): Int = v[0]");
    assert!(copyable.diagnostics().is_empty() && copyable.element_places().is_empty());
    assert_eq!(copyable.range_element_places().len(), 1);
    let move_only = unit(&[], "package app\nfun bad(v: View<String>): String = v[0]");
    assert!(
        move_only.range_element_places().is_empty() && move_only.element_places().is_empty(),
        "user code must not record a movable element place"
    );
}

#[test]
fn trusted_inout_extensions_admit_array_and_mutable_list_and_reject_other_shapes() {
    use lang_frontend::type_checking::ParameterMode;

    let std = r#"package koven.ext
inout fun <T> Array<T>.flip(): Unit {
    if (this.size > 1) {
        this.swap(0, this.size - 1)
    }
}
inout fun <T> MutableList<T>.flip(): Unit {
    if (this.size > 1) {
        this.swap(0, this.size - 1)
    }
}
"#;
    let app = r#"package app
import koven.ext.*
fun run(inout a: Array<Int>, inout m: MutableList<String>): Unit {
    a.flip()
    m.flip()
}
"#;
    let checked = unit(&[std], app);
    assert!(
        checked.diagnostics().is_empty(),
        "{:?}",
        checked.diagnostics()
    );
    assert_eq!(receiver_call_names(&checked), ["flip", "flip"]);
    for callable in checked
        .signatures()
        .declarations()
        .iter()
        .filter_map(|d| d.callable())
        .filter(|c| c.receiver().is_some())
    {
        let binding = callable
            .trusted_extension()
            .unwrap_or_else(|| panic!("{} must bind", callable.name()));
        assert_eq!(binding.receiver_mode(), ParameterMode::Inout);
        assert!(!binding.is_property());
    }

    // Out-of-scope trusted inout receivers or borrow-return shapes report L0164.
    for declaration in [
        "inout fun <T> List<T>.bad(): Unit {}",
        "inout fun <T> View<T>.bad(): Unit {}",
        "inout fun Int.bad(): Unit {}",
        "inout fun String.bad(): Unit {}",
        "inout fun <K : Hashable, V> MutableMap<K, V>.bad(): Unit {}",
        "inout fun <T> Array<T>.badBorrow(): borrow T from this = this[0]",
    ] {
        let rejected = unit(
            &[&format!("package koven.ext\n{declaration}")],
            "package app",
        );
        let diag_codes = codes(&rejected);
        assert!(
            diag_codes.contains(&"L0164".to_owned()),
            "{declaration}: {diag_codes:?}"
        );
        assert!(
            !diag_codes.contains(&"L0176".to_owned()),
            "{declaration}: {diag_codes:?}"
        );
    }

    // User-source inout extensions always report L0176 (not L0164).
    for declaration in [
        "inout fun <T> Array<T>.myFlip(): Unit {}",
        "inout fun <T> MutableList<T>.myFlip(): Unit {}",
        "inout fun Int.myFlip(): Unit {}",
    ] {
        let rejected = unit(&[], &format!("package app\n{declaration}"));
        let diag_codes = codes(&rejected);
        assert!(
            diag_codes.contains(&"L0176".to_owned()),
            "{declaration}: {diag_codes:?}"
        );
        assert!(
            !diag_codes.contains(&"L0164".to_owned()),
            "{declaration}: {diag_codes:?}"
        );
    }
}
