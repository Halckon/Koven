//! SPEC-1563：查询的键、容器或 Map 是临时对象的字段时，父对象由查询登记析构。
use super::mutable_unit::check_each;
use lang_frontend::ownership_checking::{UnitDropPoint, UnitDropTarget};

const HEAD: &str = "class C(val n: Int, val s: String, val xs: List<Int>, val m: Map<Int, Int>)
class B(val c: C)
fun mk(): C = C(1, \"s\", listOf(1), mapOf(1 to 2))
fun mb(): B = B(mk())
";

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
        ("1 in mk().xs", "mk()", "1 in mk().xs"),
        ("mk().xs[0] == 1", "mk()", "mk().xs[0]"),
        ("mb().c.xs[0] == 1", "mb()", "mb().c.xs[0]"),
        ("m.contains(mk().n)", "mk()", "m.contains(mk().n)"),
    ] {
        let text = format!(
            "{HEAD}fun run(m: Map<Int, Int>, t: Map<String, Int>): Boolean {{ return {query} }}"
        );
        check_each(&text, &[], |sources, file, _, owned| {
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
        "mk().n in (if (b) return true else m)",
        "(if (b) return true else 1) in m",
        "mk().xs[if (b) return true else 0] == 1",
        "mk().m[if (b) return true else 0] == null",
    ] {
        let text =
            format!("{HEAD}fun run(m: Map<Int, Int>, b: Boolean): Boolean {{ return {query} }}");
        check_each(&text, &[], |_, _, _, owned| {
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
