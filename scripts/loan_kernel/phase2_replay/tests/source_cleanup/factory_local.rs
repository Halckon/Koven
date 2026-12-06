//! 工厂内局部的构造站点须随返回值移动到目标。
use super::{cleanup_input, host};
use koven_offline_kernel::{
    cleanup::trace::{Disposition, replay},
    input::Op,
};
use std::path::Path;

const FIXTURE: &str = include_str!("../../../differential_cases/cleanup-live-replacement.ko");
const GOLD: &str = include_str!("../../../differential_cases/cleanup-live-replacement.stdout");

fn both_named() -> String {
    FIXTURE
        .replace("return Resource(\"fresh result\")", "val original = Resource(\"fresh result\")\n    println(\"after build\")\n    return original")
        .replace("    consume(previous)", "    val original = Resource(\"handoff result\")\n    consume(previous)")
        .replace("return Resource(\"handoff result\")", "return original")
}

fn main_output(source: &str) -> Result<String, String> {
    let sites =
        cleanup_input::replacement_main_output_literals(source, Path::new("Main.ko"), "replaceIf")?;
    Ok(sites
        .into_iter()
        .map(|s| format!("{}\n", &source[s.start + 1..s.end - 1]))
        .collect())
}

#[test]
fn both_factories_deliver_their_named_instance_after_the_body_effects() {
    let source = both_named();
    assert_eq!(
        main_output(&source).unwrap(),
        GOLD.replace("evaluate fresh\n", "evaluate fresh\nafter build\n")
    );
    let sibling = source.replace(
        "original = afterHandoff(original)",
        "original = afterHandoff(sibling)",
    );
    assert_eq!(
        main_output(&sibling).unwrap(),
        GOLD.replace("evaluate fresh\n", "evaluate fresh\nafter build\n")
            .replace(
                "consume\nhanded off\nhandoff finished\njoin\nsibling\n",
                "consume\nsibling\nhandoff finished\nhanded off\njoin\n"
            )
    );
}

#[test]
fn two_local_constructions_remain_distinct_even_at_the_same_source_span() {
    let source = both_named().replace(
        "original = fresh()",
        "original = fresh()\n        original = fresh()",
    );
    let input = cleanup_input::from_source(&source, "replaceIf").unwrap();
    let arm = &input.blocks[1].statements;
    let sites: Vec<_> = arm
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            let Op::Init(slot) = s.op else { return None };
            assert_eq!(
                &source[s.span.start..s.span.end],
                "Resource(\"fresh result\")"
            );
            assert!(input.locals[slot].scoped);
            Some((i, slot))
        })
        .collect();
    assert_eq!(sites.len(), 2);
    let returns: Vec<_> = arm
        .iter()
        .filter_map(|s| {
            let Op::BindOwn { from, to } = s.op else {
                return None;
            };
            let operand = source.find("return original").unwrap() + "return ".len();
            assert_eq!(
                (s.span.start, s.span.end),
                (operand, operand + "original".len())
            );
            Some((from, to))
        })
        .collect();
    let assignments: Vec<_> = source
        .match_indices("original = fresh()")
        .map(|(start, _)| start)
        .collect();
    let commits: Vec<_> = arm
        .iter()
        .filter_map(|s| {
            let Op::ReplaceFrom { source: arg, to } = &s.op else {
                return None;
            };
            assert_eq!(&source[s.span.start..s.span.end], "original = fresh()");
            assert_eq!(&source[arg.span.start..arg.span.end], "fresh()");
            assert_eq!(*to, 0);
            Some((s.span.start, arg.local))
        })
        .collect();
    assert_eq!(returns.len(), 2);
    assert_ne!(returns[0].1, returns[1].1);
    assert_eq!(commits.len(), 2);
    for i in 0..2 {
        assert_eq!(returns[i].0, sites[i].1);
        assert_ne!(returns[i].0, returns[i].1);
        assert_eq!(commits[i], (assignments[i], returns[i].1));
    }
    let released: Vec<_> = replay(&input, &[0, 1, 3])
        .unwrap()
        .into_iter()
        .map(|e| {
            (
                e.disposition,
                e.instance.site.block,
                e.instance.site.init_index,
            )
        })
        .collect();
    assert_eq!(
        released,
        [
            (Disposition::Overwrite, 0, 0),
            (Disposition::Overwrite, 1, sites[0].0),
            (Disposition::Return, 0, 1),
            (Disposition::Return, 1, sites[1].0)
        ]
    );
}

