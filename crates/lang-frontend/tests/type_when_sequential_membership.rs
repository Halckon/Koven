//! SPEC-0981（Guide 06 `when` 分支中的顺序容器包含性）：`when (s) { in c -> }` 的类型阶段合同。
//! 标准源授权方式与 `type_sequential_membership.rs` 相同；用户源不 import 任何包。
use lang_frontend::{
    diagnostic::DiagnosticDetail,
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{UnitDropPoint, UnitDropTarget, check_compilation_unit_ownership},
    parser::{Expression, WhenCondition, parse_file},
    source::SourceMap,
    type_checking::{
        CompilationUnitTypes, FinalTypeAdmissionError, UnitExpressionId,
        check_compilation_unit_types, complete_compilation_unit_types, standard_environments,
    },
};

const RANGES: &str = include_str!("../../lang-std/koven/algorithms/ranges.ko");
const TRANSFORMS: &str = include_str!("../../lang-std/koven/algorithms/transforms.ko");

/// `(code, primary 文本, 首个 label 文本)`。
type Row = (String, String, Option<String>);

struct Checked {
    unit: CompilationUnitTypes,
    /// 类型检查诊断；为空时补上最终准入诊断，再为空时补上所有权诊断。
    rows: Vec<Row>,
    /// 用户源中的 `when` 表达式，按源码顺序。
    whens: Vec<UnitExpressionId>,
    /// 每个 `when` 的 `in` / `!in` 右侧：`(control, entry, alternative, receiver)`。
    receivers: Vec<(UnitExpressionId, usize, usize, UnitExpressionId)>,
    /// 类型合法时的析构事实。
    drops: Vec<(UnitDropPoint, UnitDropTarget)>,
    sources: SourceMap,
}

fn check(application: &str) -> Checked {
    let mut sources = SourceMap::new();
    let ranges = sources
        .add_source("koven-std/koven/algorithms/ranges.ko", RANGES)
        .unwrap();
    let standard = sources
        .add_source("koven-std/koven/algorithms/transforms.ko", TRANSFORMS)
        .unwrap();
    let app = sources
        .add_source("app.ko", format!("package app\n{application}"))
        .unwrap();
    let parsed = [ranges, standard, app]
        .iter()
        .map(|id| parse_file(&sources, &lex(&sources, *id).unwrap()).unwrap())
        .collect::<Vec<_>>();
    for file in &parsed {
        assert!(file.diagnostics().is_empty(), "{:?}", file.diagnostics());
    }
    let (environment, mut types) = standard_environments();
    types.authorize_range_source(&sources, ranges).unwrap();
    for source in [ranges, standard] {
        types
            .authorize_range_extension_source(&sources, source)
            .unwrap();
    }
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
    let unit = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
    let row = |d: &lang_frontend::diagnostic::Diagnostic| {
        let text = |span| sources.slice(span).unwrap().to_owned();
        (
            d.code().to_string(),
            text(d.primary_span()),
            d.details().iter().find_map(|detail| match detail {
                DiagnosticDetail::Label(label) => Some(text(label.span())),
                _ => None,
            }),
        )
    };
    let mut rows = unit.diagnostics().iter().map(row).collect::<Vec<_>>();
    let mut drops = Vec::new();
    if rows.is_empty() {
        match complete_compilation_unit_types(&sources, &inputs, &names, &types, &unit) {
            Ok(_) => {
                let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
                    .unwrap()
                    .validate()
                    .unwrap();
                let owned =
                    check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
                        .unwrap();
                rows.extend(owned.diagnostics().iter().map(row));
                assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
                drops.extend(owned.drops().iter().map(|row| (row.point(), row.target())));
            }
            Err(FinalTypeAdmissionError::Diagnostics(found)) => {
                rows.extend(found.iter().map(row));
            }
            Err(other) => panic!("{other:?}"),
        }
    }
    let app_unit = names
        .names()
        .index()
        .source_units()
        .iter()
        .find(|unit| unit.source_id() == app)
        .unwrap()
        .id();
    let mut whens = Vec::new();
    let mut receivers = Vec::new();
    for (id, node) in parsed[2].ast().expressions().iter() {
        let Expression::When { entries, .. } = node.payload() else {
            continue;
        };
        let control = UnitExpressionId::new(app_unit, id);
        whens.push(control);
        for (entry, row) in entries.iter().enumerate() {
            for (alternative, condition) in row.conditions.iter().enumerate() {
                if let WhenCondition::Contains { expression, .. } = condition {
                    let receiver = UnitExpressionId::new(app_unit, *expression);
                    receivers.push((control, entry, alternative, receiver));
                }
            }
        }
    }
    Checked {
        unit,
        rows,
        whens,
        receivers,
        drops,
        sources,
    }
}

