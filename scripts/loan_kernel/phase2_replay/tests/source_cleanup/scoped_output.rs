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
