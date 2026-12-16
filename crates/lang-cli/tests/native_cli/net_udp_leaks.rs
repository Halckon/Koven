//! SPEC-0992：macOS `leaks --atExit` 检查 NET2 `UdpSocket` 回环程序在进程退出时没有堆泄漏。
//!
//! 程序集与 `lang-codegen` 的 sanitizer 导出共用（`tests/fixtures/net_udp_programs.rs`，6 个程序：
//! 绑定与关闭、作用域结束释放 100 轮、重复绑定、数据报矩阵、65507／65508 字节发送边界、目标校验），
//! 每个程序走单文件与项目两个入口。运行、判定与 `environment blocked:` 规则见 `macos_leaks`。
//!
//! `leaks` 测试只在 macOS 上编译为测试；程序集与检查函数在所有平台编译。
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use super::macos_leaks::check_programs;

#[path = "../../../lang-codegen/tests/fixtures/net_udp_programs.rs"]
mod net_udp_programs;
use net_udp_programs::{PRELUDE, PROGRAMS};

fn net_udp_leak_failures() -> Vec<String> {
    check_programs(PRELUDE, &PROGRAMS, &[])
}

#[cfg(target_os = "macos")]
#[test]
fn net_udp_programs_report_zero_leaks_under_macos_leaks_on_both_entries() {
    let failures = net_udp_leak_failures();
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
fn net_udp_leaks_program_set_covers_every_sanitizer_program_on_both_entries() {
    // 与 sanitizer 导出同一程序集：6 个程序、名称唯一、期望输出以换行结尾，且没有只走单文件入口的程序。
    let mut names: Vec<&str> = PROGRAMS.iter().map(|(name, _, _)| *name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), 6, "{names:?}");
    assert!(
        PROGRAMS
            .iter()
            .all(|(name, body, expected)| name.starts_with("udp_")
                && body.contains("fun main(): Unit")
                && expected.ends_with(b"\n")),
        "{names:?}"
    );
    assert!(PRELUDE.starts_with("import koven.net.*"));
}
