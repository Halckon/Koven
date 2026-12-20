//! SPEC-1034：macOS `leaks --atExit` 检查 NET3 公开超时重载的回环程序在进程退出时没有堆泄漏。
//!
//! 程序集与 `lang-codegen` 的 sanitizer 导出共用（`tests/fixtures/net_timeout_programs.rs`，10 个程序：
//! accept 超时、read 超时、write 部分进度与 writeAll 超时前缀、非正时长、receiveFrom 超时、
//! ConnectedUdpSocket.receive 超时、区间读写超时、UDP 发送超时与 connectHost 超时（这三者为 SPEC-1044），
//! 以及带时限解析（SPEC-1045，后台解析线程在进程退出前已结束并释放共享块）），每个程序走单文件与项目两个入口。运行、判定与 `environment blocked:` 规则见 `macos_leaks`。
//!
//! `leaks` 测试只在 macOS 上编译为测试；程序集与检查函数在所有平台编译。
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use super::macos_leaks::check_programs;

// `net_timeout` 的端到端测试也从这里取程序集（同一文件只能作为一个模块载入）。
#[path = "../../../lang-codegen/tests/fixtures/net_timeout_programs.rs"]
pub(super) mod net_timeout_programs;
use net_timeout_programs::{PRELUDE, PROGRAMS};

fn net_timeout_leak_failures() -> Vec<String> {
    check_programs(PRELUDE, &PROGRAMS, &[])
}

#[cfg(target_os = "macos")]
#[test]
fn net_timeout_programs_report_zero_leaks_under_macos_leaks_on_both_entries() {
    let failures = net_timeout_leak_failures();
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
fn net_timeout_leaks_program_set_covers_every_sanitizer_program_on_both_entries() {
    // 与 sanitizer 导出同一程序集：10 个程序、名称唯一、期望输出以换行结尾，且没有只走单文件入口的程序。
    let mut names: Vec<&str> = PROGRAMS.iter().map(|(name, _, _)| *name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), 10, "{names:?}");
    assert!(
        PROGRAMS
            .iter()
            .all(|(name, body, expected)| name.starts_with("timeout_")
                && body.contains("fun main(): Unit")
                && expected.ends_with(b"\n")),
        "{names:?}"
    );
    assert!(PRELUDE.starts_with("import koven.net.*\nimport koven.time.*"));
}