#[test]
fn moving_the_formal_cannot_create_a_fresh_result_site() {
    let source = both_named()
        .replace(
            "val original = Resource(\"handoff result\")",
            "val original = previous",
        )
        .replace("    consume(previous)\n", "")
        .replace(
            "original = fresh()",
            "original = afterHandoff(original)\n        original = afterHandoff(original)",
        );
    let graph = cleanup_input::from_source(&source, "replaceIf").unwrap();
    // 两次调用重新打开相同的局部槽。两条路径在出口交付相同的原始实例。
    let taken = replay(&graph, &[0, 1, 3]).unwrap();
    let skipped = replay(&graph, &[0, 2, 3]).unwrap();
    assert_eq!(taken, skipped);
}

#[test]
fn a_named_result_requires_the_proven_owning_local_and_its_complete_body() {
    let source = both_named();
    for bad in [
        source.replace(
            "val original = Resource(\"fresh result\")",
            "var original = Resource(\"fresh result\")",
        ),
        source.replace("return original", "return Resource(\"different\")"),
        source.replace("consume(previous)", "consume(original)"),
        source.replace(
            "return original",
            "val other = Resource(\"other\"); return fresh()",
        ),
        source.replace("println(\"after build\")", "unknown()")
            + "\nfun unknown(): Unit { println(\"effect\") }\n",
        source.replace("println(\"after build\")", "consume(original)"),
    ] {
        host::with_source(&bad, |_, _, _| Ok(())).unwrap();
        assert!(main_output(&bad).is_err());
    }
}

#[test]
fn an_unconsumed_parameter_drops_before_the_callers_previous_value() {
    let base = both_named().replace("    consume(previous)\n", "");
    for (argument, root) in [("original", 0), ("sibling", 1)] {
        let src = base.replace(
            "original = fresh()",
            &format!("original = afterHandoff({argument})"),
        );
        let input = cleanup_input::from_source(&src, "replaceIf").unwrap();
        let events = replay(&input, &[0, 1, 3]).unwrap();
        let arm = &input.blocks[1].statements;
        let formal = arm
            .iter()
            .find_map(|s| match s.op {
                Op::BindOwn { from, to } if from == root => Some(to),
                _ => None,
            })
            .unwrap();
        let init = arm
            .iter()
            .position(|s| matches!(s.op, Op::Init(_)))
            .unwrap();
        assert_eq!(
            (
                events[0].disposition,
                events[0].owner,
                events[0].instance.site.block,
                events[0].instance.site.init_index
            ),
            (Disposition::StorageDead, formal, 0, root)
        );
        let expected = if root == 1 {
            (Disposition::Overwrite, 0)
        } else {
            (Disposition::Return, 1)
        };
        assert_eq!((events[1].disposition, events[1].owner), expected);
        assert_eq!(
            (
                events[1].instance.site.block,
                events[1].instance.site.init_index
            ),
            (0, expected.1)
        );
        assert_eq!(events.len(), 3);
        assert_eq!(
            (
                events[2].disposition,
                events[2].owner,
                events[2].instance.site.block,
                events[2].instance.site.init_index
            ),
            (Disposition::Return, 0, 1, init)
        );
    }
    let observed =
        main_output(&base.replace("afterHandoff(original)", "afterHandoff(sibling)")).unwrap();
    assert_eq!(
        observed,
        GOLD.replace("evaluate fresh\n", "evaluate fresh\nafter build\n")
            .replace(
                "consume\nhanded off\nhandoff finished\njoin\nsibling\n",
                "handoff finished\nsibling\nhanded off\njoin\n"
            )
    );
}

#[test]
fn a_failed_argument_binding_keeps_its_caller_span_when_the_result_is_named() {
    use koven_offline_kernel::{Failure, cleanup::trace, input::Span, ownership};
    let source = both_named().replace("    consume(previous)\n", "").replace(
        "original = fresh()",
        "consume(sibling)\n        original = afterHandoff(sibling)",
    );
    let start = source.find("afterHandoff(sibling)").unwrap() + "afterHandoff(".len();
    let input = cleanup_input::from_source(&source, "replaceIf").unwrap();
    let err = Failure::Reject {
        code: "MOVE_UNAVAILABLE",
        local: 1,
        span: Span {
            start,
            end: start + "sibling".len(),
        },
        conflict: None,
    };
    assert_eq!(trace::all_returns(&input).unwrap_err(), err);
    assert_eq!(ownership::check_flow(input).unwrap_err(), err);
}
