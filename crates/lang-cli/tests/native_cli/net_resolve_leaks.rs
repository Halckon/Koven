//! SPEC-1032：macOS `leaks --atExit` 检查 NET3 主机名解析程序在进程退出时没有堆泄漏
//! （`getaddrinfo` 的结果链表须在每条成功路径上恰好 `freeaddrinfo` 一次）。
//!
//! 程序集与 `lang-codegen` 的 sanitizer 导出共用（`tests/fixtures/net_resolve_programs.rs`，5 个程序：
//! 数字字符串、`localhost` 与 100 轮重复解析、标准库校验拒绝、`.invalid` 名字失败、connectHost 成功与
//! 全部失败），每个程序走单文件与项目两个入口。运行、判定与 `environment blocked:` 规则见 `macos_leaks`。
//!
//! `leaks` 测试只在 macOS 上编译为测试；程序集与检查函数在所有平台编译。
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use super::macos_leaks::check_programs;

// `net_resolve` 也取用同一程序集；只在这里加载一次（clippy::duplicate_mod）。
#[path = "../../../lang-codegen/tests/fixtures/net_resolve_programs.rs"]
pub(super) mod net_resolve_programs;
use net_resolve_programs::{PRELUDE, PROGRAMS};

fn net_resolve_leak_failures() -> Vec<String> {
    check_programs(PRELUDE, &PROGRAMS, &[])
}

#[cfg(target_os = "macos")]
#[test]
fn net_resolve_programs_report_zero_leaks_under_macos_leaks_on_both_entries() {
    let failures = net_resolve_leak_failures();
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
fn net_resolve_leaks_program_set_covers_every_sanitizer_program_on_both_entries() {
    // 与 sanitizer 导出同一程序集：5 个程序、名称唯一、期望输出以换行结尾，且没有只走单文件入口的程序。
    let mut names: Vec<&str> = PROGRAMS.iter().map(|(name, _, _)| *name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), 5, "{names:?}");
    assert!(
        PROGRAMS
            .iter()
            .all(|(name, body, expected)| name.starts_with("resolve_")
                && body.contains("fun main(): Unit")
                && expected.ends_with(b"\n")),
        "{names:?}"
    );
    assert!(PRELUDE.starts_with("import koven.net.*"));
}