fn row(code: &str, primary: &str, label: Option<&str>) -> Row {
    (code.into(), primary.into(), label.map(Into::into))
}

/// 四种容器都登记到各自 receiver 的可信比较函数；不登记普通调用，也不受用户同名声明影响。
#[test]
fn selectors_bind_the_trusted_helper_without_publishing_a_call() {
    let checked = check(
        "fun containsElement(source: List<Int>, element: Int): Boolean = false\n\
         fun f(x: Int, a: Array<Int>, l: List<Int>, m: MutableList<Int>, v: View<Int>): Int =\n\
         when (x) { in a -> 1; !in l, in m -> 2; in v -> 3; else -> 4 }\n",
    );
    assert_eq!(checked.rows, []);
    let [control] = checked.whens[..] else {
        panic!("one when")
    };
    let facts = [(0, 0), (1, 0), (1, 1), (2, 0)].map(|(entry, alternative)| {
        let fact = checked
            .unit
            .sequential_when_membership(control, entry, alternative)
            .expect("checked membership");
        let helper = checked
            .unit
            .signatures()
            .declaration(fact.helper())
            .and_then(|declaration| declaration.callable())
            .unwrap();
        assert_eq!(helper.name(), "containsElement");
        (
            checked
                .sources
                .slice(helper.parameters()[0].span())
                .unwrap()
                .to_owned(),
            fact.negated(),
        )
    });
    assert_eq!(
        facts,
        [
            ("source: Array<T>".to_owned(), false),
            ("source: List<T>".to_owned(), true),
            ("source: MutableList<T>".to_owned(), false),
            ("source: View<T>".to_owned(), false),
        ]
    );
    assert!(
        checked
            .unit
            .calls()
            .iter()
            .all(|call| call.expression().source_unit() != control.source_unit()),
        "the condition is not a source call"
    );
}

/// 元素不满足 Equatable：L0161 报在容器上。
#[test]
fn non_equatable_elements_are_rejected_at_the_container() {
    for operator in ["in", "!in"] {
        let checked = check(&format!(
            "class Plain(val v: Int)\nfun f(p: Plain, xs: List<Plain>): Int =\n\
             when (p) {{ {operator} xs -> 1; else -> 2 }}\n"
        ));
        assert_eq!(checked.rows, [row("L0161", "xs", None)]);
    }
}

/// subject 独立定型且不解包：不可赋给元素类型时 L0107 报在容器上，label 指向 subject。
#[test]
fn mismatched_subjects_are_rejected_at_the_container_with_a_subject_label() {
    for (subject, container) in [
        ("x", "listOf(\"a\")"),
        ("n", "listOf(1)"),
        ("1", "listOf(1L)"),
    ] {
        let checked = check(&format!(
            "fun f(x: Int, n: Int?): Int = when ({subject}) {{ in {container} -> 1; else -> 2 }}\n"
        ));
        assert_eq!(checked.rows, [row("L0107", container, Some(subject))]);
    }
}

/// 可空容器不自动解包：L0084 报在容器上。
#[test]
fn nullable_containers_are_rejected_at_the_container() {
    for container in ["List<Int>?", "Array<Int>?", "MutableList<Int>?"] {
        let checked = check(&format!(
            "fun f(x: Int, xs: {container}): Int = when (x) {{ in xs -> 1; else -> 2 }}\n"
        ));
        assert_eq!(checked.rows, [row("L0084", "xs", None)], "{container}");
    }
}

/// subjectless 形态仍是 L0107；不可 `in` 的右侧不再静默通过，留给最终准入 L0165。
#[test]
fn subjectless_and_non_membership_operands_are_rejected() {
    let checked = check("fun f(): Int = when { in listOf(1) -> 1; else -> 2 }\n");
    assert_eq!(checked.rows, [row("L0107", "in", None)]);
    for right in ["5", "\"abc\""] {
        let checked = check(&format!(
            "fun f(x: Int): Int = when (x) {{ in {right} -> 1; else -> 2 }}\n"
        ));
        assert_eq!(checked.rows, [row("L0165", right, None)]);
    }
}

