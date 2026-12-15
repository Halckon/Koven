//! SPEC-0973（Guide 12 顺序容器包含性，v0.89）：`x in c` / `x !in c` 的类型阶段合同。
//!
//! 标准源按 CLI 宿主同样方式只授予范围扩展身份；用户源不 import 任何包。`in` 绑定可信标准源中的
//! 非扩展顶层比较函数，实参按源码顺序 `[left, right]` 映射到 `(source, element)` 槽位。
use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    parser::parse_file,
    source::SourceMap,
    type_checking::{
        CompilationUnitTypes, UnitCallTarget, check_compilation_unit_types, standard_environments,
    },
};

const RANGES: &str = include_str!("../../lang-std/koven/algorithms/ranges.ko");
const TRANSFORMS: &str = include_str!("../../lang-std/koven/algorithms/transforms.ko");

/// 同包 ranges/transforms 标准源 + 用户源组成的编译单元，授权方式与 CLI 宿主一致。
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

/// 每条诊断的 (code, primary 文本)。
fn diagnostics(unit: &CompilationUnitTypes, sources: &SourceMap) -> Vec<(String, String)> {
    unit.diagnostics()
        .iter()
        .map(|d| {
            (
                d.code().to_string(),
                sources.slice(d.primary_span()).unwrap().to_owned(),
            )
        })
        .collect()
}

/// 未 import：四种容器的 `in` / `!in` 都合法，结果为 Boolean，且各自绑定可信源中同一 receiver 的比较函数；
/// 实参按源码顺序 `[left, right]`，左侧映射到第二个参数（element），右侧映射到第一个参数（source）。
#[test]
fn membership_binds_the_trusted_helper_in_source_order_without_imports() {
    let (unit, sources) = unit(
        "package app\n\
         fun f(a: Array<Int>, l: List<Int>, m: MutableList<Int>, v: View<Int>): Boolean =\n\
         (1 in a) && (2 !in l) && (3 in m) && (4 !in v) && (1 in listOf(1L))\n",
    );
    assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
    let mut bound = Vec::new();
    for call in unit.calls() {
        let UnitCallTarget::Declaration(id) = call.target() else {
            continue;
        };
        let callable = unit
            .signatures()
            .declaration(id)
            .and_then(|d| d.callable())
            .unwrap();
        if callable.name() != "containsElement" {
            continue;
        }
        assert!(call.receiver().is_none(), "helper is not an extension");
        let mapping = call
            .arguments()
            .iter()
            .map(|a| (a.argument_index(), a.parameter_index()))
            .collect::<Vec<_>>();
        assert_eq!(mapping, [(0, 1), (1, 0)], "left first, mapped to element");
        let source = callable.parameters()[0].span();
        bound.push(sources.slice(source).unwrap().to_owned());
    }
    bound.sort();
    assert_eq!(
        bound,
        [
            "source: Array<T>",
            "source: List<T>",
            "source: List<T>",
            "source: MutableList<T>",
            "source: View<T>"
        ]
    );
}

/// 元素类型不满足 Equatable：L0161，primary 为右操作数。
#[test]
fn non_equatable_elements_are_rejected_at_the_right_operand() {
    for operator in ["in", "!in"] {
        let (unit, sources) = unit(&format!(
            "package app\nclass Plain(val v: Int)\n\
             fun f(p: Plain, xs: List<Plain>): Boolean = p {operator} xs\n"
        ));
        assert_eq!(
            diagnostics(&unit, &sources),
            [("L0161".to_owned(), "xs".to_owned())]
        );
    }
}

/// 左侧不可赋给元素类型：L0084，primary 为左操作数。
#[test]
fn mismatched_left_operands_are_rejected_at_the_left_operand() {
    for operator in ["in", "!in"] {
        let (unit, sources) = unit(&format!(
            "package app\nfun f(): Boolean = \"a\" {operator} listOf(1)\n"
        ));
        assert_eq!(
            diagnostics(&unit, &sources),
            [("L0084".to_owned(), "\"a\"".to_owned())]
        );
    }
}

/// 可空容器不自动解包：L0084，primary 为右操作数（`View<T>?` 本身已由 L0163 拒绝，不在此列）。
#[test]
fn nullable_containers_are_rejected_at_the_right_operand() {
    for container in ["List<Int>?", "Array<Int>?", "MutableList<Int>?"] {
        let (unit, sources) = unit(&format!(
            "package app\nfun f(xs: {container}): Boolean = 1 in xs\n"
        ));
        assert_eq!(
            diagnostics(&unit, &sources),
            [("L0084".to_owned(), "xs".to_owned())],
            "{container}"
        );
    }
}

/// 用户同名 `contains` / `containsElement` 不参与 `in` 的解析，也不与之冲突。
#[test]
fn user_declarations_named_like_the_helper_do_not_participate() {
    let (unit, sources) = unit(
        "package app\n\
         fun contains(source: List<Int>, element: Int): Boolean = false\n\
         fun containsElement(source: List<Int>, element: Int): Boolean = false\n\
         fun f(xs: List<Int>): Boolean = 1 in xs\n",
    );
    assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
    let helpers = unit
        .calls()
        .iter()
        .filter_map(|call| match call.target() {
            UnitCallTarget::Declaration(id) => unit.signatures().declaration(id),
            _ => None,
        })
        .filter_map(|d| d.callable())
        .filter(|c| ["contains", "containsElement"].contains(&c.name()))
        .map(|c| {
            let source = c.parameters()[0].span();
            format!("{}({})", c.name(), sources.slice(source).unwrap())
        })
        .collect::<Vec<_>>();
    assert_eq!(helpers, ["containsElement(source: List<T>)"]);
}
