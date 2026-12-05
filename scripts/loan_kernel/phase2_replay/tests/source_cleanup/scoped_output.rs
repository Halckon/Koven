//! 比对显式打印和析构打印交错后的完整次序。
use crate::cleanup_input::scoped_output_literals;
use koven_offline_kernel::input::Span;
use std::collections::BTreeMap;

const SOURCE: &str = include_str!("../../../differential_cases/nested-lexical-exits.ko");
const STDOUT: &str = include_str!("../../../differential_cases/nested-lexical-exits.stdout");

/// fixture 的 main 先调用 false 再调用 true，所有字面量均为无转义文本。
fn stdout(source: &str) -> String {
    let paths = scoped_output_literals(source, "observe").unwrap();
    let mut stdout = String::new();
    for early in [false, true] {
        for span in &paths[&early] {
            let literal = &source[span.start..span.end];
            stdout.push_str(
                literal
                    .strip_prefix('"')
                    .unwrap()
                    .strip_suffix('"')
                    .unwrap(),
            );
            stdout.push('\n');
        }
    }
    stdout
}

#[test]
fn complete_output_matches_native_and_moves_with_the_fallthrough_print() {
    assert_eq!(stdout(SOURCE), STDOUT);
    let moved = SOURCE.replace(
        "            println(\"fallthrough\")\n        }",
        "        }\n        println(\"fallthrough\")",
    );
    assert_ne!(moved, SOURCE);
    // c、d 仍按 d 再 c 析构，只有 fallthrough 跨过了这两行。
    let expected = STDOUT.replace("fallthrough\nd\nc\n", "d\nc\nfallthrough\n");
    assert_ne!(expected, STDOUT);
    assert_eq!(stdout(&moved), expected);
}

#[test]
fn identical_literals_at_one_statement_boundary_retain_distinct_source_spans() {
    let source = r#"class Resource(val id: String) {
    deinit() { println(this.id) }
}
fun observe(early: Boolean): Unit {
    val root = Resource("同\n")
    println("同\n")
    if (early) {
        println("同\n")
        return
    }
    println("同\n")
    println("同\n")
}
"#;
    let spans: Vec<_> = source
        .match_indices(r#""同\n""#)
        .map(|(start, literal)| Span {
            start,
            end: start + literal.len(),
        })
        .collect();
    let [root, shared, early, first, second] = spans[..] else {
        panic!("expected five source occurrences")
    };
    assert_eq!(
        scoped_output_literals(source, "observe").unwrap(),
        BTreeMap::from([
            (false, vec![shared, first, second, root]),
            (true, vec![shared, early, root]),
        ])
    );
}

#[test]
fn a_silent_return_and_a_print_only_return_keep_both_paths() {
    let source = r#"fun observe(early: Boolean): Unit {
    if (early) return
    println("late")
}
"#;
    let start = source.find("\"late\"").unwrap();
    let late = Span {
        start,
        end: start + "\"late\"".len(),
    };
    assert_eq!(
        scoped_output_literals(source, "observe").unwrap(),
        BTreeMap::from([(false, vec![late]), (true, vec![])])
    );
}

const TRANSFERS: &str = r#"class Resource(val id: String) {
    deinit() { println(this.id) }
}
fun observe(early: Boolean): Unit {
    val source = Resource("相同")
    val relay: Resource = source
    val destination = Resource("相同")
    block {
        val neighbor = Resource("neighbor")
        var destination: Resource = relay
        if (early) {
            val arm = Resource("arm")
            val finalOwner = destination
            println("early")
            return
        }
        println("normal")
    }
    println("after")
}
"#;

#[test]
fn transfers_keep_the_original_literal_and_drop_at_the_last_owners_position() {
    let literals: Vec<_> = TRANSFERS
        .match_indices('"')
        .map(|(offset, _)| offset)
        .collect::<Vec<_>>()
        .chunks_exact(2)
        .map(|pair| Span {
            start: pair[0],
            end: pair[1] + 1,
        })
        .collect();
    let [original, survivor, neighbor, arm, early, normal, after] = literals[..] else {
        panic!("expected seven source literals")
    };
    assert_eq!(
        scoped_output_literals(TRANSFERS, "observe").unwrap(),
        BTreeMap::from([
            (false, vec![normal, original, neighbor, after, survivor]),
            (true, vec![early, original, arm, neighbor, survivor]),
        ])
    );
}

