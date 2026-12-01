//! 验证真实入口的调用顺序、原始字节位置及支持边界。
use crate::{cleanup_input::scoped_main_output_literals, host};
use koven_offline_kernel::input::Span;
use std::path::Path;

const SOURCE: &str = include_str!("../../../differential_cases/nested-lexical-exits.ko");
const STDOUT: &str = include_str!("../../../differential_cases/nested-lexical-exits.stdout");
const SILENT_TARGET: &str = "fun visit(early: Boolean): Unit { if (early) return }";

#[test]
fn original_entry_recovers_every_line_of_the_native_witness() {
    let mut stdout = String::new();
    for span in scoped_main_output_literals(SOURCE, Path::new("Main.ko"), "observe").unwrap() {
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
        scoped_main_output_literals(source, Path::new("Main.ko"), "visit").unwrap(),
        [before, early, early, between, late, after]
    );
}

#[test]
fn empty_and_print_only_entries_do_not_implicitly_invoke_the_target() {
    let target = "fun visit(early: Boolean): Unit { if (early) return; println(\"target\") }";
    let empty = format!("{target}\nfun main() {{}}");
    assert!(
        scoped_main_output_literals(&empty, Path::new("Main.ko"), "visit")
            .unwrap()
            .is_empty()
    );

    let printed = format!(
        "{target}\nclass Noise {{ fun main() {{ println(\"成员\") }} }}\nprivate fun main() {{ println(\"入口\") }}"
    );
    let start = printed.find("\"入口\"").unwrap();
    assert_eq!(
        scoped_main_output_literals(&printed, Path::new("Main.ko"), "visit").unwrap(),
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
    let spans = scoped_main_output_literals(&source, Path::new("Main.ko"), "visit").unwrap();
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
        let spans = scoped_main_output_literals(&source, Path::new("Main.ko"), "visit").unwrap();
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
        let error =
            scoped_main_output_literals(&source, Path::new("Main.ko"), "visit").expect_err(entry);
        assert!(error.contains(diagnostic), "{entry}: {error}");
    }
}

#[test]
fn authorized_standard_result_resolves_without_becoming_the_selected_entry() {
    let source = format!(
        "package demo.inner\nfun helper(): Result<Int,Int> = Ok(3)\n{SILENT_TARGET}\nfun main() {{ println(\"入口\") }}\nfun main(args: Array<String>): Result<Int,String> = Result.Err(\"e\")"
    );
    let path = Path::new("work/demo/inner/Main.ko");
    let spans = scoped_main_output_literals(&source, path, "visit").unwrap();
    assert_eq!(spans.len(), 1);
    assert_eq!(&source[spans[0].start..spans[0].end], "\"入口\"");

    let possible = source.replace("Result<Int,String>", "Result<Unit,String>");
    let err = scoped_main_output_literals(&possible, path, "visit").unwrap_err();
    assert!(err.contains("possible Result entry"), "{err}");
    let err =
        scoped_main_output_literals(&source, Path::new("demo/wrong/Main.ko"), "visit").unwrap_err();
    assert!(err.contains("L0146"), "{err}");
}

#[test]
fn standard_names_follow_frontend_namespaces_and_source_authority() {
    let path = Path::new("koven/core/result.ko");
    let program =
        |decl: &str| format!("{decl}\n{SILENT_TARGET}\nfun main() {{ println(\"chosen\") }}");
    // 同一逻辑路径的用户文件由独立 root 提供，无法取得标准库授权。
    let collision = program("package koven.core\nclass Result<T,E>(val text: E)");
    let err = scoped_main_output_literals(&collision, path, "visit").unwrap_err();
    assert!(err.contains("L0147") && err.contains("L0150"), "{err}");

    let collision = program("class Result<T,E>(val text: E)");
    let err = scoped_main_output_literals(&collision, Path::new("Main.ko"), "visit").unwrap_err();
    assert!(err.contains("L0150"), "{err}");
    let valid = program(
        "fun Result(x: Boolean): Boolean = x\nfun helper(): Int { val Ok = 1; val Err = 2; return Ok + Err }",
    );
    let spans = scoped_main_output_literals(&valid, Path::new("Main.ko"), "visit").unwrap();
    assert_eq!(spans.len(), 1);
    assert_eq!(&valid[spans[0].start..spans[0].end], "\"chosen\"");
}

#[test]
fn a_wrong_package_path_preserves_diagnostics_from_the_same_user_file() {
    let path = Path::new("other/Main.ko");
    let broken =
        "package demo.app\nfun visit(early:Boolean){if(early)return}\nfun main(){}\nfun broken( {";
    let err = scoped_main_output_literals(broken, path, "visit").unwrap_err();
    let mut diagnostics = err.as_str();
    for code in ["L0146", "L0019", "L0010", "L0023"] {
        diagnostics = diagnostics
            .split_once(code)
            .unwrap_or_else(|| panic!("{code} missing or out of order in {err}"))
            .1;
    }
    let incomplete = "package demo.\nfun main() {}";
    let err = scoped_main_output_literals(incomplete, path, "visit").unwrap_err();
    assert!(err.contains("L0048"), "{err}");
    assert!(!err.contains("L0146"), "{err}");
}
