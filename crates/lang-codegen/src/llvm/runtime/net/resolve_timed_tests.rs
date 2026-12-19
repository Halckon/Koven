//! SPEC-1045：`koven.net.resolve_timed` 的原生测试（以 runtime 层直接驱动）。
//!
//! 用真实的 [`NetRuntime`] 生成全部 helper，为 `deadline`、`resolve` 与 `resolve_timed` 各加一个外部可见的
//! 同型包装函数，写出目标文件后与 `resolve_timed_driver.c` 链接。驱动自己定义 `getaddrinfo`／`freeaddrinfo`
//! （可阻塞到测试放行）并包装 `pthread_create`，按模式验证：结果与无时限形态逐字节相同、截止时间已过不起
//! 线程、到期不早返回也不等查询、放行后后台线程释放链表与共享块、64 个放弃查询的上限与恢复、线程创建失败
//! 不泄漏。Linux 上另以 ASan（含 LSan）重跑除注入线程失败外的全部模式，包括进程退出时后台线程仍阻塞的情形。
use std::{path::PathBuf, process::Command};

use inkwell::{context::Context, module::Linkage, targets::FileType};

use super::NetRuntime;
use crate::native_tests::TestDirectory;

const WATCHDOG: std::time::Duration = std::time::Duration::from_secs(60);

/// 编译一次驱动；`sanitize` 时以 ASan 链接且不包装 `pthread_create`。
fn build_driver(sanitize: bool) -> (TestDirectory, PathBuf) {
    let (triple, machine) = crate::llvm::native_target_machine().expect("native target");
    let context = Context::create();
    let llvm = context.create_module("net-resolve-timed");
    crate::llvm::configure_module(&llvm, &triple, &machine);
    let runtime = NetRuntime::define(&context, &llvm, context.i64_type()).expect("net runtime");
    let exported = [
        ("koven_test_deadline", runtime.deadline),
        ("koven_test_resolve", runtime.resolve),
        ("koven_test_resolve_timed", runtime.resolve_timed),
    ];
    let builder = context.create_builder();
    for (name, helper) in exported {
        assert_eq!(helper.get_linkage(), Linkage::Internal, "{name}");
        let wrapper = llvm.add_function(name, helper.get_type(), None);
        builder.position_at_end(context.append_basic_block(wrapper, "entry"));
        let arguments = wrapper.get_param_iter().map(Into::into).collect::<Vec<_>>();
        let inkwell::values::ValueKind::Basic(result) = builder
            .build_call(helper, &arguments, "result")
            .unwrap()
            .try_as_basic_value()
        else {
            panic!("{name}: helpers return a value");
        };
        builder.build_return(Some(&result)).unwrap();
    }
    llvm.verify().expect("verify net helpers and wrappers");
    crate::llvm::stack_slot::require_entry_slots(&llvm).expect("allocas only in entry blocks");

    let directory = TestDirectory::create();
    let object = directory.join("net-resolve-timed.o");
    let driver = directory.join("resolve_timed_driver.c");
    let executable = directory.join("net-resolve-timed");
    machine
        .write_to_file(&llvm, FileType::Object, &object)
        .unwrap();
    std::fs::write(&driver, include_str!("resolve_timed_driver.c")).unwrap();
    let mut link = Command::new(if sanitize {
        crate::test_support::ir_clang()
    } else {
        crate::test_support::clang()
    });
    link.arg("-std=c11").arg("-pthread");
    if sanitize {
        link.args([
            "-DKOVEN_SANITIZE",
            "-g",
            "-fno-omit-frame-pointer",
            "-fsanitize=address",
        ]);
    }
    link.arg(&object).arg(&driver).arg("-o").arg(&executable);
    if cfg!(target_os = "linux") {
        link.arg("-ldl");
    }
    let linked = link.output().expect("clang must launch");
    assert!(linked.status.success(), "{linked:?}");
    (directory, executable)
}

fn run_modes(sanitize: bool, modes: &[&str]) {
    let (_directory, executable) = build_driver(sanitize);
    for mode in modes {
        let mut command = Command::new(&executable);
        command.arg(mode);
        if sanitize {
            command.env(
                "ASAN_OPTIONS",
                "detect_leaks=1:halt_on_error=1:abort_on_error=0:exitcode=86",
            );
        }
        let output = crate::test_support::output_within(
            &mut command,
            WATCHDOG,
            &format!("net-resolve-timed {mode}"),
        );
        assert!(output.status.success(), "{mode}: {output:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "ok\n",
            "{mode}: {output:?}"
        );
        assert!(output.stderr.is_empty(), "{mode}: {output:?}");
    }
}

#[test]
fn timed_resolve_matches_untimed_and_skips_the_host_past_the_deadline() {
    run_modes(false, &["match", "past"]);
}

#[test]
fn timed_resolve_expires_without_waiting_and_the_worker_frees_everything() {
    run_modes(false, &["expire", "complete", "exit-blocked"]);
}

#[test]
fn timed_resolve_caps_abandoned_lookups_and_survives_spawn_failure() {
    run_modes(false, &["cap", "spawn-fail"]);
}

/// Linux ASan／LSan：所有路径无内存错误、无泄漏；进程退出时仍阻塞的后台线程持有的共享块不算泄漏。
#[cfg(target_os = "linux")]
#[test]
fn timed_resolve_is_clean_under_address_and_leak_sanitizers() {
    run_modes(
        true,
        &["match", "past", "expire", "complete", "cap", "exit-blocked"],
    );
}
