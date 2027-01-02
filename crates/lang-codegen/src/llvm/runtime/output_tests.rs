//! SPEC-1337：把 println 与 abort 报告 helper 链接到受控的系统调用桩，覆盖真实运行难以稳定触发的
//! 短写、EINTR、超大正文、收尾后才到达的线程等情形。
use std::{fs, process::Command};

use inkwell::targets::FileType;

use super::*;

#[test]
fn println_and_concurrent_abort_helpers_follow_the_output_contract() {
    let (triple, machine) = crate::llvm::native_target_machine().expect("native target");
    let context = Context::create();
    let llvm = context.create_module("concurrent-output");
    crate::llvm::configure_module(&llvm, &triple, &machine);
    let size = context.ptr_sized_int_type(&machine.get_target_data(), None);
    let pointer = context.ptr_type(AddressSpace::default());
    let write = llvm.add_function(
        "write",
        size.fn_type(
            &[context.i32_type().into(), pointer.into(), size.into()],
            false,
        ),
        None,
    );
    let abort = llvm.add_function("abort", context.void_type().fn_type(&[], false), None);
    abort::AbortHelpers::define(&context, &llvm, size, write, abort, true, None)
        .expect("abort helpers");
    stdout_write::define_println_write(&context, &llvm, size).expect("println helper");
    for (name, exported) in [
        ("koven.println.write", "println_write"),
        ("koven.abort.report", "abort_report"),
        ("koven.abort.begin", "abort_begin"),
        ("koven.abort.end", "abort_end"),
    ] {
        let function = llvm.get_function(name).expect(name);
        function.set_linkage(Linkage::External);
        function.as_global_value().set_name(exported);
    }
    for name in ["write", "writev", "poll", "pause", "abort"] {
        llvm.get_function(name)
            .expect(name)
            .as_global_value()
            .set_name(&format!("test_{name}"));
    }
    llvm.verify().expect("verify output helpers");

    let directory = crate::native_tests::TestDirectory::create();
    let object = directory.join("output.o");
    let driver = directory.join("driver.c");
    let executable = directory.join("output");
    machine
        .write_to_file(&llvm, FileType::Object, &object)
        .unwrap();
    fs::write(&driver, include_str!("output_driver.c")).unwrap();
    let compiler = if cfg!(target_os = "macos") {
        "/usr/bin/clang"
    } else {
        "/usr/bin/cc"
    };
    let link = Command::new(compiler)
        .args(["-std=c11", "-pthread"])
        .arg(&object)
        .arg(&driver)
        .arg("-o")
        .arg(&executable)
        .output()
        .unwrap();
    assert!(link.status.success(), "{link:?}");
    for mode in [
        "whole",
        "empty",
        "short",
        "interrupted",
        "error",
        "zero",
        "huge",
        "together",
        "unwritable",
    ] {
        let run = Command::new(&executable).arg(mode).output().unwrap();
        assert!(run.status.success(), "{mode}: {run:?}");
    }
}
