//! 验证真实入口的调用顺序、原始字节位置及支持边界。
use crate::{cleanup_input::scoped_main_output_literals, host};
use koven_offline_kernel::input::Span;

const SOURCE: &str = include_str!("../../../differential_cases/nested-lexical-exits.ko");
const STDOUT: &str = include_str!("../../../differential_cases/nested-lexical-exits.stdout");
const SILENT_TARGET: &str = "fun visit(early: Boolean): Unit { if (early) return }";

#[test]
fn original_entry_recovers_every_line_of_the_native_witness() {
    let mut stdout = String::new();
    for span in scoped_main_output_literals(SOURCE, "observe").unwrap() {
        let raw = &SOURCE[span.start..span.end];
        stdout.push_str(raw.strip_prefix('"').unwrap().strip_suffix('"').unwrap());
        stdout.push('\n');
    }
    assert_eq!(stdout, STDOUT);
}

#[test]
fn main_interleaves_its_own_print_sites_with_reordered_and_repeated_calls() {
    let source = r#"fun visit(early: Boolean): Unit {
    if (early) { println("同"); return }
    println("同")
}
fun main(): Unit {
    println("同")
    visit(true)
    visit(true)
    println("同")
    visit(false)
    println("同")
}
"#;
    // 相同字面量的原始字节位置区分入口打印、两个分支及重复执行的同一位置。
    let sites: Vec<_> = source
        .match_indices("\"同\"")
        .map(|(start, text)| Span {
            start,
            end: start + text.len(),
        })
        .collect();
    let [early, late, before, between, after] = sites[..] else {
        panic!("expected five print sites");
    };
    assert_eq!(
        scoped_main_output_literals(source, "visit").unwrap(),
        [before, early, early, between, late, after]
    );
}

#[test]
fn empty_and_print_only_entries_do_not_implicitly_invoke_the_target() {
    let target = "fun visit(early: Boolean): Unit { if (early) return; println(\"target\") }";
    let empty = format!("{target}\nfun main() {{}}");
    assert!(
        scoped_main_output_literals(&empty, "visit")
            .unwrap()
            .is_empty()
    );

    let printed = format!(
        "{target}\nclass Noise {{ fun main() {{ println(\"成员\") }} }}\nprivate fun main() {{ println(\"入口\") }}"
    );
    let start = printed.find("\"入口\"").unwrap();
    assert_eq!(
        scoped_main_output_literals(&printed, "visit").unwrap(),
        [Span {
            start,
            end: start + "\"入口\"".len(),
        }]
    );
}

#[test]
fn conventional_main_ignores_a_boolean_overload() {
    let source = format!(
        "{SILENT_TARGET}\nfun main(x: Boolean) {{ println(\"overload\") }}\nprivate fun main() {{ println(\"entry\") }}"
    );
    let spans = scoped_main_output_literals(&source, "visit").unwrap();
    assert_eq!(spans.len(), 1);
    assert_eq!(&source[spans[0].start..spans[0].end], "\"entry\"");
}

#[test]
fn non_entry_return_type_does_not_compete_with_zero_argument_main() {
    for (declaration, value_type, value) in [
        ("", "Int", "10"),
        (
            "class Possible<T, E>(val text: E)",
            "Possible<Unit, String>",
            "Possible<Unit, String>(\"x\")",
        ),
    ] {
        let source = format!(
            "{SILENT_TARGET}\n{declaration}\nfun main() {{ println(\"chosen\") }}\nfun main(args: Array<String>): {value_type} {{ return {value} }}"
        );
        host::with_source(&source, |_, _, _| Ok(())).unwrap();
        let spans = scoped_main_output_literals(&source, "visit").unwrap();
        assert_eq!(spans.len(), 1);
        assert_eq!(&source[spans[0].start..spans[0].end], "\"chosen\"");
    }
}

#[test]
fn unsupported_well_typed_entries_cannot_silently_drop_observable_effects() {
    for (entry, diagnostic) in [
        (
            "fun other(early: Boolean): Unit { println(\"other\") }\nfun main() { other(true) }",
            "unexpected call target in main",
        ),
        ("fun main() { visit(!false) }", "expected a Boolean literal"),
        (
            "fun main() { visit(false); val extra = 1 }",
            "requires a direct expression statement",
        ),
        (
            "fun println(borrow text: String): Unit {}\nfun main() { println(\"shadow\") }",
            "unexpected call target in main",
        ),
        (
            "fun main() { println(\"value=${true}\") }",
            "expected a plain string literal",
        ),
        ("fun other(): Unit {}", "missing function main"),
        ("class Noise { fun main() {} }", "missing function main"),
        (
            "fun main(flag: Boolean): Unit {}",
            "zero-argument Unit main block",
        ),
        (
            "fun main(): Unit {}\nfun main(args: Array<String>): Unit {}",
            "ambiguous function main",
        ),
    ] {
        let source = format!("{SILENT_TARGET}\n{entry}");
        host::with_source(&source, |_, _, _| Ok(())).unwrap_or_else(|e| panic!("{entry}: {e}"));
        let error = scoped_main_output_literals(&source, "visit").expect_err(entry);
        assert!(error.contains(diagnostic), "{entry}: {error}");
    }
}
