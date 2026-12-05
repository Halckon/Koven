//! 根据 main 中实际选择的调用，把交付、被调方打印和构造实例的析构串成同一条路径。
use super::{CONDITIONAL, REINITIALIZED, cleanup_input::guarded_main_output_literals, host};
use koven_offline_kernel::input::Span;
use std::path::Path;

fn sites(source: &str) -> Result<Vec<Span>, String> {
    guarded_main_output_literals(source, Path::new("Main.ko"), "atJoin")
}

// 本测试的对照文本只含未转义的普通字符串，命令行见证保留源字面量供 kovenc 求值。
fn lines(source: &str) -> Vec<&str> {
    sites(source)
        .unwrap()
        .into_iter()
        .map(|s| &source[s.start + 1..s.end - 1])
        .collect()
}

#[test]
fn a_verified_sink_finishes_its_prints_and_drops_its_argument_before_join() {
    let plain = super::at_join(" else {}", "\n    return");
    let original = r#"val original = Resource("original")"#;
    let unrelated = r#"val unrelated = Resource("unrelated")"#;
    let reversed = plain.replace(
        &format!("{original}\n    {unrelated}"),
        &format!("{unrelated}\n    {original}"),
    );
    // 交换声明只改变保留路径上两个存活值的逆序析构，交付路径不变。
    for (source, retained_prints, drops) in [
        (plain, vec![], ["unrelated", "original"]),
        (reversed, vec![], ["original", "unrelated"]),
        (
            super::at_join(" else { println(\"retain arm\") }", "\n    return"),
            vec!["retain arm"],
            ["unrelated", "original"],
        ),
    ] {
        let mut expected = vec![
            "moved",
            "consume",
            "original",
            "join",
            "unrelated",
            "retained",
        ];
        expected.extend(retained_prints);
        expected.push("join");
        expected.extend(drops);
        assert_eq!(lines(&source), expected);
    }
}

#[test]
fn an_empty_sink_still_releases_the_handoff_and_reinitialization_changes_the_origin() {
    let source = REINITIALIZED.replace("    println(\"consume\")\n", "");
    assert_eq!(
        lines(&source),
        [
            "moved",
            "original",
            "join",
            "unrelated",
            "replacement",
            "retained",
            "join",
            "unrelated",
            "original",
        ]
    );
}

#[test]
fn repeated_calls_emit_the_selected_sink_and_each_exact_print_site() {
    let source = CONDITIONAL
        .replace(
            "println(\"consume\")",
            "println(\"同\")\n    println(\"同\")",
        )
        .replace(
            "consume(original)",
            "other(unrelated)\n        consume(original)",
        )
        .replace("atJoin(false)", "atJoin(true)")
        + "\nfun other(own item: Resource): Unit { println(\"other\") }\n";
    let positions: Vec<_> = source
        .match_indices("\"同\"")
        .map(|(start, text)| Span {
            start,
            end: start + text.len(),
        })
        .collect();
    let actual: Vec<_> = sites(&source)
        .unwrap()
        .into_iter()
        .filter(|p| positions.contains(p))
        .collect();
    assert_eq!(
        actual,
        [positions[0], positions[1], positions[0], positions[1]]
    );
    assert_eq!(
        lines(&source),
        [
            "moved",
            "other",
            "unrelated",
            "同",
            "同",
            "original",
            "join",
            "retained",
            "other",
            "unrelated",
            "同",
            "同",
            "original",
            "join"
        ]
    );
}

#[test]
fn an_own_signature_alone_cannot_prove_when_the_argument_is_dropped() {
    let source = CONDITIONAL.replace("println(\"consume\")", "forward(resource)")
        + "\nfun forward(own value: Resource): Unit {}\n";
    host::with_source(&source, |_, _, _| Ok(())).unwrap();
    assert!(sites(&source).is_err());
}

#[test]
fn caller_prints_resume_after_the_owned_argument_is_released() {
    let source = super::at_join(" else {}", "\n    return").replace(
        "        consume(original)",
        "        println(\"before\")\n        consume(original)\n        println(\"after\")",
    );
    assert_eq!(
        lines(&source),
        [
            "moved",
            "before",
            "consume",
            "original",
            "after",
            "join",
            "unrelated",
            "retained",
            "join",
            "unrelated",
            "original",
        ]
    );
}

#[test]
fn moving_between_slots_keeps_the_source_constructor_until_the_final_drop() {
    let source = REINITIALIZED.replace(
        "consume(original)\n        original = Resource(\"replacement\")",
        "original = unrelated\n        original = original",
    );
    assert_eq!(
        lines(&source),
        [
            "moved",
            "original",
            "join",
            "unrelated",
            "retained",
            "join",
            "unrelated",
            "original",
        ]
    );
}

#[test]
fn repeated_fresh_assignments_drop_only_the_instance_live_before_each_write() {
    let source = REINITIALIZED
        .replace("        original = Resource(\"replacement\")\n", "")
        .replace(
            "    println(\"join\")",
            r#"    println("before")
    original = Resource("first")
    println("between")
    original = Resource("last")
    println("join")"#,
        );
    assert_eq!(
        lines(&source),
        [
            "moved",
            "consume",
            "original",
            "before",
            "between",
            "first",
            "join",
            "unrelated",
            "last",
            "retained",
            "before",
            "original",
            "between",
            "first",
            "join",
            "unrelated",
            "last",
        ]
    );
}
