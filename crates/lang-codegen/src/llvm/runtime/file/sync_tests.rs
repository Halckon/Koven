//! SPEC-1601 复审：终端切换与 macOS 建管道的同步合同的 IR 结构检查。
//!
//! 并发交错无法在原生测试中确定性复现，这里直接核对 helper 的调用顺序：所有终端切换都在
//! `koven.stream.raw_lock` 内，紧急写回取同一把锁后不再释放；macOS 建管道与启动子进程共用
//! `koven.system.spawn_lock`。

use inkwell::context::Context;

use super::super::stdout_write::{self, StandardStream};
use super::FileRuntime;

fn with_module(check: impl FnOnce(&dyn Fn(&str) -> String)) {
    let context = Context::create();
    let llvm = context.create_module("sync-helpers");
    let triple = crate::llvm::native_target_triple().expect("native triple");
    llvm.set_triple(&inkwell::targets::TargetTriple::create(triple));
    let size = context.i64_type();
    let pointer = context.ptr_type(inkwell::AddressSpace::default());
    let write = llvm.add_function(
        "write",
        size.fn_type(
            &[context.i32_type().into(), pointer.into(), size.into()],
            false,
        ),
        None,
    );
    let descriptor_write =
        stdout_write::define(&context, &llvm, size, write, StandardStream::Descriptor)
            .expect("descriptor write helper");
    let _runtime =
        FileRuntime::define(&context, &llvm, size, descriptor_write, false).expect("file runtime");
    llvm.verify().expect("helper module verifies");
    let module = llvm.print_to_string().to_string();
    let function = move |name: &str| {
        let start = module
            .find(&format!("@\"{name}\"("))
            .or_else(|| module.find(&format!("@{name}(")))
            .and_then(|at| module[..at].rfind("\ndefine "))
            .unwrap_or_else(|| panic!("缺少函数 {name}"));
        let body = &module[start..];
        body[..body.find("\n}\n").expect("函数结尾")].to_owned()
    };
    check(&function);
}

/// `callee` 在 `body` 中每次被调用的位置（字节偏移）。
fn calls(body: &str, callee: &str) -> Vec<usize> {
    let quoted = format!("@\"{callee}\"(");
    let plain = format!("@{callee}(");
    body.match_indices(&quoted)
        .chain(body.match_indices(&plain))
        .map(|(at, _)| at)
        .collect()
}

#[test]
fn emergency_restore_takes_the_raw_lock_first_and_never_releases_it() {
    with_module(|function| {
        let body = function("koven.stream.raw_emergency_restore");
        let lock = calls(&body, "koven.stream.raw_lock.lock");
        let restore = calls(&body, "tcsetattr");
        assert_eq!(lock.len(), 1, "{body}");
        assert_eq!(restore.len(), 1, "{body}");
        assert!(lock[0] < restore[0], "写回必须在取锁之后：\n{body}");
        assert!(
            calls(&body, "koven.stream.raw_lock.unlock").is_empty(),
            "紧急写回不得释放锁：\n{body}"
        );
    });
}

#[test]
fn every_terminal_switch_happens_inside_the_raw_lock() {
    with_module(|function| {
        for name in ["koven.stream.raw_enter", "koven.stream.raw_restore"] {
            let body = function(name);
            let lock = calls(&body, "koven.stream.raw_lock.lock");
            let unlock = calls(&body, "koven.stream.raw_lock.unlock");
            assert_eq!(lock.len(), 1, "{name}:\n{body}");
            assert!(!unlock.is_empty(), "{name}:\n{body}");
            for host in ["tcsetattr", "tcgetattr"] {
                for at in calls(&body, host) {
                    assert!(at > lock[0], "{name} 的 {host} 在取锁之前：\n{body}");
                }
            }
        }
    });
}

#[cfg(target_os = "linux")]
#[test]
fn linux_capture_pipes_are_created_close_on_exec_atomically() {
    with_module(|function| {
        let body = function("koven.system.cloexec_pipe");
        assert_eq!(calls(&body, "pipe2").len(), 1, "{body}");
        assert!(
            body.contains(&format!("i32 {})", libc::O_CLOEXEC)),
            "pipe2 须带 O_CLOEXEC：\n{body}"
        );
        assert!(calls(&body, "pipe").is_empty(), "{body}");
    });
}

#[cfg(not(target_os = "linux"))]
#[test]
fn macos_pipe_creation_and_spawning_share_the_spawn_lock() {
    with_module(|function| {
        let pipe = function("koven.system.cloexec_pipe");
        let lock = calls(&pipe, "koven.system.spawn_lock.lock");
        let unlock = calls(&pipe, "koven.system.spawn_lock.unlock");
        let made = calls(&pipe, "pipe");
        let cloexec = calls(&pipe, "fcntl");
        assert_eq!(lock.len(), 1, "{pipe}");
        assert_eq!(made.len(), 1, "{pipe}");
        assert_eq!(cloexec.len(), 2, "{pipe}");
        assert!(lock[0] < made[0] && made[0] < cloexec[0], "{pipe}");
        assert!(
            unlock.iter().all(|&at| at > lock[0]) && unlock.len() >= 2,
            "成功与失败路径都要在锁内完成并释放：\n{pipe}"
        );
        let spawn = function("koven.system.spawnp");
        let (lock, launch, unlock) = (
            calls(&spawn, "koven.system.spawn_lock.lock"),
            calls(&spawn, "posix_spawnp"),
            calls(&spawn, "koven.system.spawn_lock.unlock"),
        );
        assert_eq!(
            (lock.len(), launch.len(), unlock.len()),
            (1, 1, 1),
            "{spawn}"
        );
        assert!(lock[0] < launch[0] && launch[0] < unlock[0], "{spawn}");
    });
}
