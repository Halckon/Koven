//! SPEC-0911：parser 递归预算内的最深合法嵌套，后续阶段不得因宿主栈溢出而崩溃。
//!
//! 每个构造取 parser 恰好接受的最大深度，并用深度 +1 证明它确实位于预算边界：
//! 预算调整时本测试会先失败，提示同步深度与各阶段栈预算。

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};

/// 生成 `depth` 层嵌套的合法程序；`kind` 选择嵌套构造。
fn nested_source(kind: &str, depth: usize) -> String {
    if kind == "block" {
        let mut body = "y = y + 1\n".to_owned();
        for level in 0..depth {
            body = format!("if (x > {level}) {{\n{body}}}\n");
        }
        return format!(
            "fun main(): Unit {{\n  val x = 3\n  var y = 0\n{body}  println(\"${{y}}\")\n}}\n"
        );
    }
    let mut expression = "1".to_owned();
    for level in 0..depth {
        expression = match kind {
            "if" => format!("(if (x > {level}) {expression} else 0)"),
            "call" => format!("id({expression})"),
            "when" => format!("when {{ x > {level} -> {expression}\n else -> 0 }}"),
            other => unreachable!("unknown nesting kind {other}"),
        };
    }
    format!(
        "fun id(a: Int): Int = a\nfun main(): Unit {{\n  val x = 3\n  val y: Int = {expression}\n  println(\"${{y}}\")\n}}\n"
    )
}

fn check(name: &str, source: &str) -> Output {
    kovenc("check", name, source)
}

fn kovenc(command: &str, name: &str, source: &str) -> Output {
    let path: PathBuf = std::env::temp_dir().join(format!(
        "koven-deep-nesting-{}-{name}.ko",
        std::process::id()
    ));
    fs::write(&path, source).expect("test source must be writable");
    let output = Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .arg(command)
        .arg(&path)
        .output()
        .expect("kovenc process must start");
    fs::remove_file(&path).expect("test source must be removable");
    output
}

/// parser 预算边界上的各构造最大合法深度（MAX_RECURSION_DEPTH = 1024 个实现单位）。
const BOUNDARIES: [(&str, usize); 4] = [("if", 255), ("call", 510), ("when", 510), ("block", 509)];

#[test]
fn deepest_parser_accepted_nesting_checks_without_host_stack_overflow() {
    for (kind, depth) in BOUNDARIES {
        let output = check(&format!("{kind}-{depth}"), &nested_source(kind, depth));
        assert_eq!(
            output.status.code(),
            Some(0),
            "{kind} x{depth} must check cleanly: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn one_level_past_each_boundary_reports_the_parser_budget() {
    for (kind, depth) in BOUNDARIES {
        let output = check(
            &format!("{kind}-{}", depth + 1),
            &nested_source(kind, depth + 1),
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{kind} x{}: {stderr}",
            depth + 1
        );
        assert!(
            stderr.contains("recursion budget"),
            "{kind} x{}: {stderr}",
            depth + 1
        );
    }
}

#[test]
fn deepest_if_nesting_builds_and_runs_through_codegen() {
    // 最外层条件 x > 254 为假，取 else 分支。
    let output = kovenc("run", "if-run-255", &nested_source("if", 255));
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(output.stdout, b"0\n", "{output:?}");
}

/// 生成 `links` 段平坦链的合法程序；每段都让 AST 左脊增高，但不增加 parser 递归深度。
fn chain_source(kind: &str, links: usize) -> String {
    let (seed, link) = match kind {
        "add" => ("a", " + a"),
        "logical" => ("f", " || f"),
        "convert" => ("a", ".toInt()"),
        "concat" => ("s", " + s"),
        other => unreachable!("unknown chain kind {other}"),
    };
    format!(
        "fun main(): Unit {{\n  val a = 1\n  val f = false\n  val s = \"\"\n  val x = {seed}{}\n  println(\"${{x}}\")\n}}\n",
        link.repeat(links)
    )
}

/// 各链恰好占满 AST 高度预算的段数：叶子占一层，`.toInt()` 每段占成员与调用两层。
const CHAIN_BOUNDARIES: [(&str, usize); 4] = [
    ("add", 1023),
    ("logical", 1023),
    ("convert", 511),
    ("concat", 1023),
];

#[test]
fn longest_accepted_chains_check_and_longer_chains_report_the_parser_budget() {
    for (kind, links) in CHAIN_BOUNDARIES {
        let output = check(&format!("{kind}-{links}"), &chain_source(kind, links));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(0), "{kind} x{links}: {stderr}");

        for links in [links + 1, 20_000] {
            let output = check(&format!("{kind}-{links}"), &chain_source(kind, links));
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.code(), Some(2), "{kind} x{links}: {stderr}");
            assert!(
                stderr.contains("recursion budget"),
                "{kind} x{links}: {stderr}"
            );
        }
    }
}

#[test]
fn longest_accepted_chain_builds_and_runs_through_codegen() {
    let output = kovenc("run", "add-run-1023", &chain_source("add", 1023));
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(output.stdout, b"1024\n", "{output:?}");
}
