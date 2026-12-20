//! SPEC-0927 §5 close/EINTR：真实宿主上被信号打断的 close（不插桩、不注入）。
//!
//! `close_host_driver.c` 让回环 TCP 客户端在对端不读、发送缓冲已满时设 `SO_LINGER` 5 秒（Darwin 用
//! `SO_LINGER_SEC`），以不带 `SA_RESTART` 的 `SIGALRM` 在 close 阻塞 200 ms 时打断它，打印一行
//! `close-eintr: host=… caller=… result=… errno=… interrupted=… blocked=… elapsed_ms=… fd_after=…`。
//! `libc` 模式直接调用宿主 close，`runtime` 模式调用真实生成的 `koven.net.close`。CI 在 Linux 与 macOS
//! 的 Targeted Tests 里各以 `--exact --show-output` 单独再跑一次，日志即两宿主各自的实测记录。
//!
//! 运行时的假设（`define_close`）：恰好一次宿主 close、EINTR 也不重试，因为描述符数字可能已被复用；
//! 这只在「close 返回（含 EINTR）后描述符已释放」时不泄漏。本测试因此只断言可移植的部分：探针在看门狗内
//! 结束、打印一行记录，且 `runtime` 模式返回后描述符已不再打开（否则驱动以 1 退出）。close 是否真的
//! 阻塞、返回值与 errno 只打印不断言。Linux（x86_64，内核 6.18，glibc 2.39，本地实测）：close 在 linger
//! 中阻塞约 200 ms 后被信号打断，返回 0、errno 不置位，描述符已关闭（EBADF）——与运行时的假设一致。
//! macOS 的结果见 CI 日志。
use std::{path::PathBuf, process::Command};

use inkwell::{context::Context, module::Linkage, targets::FileType};

use super::NetRuntime;
use crate::native_tests::TestDirectory;

/// linger 上限 5 秒；正常每个模式不到 3 秒，挂死时杀掉子进程并失败。驱动另有 `alarm(30)` 兜底。
const WATCHDOG: std::time::Duration = std::time::Duration::from_secs(60);

/// 生成真实的 `koven.net.close`，导出为 `koven_test_close` 后与驱动链接。
fn build_driver() -> (TestDirectory, PathBuf) {
    let (triple, machine) = crate::llvm::native_target_machine().expect("native target");
    let context = Context::create();
    let llvm = context.create_module("net-close-host");
    crate::llvm::configure_module(&llvm, &triple, &machine);
    let runtime = NetRuntime::define(&context, &llvm, context.i64_type()).expect("net runtime");
    assert_eq!(runtime.close.get_linkage(), Linkage::Internal);
    let wrapper = llvm.add_function("koven_test_close", runtime.close.get_type(), None);
    let builder = context.create_builder();
    builder.position_at_end(context.append_basic_block(wrapper, "entry"));
    let arguments = wrapper.get_param_iter().map(Into::into).collect::<Vec<_>>();
    let inkwell::values::ValueKind::Basic(result) = builder
        .build_call(runtime.close, &arguments, "result")
        .unwrap()
        .try_as_basic_value()
    else {
        panic!("koven.net.close returns a status");
    };
    builder.build_return(Some(&result)).unwrap();
    llvm.verify()
        .expect("verify net helpers and the close wrapper");

    let directory = TestDirectory::create();
    let object = directory.join("net-close.o");
    let driver = directory.join("close_host_driver.c");
    let executable = directory.join("net-close-host");
    machine
        .write_to_file(&llvm, FileType::Object, &object)
        .unwrap();
    std::fs::write(&driver, include_str!("close_host_driver.c")).unwrap();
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

#[test]
fn close_interrupted_while_lingering_is_recorded_and_releases_the_descriptor() {
    let (_directory, executable) = build_driver();
    for mode in ["libc", "runtime"] {
        let output = crate::test_support::output_within(
            Command::new(&executable).arg(mode),
            WATCHDOG,
            &format!("close-host {mode}"),
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        // `--show-output` 把这一行留在 CI 日志里：两宿主的实测记录。
        println!("{}", stdout.trim_end());
        assert!(output.status.success(), "{mode}: {output:?}");
        assert!(
            stdout.starts_with("close-eintr: ") && stdout.lines().count() == 1,
            "{mode}: {output:?}"
        );
        assert!(
            stdout.contains(&format!("caller={mode} ")),
            "{mode}: {output:?}"
        );
        if mode == "runtime" {
            assert!(stdout.contains(" fd_after=closed"), "{mode}: {output:?}");
        }
    }
}
