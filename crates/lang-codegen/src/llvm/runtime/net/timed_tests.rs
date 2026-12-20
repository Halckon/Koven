//! SPEC-1034：带时限网络 helper 的原生测试（公开接口未启用，以 runtime 层直接驱动）。
//!
//! 用真实的 [`NetRuntime`] 生成全部 helper，再为被测 helper 各加一个外部可见的同型包装函数，写出目标
//! 文件后与 `timed_driver.c` 链接。驱动自己定义 `poll`／`recv`／`send`／`recvmsg`／`socket`／
//! `clock_gettime` 来计数和注入故障，按模式在回环上验证：不早返回、截止时间已过不调用宿主、EINTR
//! 只等剩余时间、虚假就绪与提前返回 0 回到等待、超长时限分段、超时后的状态，以及监听器非阻塞、
//! 发布的流描述符保持阻塞。计时只断言下界，上界是宽松的防挂死检查。
use std::{path::PathBuf, process::Command};

use inkwell::{context::Context, module::Linkage, targets::FileType};

use super::NetRuntime;
use crate::native_tests::TestDirectory;

/// 每个模式的进程上限：正常运行只需数秒；挂死（例如宿主在 send 里阻塞）时杀掉子进程并让测试失败，
/// 而不是拖住整个 CI。驱动自己另有 `alarm` 兜底，测试进程被外部杀掉时不留孤儿进程。
const WATCHDOG: std::time::Duration = std::time::Duration::from_secs(60);

/// 编译一次驱动；返回目录（保活）与可执行文件路径。
fn build_driver() -> (TestDirectory, PathBuf) {
    let (triple, machine) = crate::llvm::native_target_machine().expect("native target");
    let context = Context::create();
    let llvm = context.create_module("net-timed");
    crate::llvm::configure_module(&llvm, &triple, &machine);
    let runtime = NetRuntime::define(&context, &llvm, context.i64_type()).expect("net runtime");
    // 只拦截生成代码的 close，驱动自己的清理仍直接调用宿主。
    llvm.get_function("close")
        .expect("host close declaration")
        .as_global_value()
        .set_name("koven_test_host_close");
    let exported = [
        ("koven_test_deadline", runtime.deadline),
        ("koven_test_tcp_open", runtime.tcp_open),
        ("koven_test_tcp_connect_timed", runtime.tcp_connect_timed),
        ("koven_test_accept", runtime.accept),
        ("koven_test_accept_timed", runtime.accept_timed),
        ("koven_test_read_timed", runtime.read_timed),
        ("koven_test_write_timed", runtime.write_timed),
        ("koven_test_receive_from_timed", runtime.receive_from_timed),
        ("koven_test_udp_open", runtime.udp_open),
        ("koven_test_udp_connect", runtime.udp_connect),
        ("koven_test_send_to_timed", runtime.send_to_timed),
        ("koven_test_send_timed", runtime.send_timed),
        ("koven_test_local_addr", runtime.local_addr),
        ("koven_test_close", runtime.close),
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
    let object = directory.join("net-timed.o");
    let driver = directory.join("timed_driver.c");
    let executable = directory.join("net-timed");
    machine
        .write_to_file(&llvm, FileType::Object, &object)
        .unwrap();
    std::fs::write(&driver, include_str!("timed_driver.c")).unwrap();
    let mut link = Command::new(crate::test_support::clang());
    link.arg("-std=c11")
        .arg("-pthread")
        .arg(&object)
        .arg(&driver)
        .arg("-o")
        .arg(&executable);
    if cfg!(target_os = "linux") {
        link.arg("-ldl");
    }
    let linked = link.output().expect("system clang must launch");
    assert!(linked.status.success(), "{linked:?}");
    (directory, executable)
}

fn run_modes(modes: &[&str]) {
    let (_directory, executable) = build_driver();
    for mode in modes {
        let output = crate::test_support::output_within(
            Command::new(&executable).arg(mode),
            WATCHDOG,
            &format!("net-timed {mode}"),
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{mode}: {output:?}");
        // 只有非 Linux 宿主可以报告无法复现的宿主行为（backlog 满时不丢 SYN，待 macOS CI 确认）。
        let skipped = stdout.starts_with("skip:") && !cfg!(target_os = "linux");
        assert!(stdout == "ok\n" || skipped, "{mode}: {output:?}");
        if skipped {
            eprintln!("{mode}: {stdout}");
        }
    }
}

#[test]
fn deadline_saturates_and_the_listener_is_non_blocking() {
    run_modes(&["deadline", "listener"]);
}

/// SPEC-0927：实际 close 成功与模拟 EINTR 各走一次同一 helper，失败时也不能重试。
#[test]
fn listener_close_calls_host_once_even_on_eintr() {
    run_modes(&["close", "close-eintr"]);
}

#[test]
fn timed_accept_and_read_never_return_early_and_keep_state() {
    run_modes(&["accept", "read"]);
}

#[test]
fn timed_read_survives_interrupts_spurious_readiness_and_long_timeouts() {
    run_modes(&["read-faults"]);
}

#[test]
fn timed_write_reports_progress_then_times_out_without_progress() {
    run_modes(&["write"]);
}

#[test]
fn timed_connect_publishes_blocking_streams_and_closes_on_timeout() {
    run_modes(&["connect", "connect-timeout"]);
}

/// SPEC-1033 合流：带 scope 的端点字经带时限 connect 的同一 encode 路径写入 `sin6_scope_id`。
#[test]
fn timed_connect_carries_the_scope_through_encode_endpoint() {
    run_modes(&["scope"]);
}

#[test]
fn timed_receive_from_leaves_queued_datagrams_and_arrays_untouched() {
    run_modes(&["udp"]);
}

/// SPEC-1044：UDP 发送的带时限形态：到期不发出报文、EINTR 与虚假就绪不重置截止时间、截止时间已过不调用
/// 宿主、输入检查先于时限、空区间发出零长度数据报。
#[test]
fn timed_udp_sends_wait_for_writability_and_send_whole_datagrams() {
    run_modes(&["udp-send-to", "udp-send"]);
}
