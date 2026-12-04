//! 工厂正常返回新的实例，覆盖时仍需析构目标此前持有的实例。
use super::{cleanup_input, host};
use std::path::Path;

const SOURCE: &str = include_str!("../../../differential_cases/cleanup-live-replacement.ko");
const STDOUT: &str = include_str!("../../../differential_cases/cleanup-live-replacement.stdout");

fn guarded_source() -> String {
    SOURCE.replace(
        "    println(\"handoff during rhs\")\n    replaceByHandoff()\n",
        "",
    )
}

fn output(source: &str) -> Result<String, String> {
    let sites =
        cleanup_input::guarded_main_output_literals(source, Path::new("Main.ko"), "replaceIf")?;
    let mut output = String::new();
    for span in sites {
        // 这里的测试输入使用未转义的普通字符串。
        output.push_str(&source[span.start + 1..span.end - 1]);
        output.push('\n');
    }
    Ok(output)
}

#[test]
fn factory_refills_the_moved_slot_without_relabeling_the_transferred_instance() {
    let source = guarded_source()
        .replace("val sibling =", "var sibling =")
        .replace(
            "original = fresh()",
            "original = sibling\n        sibling = fresh()",
        );
    assert_eq!(
        output(&source).unwrap(),
        "overwrite\nold\nevaluate fresh\njoin\nfresh result\nsibling\nretain\njoin\nsibling\nold\n"
    );
}

#[test]
fn construction_finishes_before_the_overwritten_instance_is_dropped() {
    let source = guarded_source();
    let expected = STDOUT.split_once("handoff during rhs\n").unwrap().0;
    assert_eq!(output(&source).unwrap(), expected);
    // 完整入口还执行无条件的移交，不能直接取两条布尔路径作为全部输出。
    assert!(output(SOURCE).is_err());
}

#[test]
fn each_of_two_factories_contributes_its_own_prints_and_returned_instance() {
    let source = guarded_source()
        .replace("    println(\"evaluate fresh\")\n", "")
        .replace(
            "original = fresh()",
            "original = fresh()\n        original = next()",
        )
        + "\nfun next(): Resource { println(\"next\"); println(\"next\"); return Resource(\"second\") }\n";
    assert_eq!(
        output(&source).unwrap(),
        "overwrite\nold\nnext\nnext\nfresh result\njoin\nsibling\nsecond\nretain\njoin\nsibling\nold\n"
    );
}

#[test]
fn well_typed_factories_with_unmodeled_effects_do_not_gain_replacement_evidence() {
    let source = guarded_source();
    for candidate in [
        source.replace("println(\"evaluate fresh\")", "sideEffect()")
            + "\nfun sideEffect(): Unit {}\n",
        source.replace(
            "return Resource(\"fresh result\")",
            "val saved = Resource(\"fresh result\")\n    return saved",
        ),
        source.replace("original = fresh()", "original = afterHandoff(original)"),
    ] {
        host::with_source(&candidate, |_, _, _| Ok(())).unwrap();
        assert!(output(&candidate).is_err());
    }
}

#[test]
fn repeated_calls_keep_both_print_sites_and_replace_distinct_instances() {
    use koven_offline_kernel::cleanup::trace::{Disposition, replay};
    let source = guarded_source()
        .replace(
            "original = fresh()",
            "original = fresh()\n        original = fresh()",
        )
        .replace(
            "println(\"evaluate fresh\")",
            "println(\"同\")\n    println(\"同\")",
        );
    let sites =
        cleanup_input::guarded_main_output_literals(&source, Path::new("Main.ko"), "replaceIf")
            .unwrap();
    let offsets: Vec<_> = source
        .match_indices("\"同\"")
        .map(|(offset, _)| offset)
        .collect();
    let printed: Vec<_> = sites
        .into_iter()
        .filter(|s| &source[s.start..s.end] == "\"同\"")
        .map(|s| s.start)
        .collect();
    assert_eq!(printed, [offsets[0], offsets[1], offsets[0], offsets[1]]);

    let input = cleanup_input::from_source(&source, "replaceIf").unwrap();
    let events = replay(&input, &[0, 1, 3]).unwrap();
    let released: Vec<_> = events
        .iter()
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
            (Disposition::Overwrite, 1, 0),
            (Disposition::Return, 0, 1),
            (Disposition::Return, 1, 1)
        ]
    );
}