/// `in` 条件不贡献覆盖；已穷尽后再写也不报 L0110。
#[test]
fn membership_neither_covers_the_domain_nor_becomes_redundant() {
    let enums = "enum class E { A, B }\n";
    for source in [
        "fun f(b: Boolean): Int = when (b) { in listOf(true) -> 1; false -> 2 }\n".to_owned(),
        format!("{enums}fun f(e: E): Int = when (e) {{ in listOf(E.A, E.B) -> 1; E.A -> 2 }}\n"),
    ] {
        let codes = check(&source).rows.into_iter().map(|row| row.0);
        assert_eq!(codes.collect::<Vec<_>>(), ["L0111"], "{source}");
    }
    let exhausted = "fun f(b: Boolean): Int =\n\
         when (b) { true -> 1; false -> 2; in listOf(true) -> 3 }\n";
    assert_eq!(check(exhausted).rows, []);
}

/// 每个临时容器恰好在自身条件的判定完成点析构一次；String 主体不在该点结束。
#[test]
fn temporary_containers_are_dropped_at_their_own_comparison() {
    for subject in ["x: Int", "x: String", "borrow x: String", "own x: String?"] {
        let ty = subject.rsplit(' ').next().unwrap();
        let checked = check(&format!(
            "fun mk(): List<{ty}> = listOf<{ty}>()\n\
             fun f({subject}): Int = when (x) {{ in mk() -> 1; !in mk(), in mk() -> 2; else -> 3 }}\n"
        ));
        assert_eq!(checked.rows, [], "{subject}");
        assert_eq!(checked.receivers.len(), 3);
        for &(control, entry, alternative, receiver) in &checked.receivers {
            let completed = UnitDropPoint::WhenComparisonCompleted {
                control,
                entry,
                alternative,
            };
            let at_point = checked
                .drops
                .iter()
                .filter(|(point, _)| *point == completed)
                .map(|(_, target)| *target)
                .collect::<Vec<_>>();
            assert_eq!(at_point, [UnitDropTarget::Temporary(receiver)], "{subject}");
            assert_eq!(
                checked
                    .drops
                    .iter()
                    .filter(|(_, target)| *target == UnitDropTarget::Temporary(receiver))
                    .count(),
                1
            );
        }
    }
}

/// SPEC-1389：端点类型与主体不同的 Range 报 L0107；可空 Range / Map 不自动解包，留给最终准入。
#[test]
fn range_and_map_operands_are_checked_against_the_subject() {
    for (subject, range) in [
        ("1.5", "1..3"),
        ("\"a\"", "1..3"),
        ("true", "1L..3L"),
        ("1", "1L..3L"),
    ] {
        for operator in ["in", "!in"] {
            let checked = check(&format!(
                "fun f(): Int = when ({subject}) {{ {operator} {range} -> 1; else -> 2 }}\n"
            ));
            assert_eq!(checked.rows, [row("L0107", operator, Some(subject))]);
        }
    }
    let checked = check("fun f(x: Int?): Int = when (x) { in 1..3 -> 1; else -> 2 }\n");
    assert_eq!(checked.rows, []);
    for right in ["IntRange?", "Map<Int, Int>?"] {
        let checked = check(&format!(
            "fun f(r: {right}): Int = when (1) {{ in r -> 1; else -> 2 }}\n"
        ));
        assert_eq!(checked.rows, [row("L0165", "r", None)], "{right}");
    }
}

/// 判定期间主体保持借用，`c` 不得移走或独占它；就地产生的视图没有可证明的接收位置。
#[test]
fn conflicting_uses_of_the_subject_are_rejected_while_it_is_borrowed() {
    let checked = check("fun f(own w: String): Int = when (w) { in listOf(w) -> 1; else -> 2 }\n");
    assert_eq!(checked.rows, [row("L0135", "w", Some("w"))]);
    let checked = check(
        "fun mk(inout w: String): List<String> = listOf(\"z\")\n\
         fun f(own s: String): Int { var w = s; return when (w) { in mk(&w) -> 1; else -> 2 } }\n",
    );
    assert_eq!(checked.rows[0].0, "L0135");
}
