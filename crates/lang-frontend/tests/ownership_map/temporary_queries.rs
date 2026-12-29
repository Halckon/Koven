//! SPEC-1563：查询的键、容器或 Map 是临时对象的字段时，父对象由查询登记析构。
use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{
        CompilationUnitOwnership, UnitDropPoint, UnitDropTarget, check_compilation_unit_ownership,
    },
    parser::{ParsedFile, parse_file},
    source::SourceMap,
    type_checking::{check_compilation_unit_types, standard_environments},
};

const HEAD: &str = "class C(val n: Int, val s: String, val xs: List<Int>, val m: Map<Int, Int>)
class B(val c: C)
fun mk(): C = C(1, \"s\", listOf(1), mapOf<Int, Int>())
fun mb(): B = B(mk())
";

fn check(text: &str, inspect: impl Fn(&SourceMap, &ParsedFile, &CompilationUnitOwnership)) {
    let mut sources = SourceMap::new();
    let source = sources.add_source("temporary-queries.ko", text).unwrap();
    let file = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
    assert!(file.diagnostics().is_empty(), "{:?}", file.diagnostics());
    let inputs = [SourceUnitInput::memory_document(source, &file)];
    let (environment, types) = standard_environments();
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
        .unwrap()
        .validate()
        .unwrap();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
    assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    let typed = typed.validate().unwrap();
    let owned =
        check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap();
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
    inspect(&sources, &file, &owned);
}

/// 顺序容器的 `in` 依赖标准库源码，由 native 用例覆盖。
/// 每个父对象恰有一条析构，且不早于查询读完操作数；提前退出时由跳转登记同一父对象。
#[test]
fn a_temporary_parent_is_dropped_once_by_the_query() {
    for (query, parent, at) in [
        ("mk().n in m", "mk()", "mk().n in m"),
        ("mk().s in t", "mk()", "mk().s in t"),
        ("mb().c.n !in m", "mb()", "mb().c.n !in m"),
        ("m[mk().n] == null", "mk()", "m[mk().n]"),
        ("mk().m[1] == null", "mk()", "mk().m[1]"),
        ("1 in mk().m", "mk()", "1 in mk().m"),
        ("mk().xs[0] == 1", "mk()", "mk().xs[0]"),
        ("mb().c.xs[0] == 1", "mb()", "mb().c.xs[0]"),
        ("m.contains(mk().n)", "mk()", "m.contains(mk().n)"),
    ] {
        let text = format!(
            "{HEAD}fun run(m: Map<Int, Int>, t: Map<String, Int>): Boolean {{ return {query} }}"
        );
        check(&text, |sources, file, owned| {
            let slice = |id| {
                let node = file.ast().expressions().get(id).unwrap();
                sources.slice(node.span()).unwrap()
            };
            let run = text.find("fun run").unwrap();
            let drops = owned
                .drops()
                .iter()
                .filter(|fact| fact.value_origin().start() > run)
                .filter_map(|fact| match (fact.point(), fact.target()) {
                    (
                        UnitDropPoint::CallReturn(at) | UnitDropPoint::AfterExpression(at),
                        UnitDropTarget::Temporary(target),
                    ) => Some((slice(target.expression()), slice(at.expression()))),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(drops, [(parent, at)], "{query}");
        });
    }
}

#[test]
fn leaving_the_query_early_drops_the_formed_parent() {
    for query in [
        "mk().n in (if (b) return true else mapOf<Int, Int>())",
        "(if (b) return true else 1) in m",
        "mk().xs[if (b) return true else 0] == 1",
        "mk().m[if (b) return true else 0] == null",
    ] {
        let text =
            format!("{HEAD}fun run(m: Map<Int, Int>, b: Boolean): Boolean {{ return {query} }}");
        check(&text, |_, _, owned| {
            let run = text.find("fun run").unwrap();
            let on_exit = owned
                .drops()
                .iter()
                .filter(|fact| {
                    fact.value_origin().start() > run
                        && matches!(fact.point(), UnitDropPoint::ControlTransfer(_))
                        && matches!(fact.target(), UnitDropTarget::Temporary(_))
                })
                .count();
            // 第二个查询的键先求值，提前退出时还没有临时对象。
            assert_eq!(on_exit, usize::from(query.contains("mk()")), "{query}");
        });
    }
}
