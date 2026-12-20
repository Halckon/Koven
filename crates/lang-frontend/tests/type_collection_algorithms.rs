//! Guide 12 只读集合算法的标准源类型准入与选择。
//!
//! 标准源按 CLI 宿主同样方式授权；四种 receiver 各自声明同名成员，
//! 调用按 receiver 结构精确选择，上界违例沿用既有诊断。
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

const RANGES: &str = include_str!("../../lang-std/koven/algorithms/ranges.ko");
const TRANSFORMS: &str = include_str!("../../lang-std/koven/algorithms/transforms.ko");

/// 同包 ranges/transforms 标准源 + 用户源组成的编译单元，授权方式与 CLI
/// 宿主一致；返回类型产物与 SourceMap（用于切出 receiver 声明文本）。
fn unit(application: &str) -> (CompilationUnitTypes, SourceMap) {
    let mut sources = SourceMap::new();
    let ranges = sources
        .add_source("koven-std/koven/algorithms/ranges.ko", RANGES)
        .unwrap();
    let standard = sources
        .add_source("koven-std/koven/algorithms/transforms.ko", TRANSFORMS)
        .unwrap();
    let app = sources.add_source("app.ko", application).unwrap();
    let parsed = [ranges, standard, app]
        .iter()
        .map(|id| parse_file(&sources, &lex(&sources, *id).unwrap()).unwrap())
        .collect::<Vec<_>>();
    for file in &parsed {
        assert!(file.diagnostics().is_empty(), "{:?}", file.diagnostics());
    }
    let (environment, mut types) = standard_environments();
    types.authorize_range_source(&sources, ranges).unwrap();
    types
        .authorize_range_extension_source(&sources, ranges)
        .unwrap();
    types
        .authorize_range_extension_source(&sources, standard)
        .unwrap();
    let inputs = [
        SourceUnitInput::new("std", "koven/algorithms/ranges.ko", ranges, &parsed[0]),
        SourceUnitInput::new(
            "std",
            "koven/algorithms/transforms.ko",
            standard,
            &parsed[1],
        ),
        SourceUnitInput::new("app", "app/Main.ko", app, &parsed[2]),
    ];
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
        .unwrap()
        .validate()
        .unwrap();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
    (typed, sources)
}

fn codes(unit: &CompilationUnitTypes) -> Vec<String> {
    unit.diagnostics()
        .iter()
        .map(|d| d.code().to_string())
        .collect()
}

/// 已发布 receiver 调用选中的可信扩展，以“receiver 声明文本.成员名”表示。
fn selected(unit: &CompilationUnitTypes, sources: &SourceMap) -> Vec<String> {
    unit.calls()
        .iter()
        .filter(|call| call.receiver().is_some())
        .filter_map(|call| match call.target() {
            UnitCallTarget::Declaration(id) => unit
                .signatures()
                .declaration(id)
                .and_then(|d| d.callable())
                .filter(|c| c.trusted_extension().is_some()),
            _ => None,
        })
        .map(|callable| {
            let receiver = callable.receiver().unwrap().declaration_span();
            let selected = format!("{}.{}", sources.slice(receiver).unwrap(), callable.name());
            if selected == "View<T>.map" {
                let source = receiver.source_id();
                assert_eq!(callable.trusted_extension().unwrap().source(), source);
                assert_eq!(sources.source_text(source).unwrap(), RANGES);
            }
            selected
        })
        .collect()
}

const IMPORTS: &str = "import koven.algorithms.map\nimport koven.algorithms.fold\nimport koven.algorithms.contains\nimport koven.algorithms.indexOf\n";

