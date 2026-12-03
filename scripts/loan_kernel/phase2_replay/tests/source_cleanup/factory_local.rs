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
    let transfers: Vec<_> = arm
        .iter()
        .filter_map(|s| {
            let Op::ReplaceFrom { source: arg, to } = &s.op else {
                return None;
            };
            let operand = source.find("return original").unwrap() + "return ".len();
            assert_eq!(
                (arg.span.start, arg.span.end),
                (operand, operand + "original".len())
            );
            assert_eq!(*to, 0);
            Some(arg.local)
        })
        .collect();
    assert_eq!(transfers, [sites[0].1, sites[1].1]);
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
    let source = both_named().replace(
        "val original = Resource(\"handoff result\")",
        "val original = previous",
    );
    host::with_source(&source, |_, _, _| Ok(())).unwrap();
    assert_eq!(
        main_output(&source).unwrap_err(),
        "factory local requires direct construction"
    );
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
        source.replace("consume(previous)", "println(\"retained\")"),
        source.replace(
            "return original",
            "val other = Resource(\"other\"); return other",
        ),
        source.replace("println(\"after build\")", "unknown()")
            + "\nfun unknown(): Unit { println(\"effect\") }\n",
        source.replace("println(\"after build\")", "consume(original)"),
    ] {
        host::with_source(&bad, |_, _, _| Ok(())).unwrap();
        assert!(main_output(&bad).is_err());
    }
}
