//! 对齐 #519 原件与 #593 可原生执行的显式出口，检查两条路径的持有者。
use super::{CONDITIONAL, action, cleanup, cleanup_input, graph, host, ownership};

fn at_join(arm: &str, tail: &str) -> String {
    CONDITIONAL.replace(
        "}\n    println(\"join\")",
        &format!("}}{arm}\n    println(\"join\"){tail}"),
    )
}

#[test]
fn the_retained_arm_and_common_exit_keep_their_source_sites_and_cleanup_order() {
    for arm in ["", " else {}", " else { println(\"retain arm\") }"] {
        for tail in ["", "\n    return"] {
            let source = format!("// 另一处 else return 🙂\n{}", at_join(arm, tail));
            let input = cleanup_input::from_source(&source, "atJoin").unwrap();
            let arm_span = input.blocks[2].span;
            if arm.is_empty() {
                let end = source.find("}\n    println(\"join\")").unwrap() + 1;
                assert_eq!((arm_span.start, arm_span.end), (end, end));
            } else {
                assert_eq!(
                    &source[arm_span.start..arm_span.end],
                    arm.trim_start_matches(" else ")
                );
            }
            let exit = input.blocks[3].span;
            assert_eq!(&source[exit.start..exit.end], tail.trim());
            if tail.is_empty() {
                let end = source.find("}\n\nfun main").unwrap() + 1;
                assert_eq!((exit.start, exit.end), (end, end));
            } else {
                assert_eq!(exit.start, source.rfind("    return").unwrap() + 4);
            }
            let checked = ownership::analyze(graph::validate(input).unwrap()).unwrap();
            let plan = cleanup::return_flags(&checked).unwrap();
            assert_eq!(plan.flags.into_iter().collect::<Vec<_>>(), [0]);
            let initialized = &plan.writes[&0];
            let consumed = &plan.writes[&1];
            assert!(matches!(&initialized[..], [w] if w.owner == 0 && w.owned));
            assert!(matches!(&consumed[..], [w] if w.owner == 0 && !w.owned));
            assert_eq!(
                cleanup::plan_path(&checked, &[0, 1, 3]).unwrap(),
                [action(1, 0, 1)]
            );
            assert_eq!(
                cleanup::plan_path(&checked, &[0, 2, 3]).unwrap(),
                [action(1, 0, 1), action(0, 0, 0)]
            );
        }
    }
}

#[test]
fn a_retained_owner_requires_an_effect_checked_else_and_a_genuine_common_exit() {
    let helper = "\nfun marker(): Unit { println(\"extra\") }\n";
    for source in [
        at_join(" else { marker() }", "\n    return") + helper,
        at_join(" else { consume(unrelated) }", "\n    return"),
        at_join(" else { println(\"retain ${flag}\") }", "\n    return"),
        at_join(
            " else { println(\"first\")\n        println(\"second\") }",
            "\n    return",
        ),
        at_join(" else { return }", "\n    return"),
        at_join(" else {}", "\n    return\n    println(\"unreachable\")"),
    ] {
        host::with_source(&source, |_, _, _| Ok(())).unwrap();
        assert!(cleanup_input::from_source(&source, "atJoin").is_err());
    }
}
