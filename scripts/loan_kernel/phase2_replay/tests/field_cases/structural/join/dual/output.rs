//! 比较整次入口执行的原字面量区间，重复执行同一打印点也要逐次保留。
use super::{dual_source, from_source, graph, ownership, spot};
use crate::field_input::structural::join::{output::main_literals, sink};
use std::path::Path;

const BOTH: &str = "if (flag) { both(right = first, left = second) } else { both(first, second) }";
const EARLY: &str =
    "if (flag) { take(first)\n        return } else {}\n    both(right = second, left = first)";

#[test]
fn construction_precedes_each_call_and_drops_follow_the_selected_exit() {
    for pattern in ["first, second", "second, first"] {
        for (body, first_call) in [(BOTH, "\"both\""), (EARLY, "\"take\"")] {
            let text = dual_source(pattern, body);
            let mut expected = [
                "\"b\"", "\"a\"", first_call, "\"A\"", "\"B\"", "\"b\"", "\"a\"", "\"both\"",
                "\"B\"", "\"A\"", "\"done\"",
            ];
            assert_eq!(
                main_literals(&text, Path::new("Main.ko"), "probe").unwrap(),
                expected.map(|literal| spot(&text, "", literal))
            );
            // 交换具名构造实参，只改变两次工厂求值顺序，字段和退出身份保持不变。
            let reordered = text.replace("second = b(), first = a()", "first = a(), second = b()");
            expected.swap(0, 1);
            expected.swap(5, 6);
            assert_eq!(
                main_literals(&reordered, Path::new("Main.ko"), "probe").unwrap(),
                expected.map(|literal| spot(&reordered, "", literal))
            );
        }
    }
}

#[test]
fn main_orders_repeated_calls_and_keeps_escaped_literals_at_their_original_sites() {
    let text = dual_source("first, second", BOTH)
        .replace("a()", "quiet()")
        .replace("b()", "loud()")
        .replace("    println(\"a\")\n", "")
        .replace(
            "println(\"b\")",
            "println(\"开 始\")\n    println(\"继续\")",
        )
        .replace("\"A\".clone()", r#""甲\n尾".clone()"#)
        .replace("\"B\".clone()", "\"乙 号\".clone()")
        .replace(
            "probe(true)\n    probe(false)",
            "probe(false)\n    println(\"开 始\")\n    probe(true)\n    probe(true)",
        );
    let before = spot(&text, "fun loud(): Resource {\n    println(", "\"开 始\"");
    let between = spot(&text, "probe(false)\n    println(", "\"开 始\"");
    let after = spot(&text, "", "\"继续\"");
    let a = spot(&text, "", r#""甲\n尾""#);
    let b = spot(&text, "", "\"乙 号\"");
    let both = spot(&text, "", "\"both\"");
    let mut expected = vec![before, after, both, b, a, between];
    for _ in 0..2 {
        expected.extend([before, after, both, a, b]);
    }
    expected.push(spot(&text, "", "\"done\""));
    assert_eq!(
        main_literals(&text, Path::new("Main.ko"), "probe").unwrap(),
        expected
    );
}

#[test]
fn only_calls_in_the_real_entry_emit_the_verified_branch() {
    let text = dual_source("first, second", BOTH)
        .replace("name", "label")
        .replace("\"A\".clone()", "\"A\"");
    let text = format!("package demo\nfun helper(): Result<Int,Int> = Ok(3)\n{text}");
    let path = Path::new("demo/Main.ko");
    assert!(
        main_literals(&text, path, "probe")
            .unwrap()
            .contains(&spot(&text, "", "\"A\""))
    );
    assert!(main_literals(&text, Path::new("other/Main.ko"), "probe").is_err());
    let text = text.replace("    probe(true)\n    probe(false)\n", "");
    assert_eq!(
        main_literals(&text, path, "probe").unwrap(),
        [spot(&text, "", "\"done\"")]
    );
}

#[test]
fn two_calls_to_one_factory_each_print_and_own_a_resource() {
    let text = dual_source("second, first", BOTH)
        .replace("second = b()", "second = a()")
        .replace("    probe(false)\n", "");
    let print = spot(&text, "", "\"a\"");
    let drop = spot(&text, "", "\"A\"");
    assert_eq!(
        main_literals(&text, Path::new("Main.ko"), "probe").unwrap(),
        [
            print,
            print,
            spot(&text, "", "\"both\""),
            drop,
            drop,
            spot(&text, "", "\"done\""),
        ]
    );
}

#[test]
fn valid_handoffs_do_not_justify_guessing_factory_drop_or_entry_output() {
    let text = dual_source("first, second", BOTH);
    for invalid in [
        text.replace("return Resource(\"A\".clone())", "return b()"),
        text.replace("\"B\".clone()", "\"B\".clone().clone()"),
        text.replace("\"B\".clone()", "\"value=${true}\""),
        text.replace("println(\"a\")", "if (true) { println(\"a\") }"),
        text.replace("println(this.name)", "println(\"constant\")"),
        text.replace(
            "println(this.name)",
            "println(this.name); println(this.name)",
        ),
        text.replace("probe(false)", "probe(!true)"),
        text.replace("probe(false)", "other(false)")
            .replace("fun main()", "fun other(flag: Boolean) {}\nfun main()"),
    ] {
        sink::exits(&invalid, "probe").unwrap();
        assert!(
            main_literals(&invalid, Path::new("Main.ko"), "probe").is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn even_an_uncalled_arm_must_pass_ownership_and_sink_checks() {
    let text = dual_source("first, second", EARLY).replace("    probe(false)\n", "");
    for invalid in [
        text.replace("right = second", "right = first"),
        text.replace("println(\"both\")", "println(left.name)"),
    ] {
        let projection = from_source(&invalid, "probe").unwrap();
        let checked = ownership::analyze(graph::validate(projection.graph).unwrap());
        assert_eq!(checked.is_err(), invalid.contains("right = first"));
        assert!(main_literals(&invalid, Path::new("Main.ko"), "probe").is_err());
    }
}
