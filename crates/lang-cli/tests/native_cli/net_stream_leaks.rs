//! SPEC-0971：macOS `leaks --atExit` 检查 NET1 `TcpStream` 回环程序在进程退出时没有堆泄漏。
//!
//! 程序集与 `lang-codegen` 的 sanitizer 导出共用（`tests/fixtures/net_stream_programs.rs`，11 个程序：
//! 握手与关闭、作用域结束释放、拒绝连接、接受循环、借用监听器、条件关闭、收发、半关闭、空数组、
//! 端点、关写后写与对端关闭后写），每个程序走单文件与项目两个入口，条件关闭只走单文件入口。
//! 运行、判定与 `environment blocked:` 规则见 `macos_leaks`。
//!
//! `leaks` 测试只在 macOS 上编译为测试；程序集与检查函数在所有平台编译。
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use super::macos_leaks::check_programs;

#[path = "../../../lang-codegen/tests/fixtures/net_stream_programs.rs"]
mod net_stream_programs;
use net_stream_programs::{PRELUDE, PROGRAMS, SINGLE_ENTRY_ONLY};

fn net_stream_leak_failures() -> Vec<String> {
    check_programs(PRELUDE, &PROGRAMS, &[SINGLE_ENTRY_ONLY])
}

#[cfg(target_os = "macos")]
#[test]
fn net_stream_programs_report_zero_leaks_under_macos_leaks_on_both_entries() {
    let failures = net_stream_leak_failures();
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
fn net_stream_leaks_program_set_covers_every_sanitizer_program_on_both_entries() {
    // 与 sanitizer 导出同一程序集：11 个程序、名称唯一、期望输出以换行结尾；只走单文件入口的
    // 程序恰为条件关闭，且在程序集中。
    let mut names: Vec<&str> = PROGRAMS.iter().map(|(name, _, _)| *name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), 11, "{names:?}");
    assert!(
        PROGRAMS
            .iter()
            .all(|(name, body, expected)| name.starts_with("stream_")
                && body.contains("fun main(): Unit")
                && expected.ends_with(b"\n")),
        "{names:?}"
    );
    assert_eq!(SINGLE_ENTRY_ONLY, "stream_conditional_close");
    assert!(names.contains(&SINGLE_ENTRY_ONLY), "{names:?}");
    assert!(PRELUDE.starts_with("import koven.net.*"));
}
