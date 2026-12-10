//! 通用投影在带标准源码的编译单元中（`host::standard`）：引用标准库的用户函数，以及标准源码自身的
//! 函数，与 CLI 一样和标准源码一起分析。期望值与同一单元上的前端 `analyze_basic_unit_ownership`
//! 对照，注释为前端诊断；偏移从 `fun f` 起算。
mod general_input;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use general_input::{project, project_with_standard};
use host::standard::SOURCES;
use koven_offline_kernel::{Failure, ownership::check_flow};
use std::{fs, path::Path};

const PRE: &str = "class R(val id: Int)\n\
fun take(own r: R) {}\n";

const REPO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");

#[test]
fn the_standard_sources_match_the_cli_unit() {
    // 宿主复刻 CLI 的装配；CLI 增删或调整标准源码时，这里必须同步，否则对照的不是 CLI 的单元。
    let cli = fs::read_to_string(format!("{REPO}/crates/lang-cli/src/standard_sources.rs"))
        .expect("CLI 标准源码装配");
    let cli_paths: Vec<&str> = cli
        .lines()
        .filter_map(|line| line.strip_prefix("const ")?.split_once("_PATH: &str = \""))
        .map(|(_, rest)| rest.trim_end_matches("\";"))
        .collect();
    let host_paths: Vec<&str> = SOURCES.iter().map(|(path, _)| *path).collect();
    assert_eq!(host_paths, cli_paths);
    // 标准库目录中其余文件：display 由前端追加，prelude 不进入编译单元。
    let mut on_disk = Vec::new();
    collect(
        Path::new(&format!("{REPO}/crates/lang-std/koven")),
        "koven",
        &mut on_disk,
    );
    on_disk.sort();
    let mut expected: Vec<String> = host_paths.iter().map(|p| p.to_string()).collect();
    expected.extend(["koven/core/display.ko".into(), "koven/prelude.ko".into()]);
    expected.sort();
    assert_eq!(on_disk, expected);
}

fn collect(dir: &Path, prefix: &str, out: &mut Vec<String>) {
    for entry in fs::read_dir(dir).expect("标准库目录") {
        let path = entry.expect("目录项").path();
        let name = path.file_name().and_then(|n| n.to_str()).expect("文件名");
        let logical = format!("{prefix}/{name}");
        if path.is_dir() {
            collect(&path, &logical, out);
        } else if name.ends_with(".ko") {
            out.push(logical);
        }
    }
}

/// 首个拒绝的码与相对 `fun f` 的偏移。
fn judged(function: &str) -> Option<(&'static str, usize)> {
    let source = format!("{PRE}{function}\n");
    let base = source.rfind("fun f").expect("测试函数");
    // 单文件分析在名称阶段失败：这些例子只有带标准源码才可对照。
    assert!(project(&source, "f").is_err(), "{function}");
    let projection = project_with_standard(&source, "case.ko", "f")
        .unwrap_or_else(|e| panic!("{function}: {e}"));
    assert!(projection.tracked > 0, "{function}");
    match check_flow(projection.input) {
        Ok(()) => None,
        Err(Failure::Reject { code, span, .. }) => Some((code, span.start - base)),
        Err(other) => panic!("{function}: {other:?}"),
    }
}

#[test]
fn user_functions_that_reference_the_standard_library_are_judged() {
    for (function, expected) in [
        (
            "fun f(own h: R) { val p = Pair(h, 1); println(\"${p.second}\") }",
            None,
        ),
        // L0131 "h" @43：移入 Pair 构造之后不可再用。
        (
            "fun f(own h: R) { val p = Pair(h, 1); take(h) }",
            Some(("MOVE_UNAVAILABLE", 43)),
        ),
    ] {
        assert_eq!(judged(function), expected, "{function}");
    }
}

#[test]
fn standard_source_functions_are_projected_in_their_own_unit() {
    // 文件内容即某份标准源码时，单元中不重复登记它；`buildString` 有被跟踪的 owned 局部，前端接受。
    let (path, text) = SOURCES
        .iter()
        .find(|(path, _)| *path == "koven/text/text.ko")
        .expect("text 标准源码");
    let projection = project_with_standard(text, "text.ko", "buildString")
        .unwrap_or_else(|e| panic!("{path}: {e}"));
    assert!(projection.tracked > 0);
    assert_eq!(check_flow(projection.input), Ok(()));
}
