//! 被返回局部的实例跨出工厂，其他局部按声明逆序关闭。
use super::{cleanup_input, host};
use koven_offline_kernel::{
    cleanup::trace::{self, Disposition},
    input::Op,
};
use std::path::Path;

const SRC: &str = include_str!("../../../differential_cases/cleanup-live-replacement.ko");
const BODY: &str =
    "consume(previous)\n    println(\"handoff finished\")\n    return Resource(\"handoff result\")";

fn factory(result: &str) -> String {
    SRC.replace(BODY,&format!("val first = Resource(\"first\")\n    val middle = Resource(\"middle\")\n    val last = Resource(\"last\")\n    println(\"after build\")\n    return {result}"))
}

#[test]
fn only_the_selected_local_survives_the_factory_exit() {
    for (returned, others) in [
        ("first", ["last", "middle"]),
        ("middle", ["last", "first"]),
        ("last", ["middle", "first"]),
    ] {
        let source = factory(returned).replace("afterHandoff(original)", "afterHandoff(sibling)");
        let sites = cleanup_input::replacement_main_output_literals(
            &source,
            Path::new("Main.ko"),
            "replaceIf",
        )
        .unwrap();
        let lines: Vec<_> = sites
            .iter()
            .map(|s| &source[s.start + 1..s.end - 1])
            .collect();
        let split = lines
            .iter()
            .position(|line| *line == "handoff during rhs")
            .unwrap();
        assert_eq!(
            lines[split + 1..],
            [
                "after build",
                others[0],
                others[1],
                "sibling",
                "handed off",
                "join",
                returned
            ]
        );
    }
}

#[test]
fn repeated_calls_with_identical_labels_release_the_right_initialization_sites() {
    let source = factory("middle")
        .replace(
            "original = fresh()",
            "original = afterHandoff(original)\n        original = afterHandoff(original)",
        )
        .replace("\"first\"", "\"同\"")
        .replace("\"middle\"", "\"同\"")
        .replace("\"last\"", "\"同\"");
    let input = cleanup_input::from_source(&source, "replaceIf").unwrap();
    let inits: Vec<_> = input.blocks[1]
        .statements
        .iter()
        .enumerate()
        .filter_map(|(i, s)| matches!(s.op, Op::Init(_)).then_some(i))
        .collect();
    assert_eq!(inits.len(), 6);
    let events = trace::replay(&input, &[0, 1, 3]).unwrap();
    let observed: Vec<_> = events
        .iter()
        .map(|e| {
            (
                e.disposition,
                e.instance.site.block,
                e.instance.site.init_index,
            )
        })
        .collect();
    use Disposition::{Return, StorageDead};
    assert_eq!(
        observed,
        [
            (StorageDead, 1, inits[2]),
            (StorageDead, 1, inits[0]),
            (StorageDead, 0, 0),
            (StorageDead, 1, inits[5]),
            (StorageDead, 1, inits[3]),
            (StorageDead, 1, inits[1]),
            (Return, 0, 1),
            (Return, 1, inits[4]),
        ]
    );
}

#[test]
fn scope_projection_requires_every_local_and_effect_to_be_understood() {
    for bad in [
        factory("middle").replace("val last =", "var last ="),
        factory("middle").replace("val first = Resource(\"first\")", "val first = fresh()"),
        factory("middle").replace("return middle", "return Resource(\"different\")"),
        factory("middle").replace("println(\"after build\")", "consume(first)"),
    ] {
        host::with_source(&bad, |_, _, _| Ok(())).unwrap();
        assert!(
            cleanup_input::replacement_main_output_literals(
                &bad,
                Path::new("Main.ko"),
                "replaceIf"
            )
            .is_err()
        );
    }
}

#[test]
fn exit_cleanup_uses_each_local_resource_type() {
    let src = factory("middle")
        .replace("Resource(\"first\")", "Extra(\"first\")")
        .replace("Resource(\"last\")", "Extra(\"last\")")
        + "\nclass Extra(val name: String) { deinit() { println(this.name) } }\n";
    let sites =
        cleanup_input::replacement_main_output_literals(&src, Path::new("Main.ko"), "replaceIf")
            .unwrap();
    let lines: Vec<_> = sites.iter().map(|s| &src[s.start + 1..s.end - 1]).collect();
    let split = lines
        .iter()
        .position(|line| *line == "handoff during rhs")
        .unwrap();
    assert_eq!(
        &lines[split + 1..],
        [
            "after build",
            "last",
            "first",
            "handed off",
            "join",
            "sibling",
            "middle"
        ]
    );
}
