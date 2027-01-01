//! SPEC-1597：`koven.stream.wait_readable` 的原生合同。`poll` 改名为 C 驱动里的注入桩，核对
//! pollfd 的对齐与字段、EINTR 重试与失败分类；生成的 IR 按宿主 `pollfd` 对齐分配。

use std::{fs, process::Command};

use inkwell::{context::Context, module::Linkage, targets::FileType};

use super::super::stdout_write::{self, StandardStream};
use super::FileRuntime;

#[test]
fn wait_readable_polls_an_aligned_pollfd_and_retries_interrupts() {
    let (triple, machine) = crate::llvm::native_target_machine().expect("native target");
    let context = Context::create();
    let llvm = context.create_module("stream-wait-readable");
    crate::llvm::configure_module(&llvm, &triple, &machine);
    let size = context.ptr_sized_int_type(&machine.get_target_data(), None);
    let pointer = context.ptr_type(inkwell::AddressSpace::default());
    let write = llvm.add_function(
        "write",
        size.fn_type(
            &[context.i32_type().into(), pointer.into(), size.into()],
            false,
        ),
        None,
    );
    let helper = stdout_write::define(&context, &llvm, size, write, StandardStream::Descriptor)
        .expect("descriptor write helper");
    let files = FileRuntime::define(&context, &llvm, size, helper, false).expect("file runtime");
    let ir = llvm.print_to_string().to_string();
    let alignment = std::mem::align_of::<libc::pollfd>();
    assert!(
        ir.contains(&format!("alloca {{ i32, i16, i16 }}, align {alignment}")),
        "{ir}"
    );
    llvm.get_function("poll")
        .expect("poll declaration")
        .as_global_value()
        .set_name("test_poll");
    files
        .stream_wait_readable
        .as_global_value()
        .set_name("wait_readable");
    files.stream_wait_readable.set_linkage(Linkage::External);
    llvm.verify().expect("verify wait helper");

    let directory = crate::native_tests::TestDirectory::create();
    let object = directory.join("wait-readable.o");
    let driver = directory.join("driver.c");
    let executable = directory.join("wait-readable");
    machine
        .write_to_file(&llvm, FileType::Object, &object)
        .unwrap();
    fs::write(&driver, include_str!("ready_driver.c")).unwrap();
    let linked = Command::new(crate::test_support::clang())
        .args(["-std=c11"])
        .arg(&object)
        .arg(&driver)
        .arg("-o")
        .arg(&executable)
        .output()
        .unwrap();
    assert!(linked.status.success(), "{linked:?}");
    let result = Command::new(executable).output().unwrap();
    assert!(result.status.success(), "{result:?}");
}