#[test]
fn moving_twice_reports_the_second_source_name_to_the_ownership_kernel() {
    use koven_offline_kernel::{Failure, cleanup::trace};
    let source = TRANSFERS.replace("val finalOwner = destination", "val finalOwner = source");
    let start = source.rfind("= source").unwrap() + "= ".len();
    let input = crate::cleanup_input::scoped_from_source(&source, "observe").unwrap();
    assert_eq!(
        trace::all_returns(&input).unwrap_err(),
        Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 0,
            span: Span {
                start,
                end: start + "source".len()
            },
            conflict: None,
        }
    );
}

#[test]
fn scoped_transfers_require_an_owning_declaration_and_a_direct_local_name() {
    for replacement in [
        "borrow val relay = source",
        "val relay = (source)",
        "val relay = early",
        "val relay = source.id",
        "var relay = Resource(\"other\")\n    relay = source",
    ] {
        // 保持后续路径与实验无关，确保失败只来自被替换的声明。
        let source = TRANSFERS
            .replace("val relay: Resource = source", replacement)
            .replace(
                "var destination: Resource = relay",
                "var destination = Resource(\"other\")",
            );
        crate::host::with_source(&source, |_, _, _| Ok(())).unwrap();
        assert!(
            crate::cleanup_input::scoped_from_source(&source, "observe").is_err(),
            "{replacement}"
        );
    }
    let escaped = TRANSFERS.replace("println(\"after\")", "val escaped = neighbor");
    assert!(crate::cleanup_input::scoped_from_source(&escaped, "observe").is_err());
}

#[test]
fn the_root_only_join_adapter_keeps_its_constructor_only_declarations() {
    let source = super::CONDITIONAL.replace(
        "val unrelated = Resource(\"unrelated\")",
        "val unrelated = Resource(\"unrelated\")\n    val alias = unrelated",
    );
    crate::host::with_source(&source, |_, _, _| Ok(())).unwrap();
    assert!(crate::cleanup_input::from_source(&source, "atJoin").is_err());
}

const HANDOFF: &str = r#"class Resource(val id: String) {
    deinit() { println(this.id) }
}
fun consume(own item: Resource): Unit {
    println("take")
    println("done")
}
fun observe(early: Boolean): Unit {
    val item = Resource("root")
    block {
        val fresh = Resource("inner")
        val item = fresh
        if (early) {
            consume(item)
            println("early")
            return
        }
        println("normal")
    }
    consume(item)
    println("after")
}
"#;

#[test]
fn scoped_calls_drop_the_selected_instance_after_the_callee_prints() {
    // 正常离域先释放同名内层槽。提前返回则在调用中释放它，根槽留到返回。
    assert_eq!(
        stdout(HANDOFF),
        "normal\ninner\ntake\ndone\nroot\nafter\ntake\ndone\ninner\nearly\nroot\n"
    );
}

#[test]
fn a_second_handoff_in_the_return_arm_reports_its_argument() {
    use koven_offline_kernel::{Failure, cleanup::trace};
    let text = HANDOFF.replace("println(\"early\")", "consume(item)");
    let mut arguments = text.match_indices("consume(item)").map(|(offset, _)| {
        let start = offset + "consume(".len();
        Span {
            start,
            end: start + "item".len(),
        }
    });
    let first = arguments.next().unwrap();
    let second = arguments.next().unwrap();
    let input = crate::cleanup_input::scoped_from_source(&text, "observe").unwrap();
    let Failure::Reject { code, span, .. } = trace::all_returns(&input).unwrap_err() else {
        panic!("expected a move diagnostic");
    };
    assert_eq!(code, "MOVE_UNAVAILABLE");
    assert_eq!(span, second);
    assert_eq!(
        koven_offline_kernel::ownership::unique_prior_move(&input),
        Ok(Some(first))
    );
}

#[test]
fn scoped_calls_require_ownership_and_a_verified_body() {
    for (text, expected) in [
        (
            HANDOFF.replace("own item", "borrow item"),
            "requires a direct whole-root Own argument",
        ),
        (
            HANDOFF.replace("println(\"done\")", "println(item.id)"),
            "expected a plain string literal",
        ),
    ] {
        crate::host::with_source(&text, |_, _, _| Ok(())).unwrap();
        assert_eq!(
            crate::cleanup_input::scoped_from_source(&text, "observe").unwrap_err(),
            expected
        );
    }
}
