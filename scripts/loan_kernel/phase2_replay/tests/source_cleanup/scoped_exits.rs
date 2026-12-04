//! 用构造声明的源码区间识别实例，用实际退出点区分提前返回和逐层离域。
use crate::cleanup_input::scoped_from_source;
use koven_offline_kernel::{
    cleanup::{
        OwnerResources, dag_flags,
        trace::{self, Disposition},
    },
    input::{Edge, Op, Span},
};
use std::collections::BTreeMap;

const SOURCE: &str = include_str!("../../../differential_cases/nested-lexical-exits.ko");
const STDOUT: &str = include_str!("../../../differential_cases/nested-lexical-exits.stdout");

/// 返回值按源码 Boolean 分支区分，而不依赖内核编号或事件个数猜测路径。
fn owners(source: &str) -> BTreeMap<bool, Vec<&str>> {
    let input = scoped_from_source(source, "observe").unwrap();
    let mut plan = dag_flags(&input).unwrap();
    assert!(plan.overwrites.is_empty());
    assert!(plan.flags.is_empty());
    assert!(plan.writes.is_empty());
    let traces = trace::all_returns(&input).unwrap();
    assert_eq!(traces.len(), 2);
    let end = |suffix: &str| {
        let end = source.find(suffix).unwrap() + 1;
        Span { start: end, end }
    };
    let inner = end("}\n        val tail");
    let outer = end("}\n    println(\"after-outer\")");
    let normal = end("}\n\nfun main");
    let start = source.find("return").unwrap();
    let early_return = Span {
        start,
        end: start + "return".len(),
    };
    let mut paths = BTreeMap::new();
    for (path, events) in traces {
        let early = path
            .windows(2)
            .find_map(|pair| match input.blocks[pair[0]].edge {
                Edge::Branch(yes, _) => Some(yes == pair[1]),
                _ => None,
            })
            .unwrap();
        let exit = &input.blocks[*path.last().unwrap()];
        assert!(matches!(exit.edge, Edge::Return));
        assert_eq!(exit.span, if early { early_return } else { normal });
        let mut ids = Vec::new();
        for event in events {
            let site = event.instance.site;
            let init = &input.blocks[site.block].statements[site.init_index];
            assert!(matches!(init.op, Op::Init(owner) if owner == event.owner));
            let declaration = &source[init.span.start..init.span.end];
            let (_, id) = declaration.split_once("Resource(\"").unwrap();
            let id = id.strip_suffix("\")").unwrap();
            let block_id = path[event.step];
            let block = &input.blocks[block_id];
            let expected = OwnerResources {
                owner: event.owner,
                always_owned: true,
                origins: [site].into(),
            };
            if id == "root" {
                assert_eq!(event.disposition, Disposition::Return);
                assert_eq!(event.step, path.len() - 1);
                assert_eq!(event.statement, exit.statements.len());
                assert_eq!(plan.returns.remove(&block_id).unwrap(), [expected]);
            } else {
                assert_eq!(event.disposition, Disposition::StorageDead);
                // 提前返回的多个关闭动作共用 return 区间，仍须按各自的语句位置保存。
                assert_eq!(
                    plan.storage_ends.remove(&(block_id, event.statement)),
                    Some(expected)
                );
                let dead = &block.statements[event.statement];
                assert!(matches!(dead.op, Op::StorageDead(owner) if owner == event.owner));
                let boundary = match (early, id) {
                    (true, _) => early_return,
                    (false, "c" | "d") => inner,
                    (false, "a" | "b" | "tail") => outer,
                    _ => panic!("unexpected resource {id}"),
                };
                assert_eq!(dead.span, boundary, "{id}");
            }
            ids.push(id);
        }
        assert!(paths.insert(early, ids).is_none());
    }
    assert!(plan.storage_ends.is_empty());
    assert!(plan.returns.is_empty());
    paths
}

#[test]
fn native_owner_order_agrees_on_both_source_exits() {
    let (normal, early) = STDOUT.split_once("early\n").unwrap();
    let normal: Vec<_> = normal
        .lines()
        .filter(|line| !matches!(*line, "fallthrough" | "after-inner" | "after-outer"))
        .collect();
    let early = early.lines().collect();
    assert_eq!(
        owners(SOURCE),
        BTreeMap::from([(false, normal), (true, early)])
    );
}

#[test]
fn swapping_each_pair_of_declarations_changes_its_own_scope_on_both_paths() {
    for swap_outer in [false, true] {
        for swap_inner in [false, true] {
            let mut source = SOURCE.to_string();
            if swap_outer {
                source = source.replace(
                    "val a = Resource(\"a\")\n        val b = Resource(\"b\")",
                    "val b = Resource(\"b\")\n        val a = Resource(\"a\")",
                );
            }
            if swap_inner {
                source = source.replace(
                    "val c = Resource(\"c\")\n            val d = Resource(\"d\")",
                    "val d = Resource(\"d\")\n            val c = Resource(\"c\")",
                );
            }
            let [i, j] = if swap_inner { ["c", "d"] } else { ["d", "c"] };
            let [k, l] = if swap_outer { ["a", "b"] } else { ["b", "a"] };
            assert_eq!(
                owners(&source),
                BTreeMap::from([
                    (false, vec![i, j, "tail", k, l, "root"]),
                    (true, vec![i, j, k, l, "root"]),
                ]),
                "swap_outer={swap_outer}, swap_inner={swap_inner}"
            );
        }
    }
}

#[test]
fn an_inner_declaration_shadowing_an_outer_owner_keeps_both_instances() {
    let source = SOURCE.replace("val d =", "val a =");
    assert_ne!(source, SOURCE);
    assert_eq!(owners(&source), owners(SOURCE));
}

#[test]
fn an_owner_declared_in_the_returning_arm_is_cleaned_only_on_that_path() {
    let source = SOURCE.replace(
        "                return",
        "                val arm = Resource(\"arm\")\n                return",
    );
    assert_eq!(
        owners(&source),
        BTreeMap::from([
            (false, vec!["d", "c", "tail", "b", "a", "root"]),
            (true, vec!["arm", "d", "c", "b", "a", "root"]),
        ])
    );
}

#[test]
fn a_fallthrough_arm_and_an_unmodeled_call_are_rejected_after_phase_two() {
    let fallthrough = SOURCE.replace(
        "                return",
        "                println(\"continued\")",
    );
    let call = SOURCE.replace(
        "                return",
        "                emit(\"effect\")\n                return",
    ) + "\nfun emit(borrow text: String): Unit { println(text) }\n";
    for (source, expected) in [
        (fallthrough, "the selected if arm must return"),
        (call, "expected the compiler-bound String println"),
    ] {
        crate::host::with_source(&source, |_, _, _| Ok(())).unwrap();
        assert_eq!(
            scoped_from_source(&source, "observe").unwrap_err(),
            expected
        );
    }
}