#[test]
fn every_member_binds_as_a_trusted_extension_on_all_four_receivers() {
    let (unit, sources) = unit("package app");
    assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
    let mut bound = unit
        .signatures()
        .declarations()
        .iter()
        .filter_map(|d| d.callable())
        // 同包 ranges.ko 的 take/drop/dropLast 走范围绑定，不在本片范围。
        .filter(|c| {
            c.receiver().is_some() && ["map", "fold", "contains", "indexOf"].contains(&c.name())
        })
        .map(|c| {
            assert!(c.trusted_extension().is_some(), "{} must bind", c.name());
            assert_eq!(c.result_source(), CallableResultSource::Owned);
            let receiver = c.receiver().unwrap().declaration_span();
            format!("{}.{}", sources.slice(receiver).unwrap(), c.name())
        })
        .collect::<Vec<_>>();
    bound.sort();
    let mut expected = Vec::new();
    for receiver in ["Array<T>", "List<T>", "MutableList<T>", "View<T>"] {
        for member in ["contains", "fold", "indexOf", "map"] {
            expected.push(format!("{receiver}.{member}"));
        }
    }
    expected.sort();
    assert_eq!(bound, expected);
}

#[test]
fn calls_select_the_declaration_for_the_exact_receiver_without_cross_matching() {
    // List 与 MutableList 各选自己的声明：同名四个 receiver 扩展不构成歧义，也不互配。
    let (unit, sources) = unit(&format!(
        "package app\n{IMPORTS}\
fun run(a: Array<Int>, l: List<Int>, m: MutableList<Int>, v: View<Int>): Int {{\n\
    val la: List<Int> = a.map {{ it * 2 }}\n\
    val ll: List<Long> = l.map {{ it.toLong() }}\n\
    val lm: List<Boolean> = m.map {{ it > 0 }}\n\
    val lv: List<Int> = v.map {{ it + 1 }}\n\
    val s = l.fold(0L) {{ acc, x -> acc + x.toLong() }}\n\
    val c = m.contains(3)\n\
    return v.indexOf(1) + a.indexOf(2)\n\
}}"
    ));
    assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
    assert_eq!(
        selected(&unit, &sources),
        [
            "Array<T>.map",
            "List<T>.map",
            "MutableList<T>.map",
            "View<T>.map",
            "List<T>.fold",
            "MutableList<T>.contains",
            "View<T>.indexOf",
            "Array<T>.indexOf",
        ]
    );
}

#[test]
fn members_are_invisible_until_imported() {
    let (hidden, sources) = unit(
        "package app\nfun run(l: List<Int>): Int = l.indexOf(1)\n\
         fun hidden(v: View<Int>): List<Int> = v.map { it + 1 }",
    );
    // 未 import 时与不存在相同：不发布 receiver 调用（恢复沿既有 deferred 路径）。
    assert!(selected(&hidden, &sources).is_empty());
    let (visible, sources) =
        unit("package app\nimport koven.algorithms.*\nfun run(l: List<Int>): Int = l.indexOf(1)");
    assert!(
        visible.diagnostics().is_empty(),
        "{:?}",
        visible.diagnostics()
    );
    assert_eq!(selected(&visible, &sources), ["List<T>.indexOf"]);
}

#[test]
fn fold_rejects_a_move_only_accumulator_with_l0115() {
    // 本版 `R : Copyable`：String 累加器违反上界（MoveOnly 累加器延后，F8）。
    let (unit, _) = unit(&format!(
        "package app\n{IMPORTS}\
fun run(l: List<Int>): Int {{\n\
    val joined = l.fold(\"\".clone()) {{ acc, x -> acc }}\n\
    return 0\n\
}}"
    ));
    assert!(
        codes(&unit).contains(&"L0115".to_owned()),
        "{:?}",
        unit.diagnostics()
    );
}

#[test]
fn contains_and_index_of_require_equatable_elements_with_l0161() {
    for call in ["l.contains(probe)", "l.indexOf(probe)"] {
        let (unit, _) = unit(&format!(
            "package app\n{IMPORTS}\
class Item(val n: Int)\n\
fun run(l: List<Item>, probe: Item): Unit {{\n\
    val found = {call}\n\
}}"
        ));
        assert!(
            codes(&unit).contains(&"L0161".to_owned()),
            "{call}: {:?}",
            unit.diagnostics()
        );
    }
}
