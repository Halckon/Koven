//! Guide 13：在打开成功之后注入 write 错误，隔离文件与标准流的分类合同。SPEC-1593 的 `FileSink`
//! helper 复用同一组桩：短写、EINTR、零进度、写错误与 close 失败（不重试）。

use std::{fs, process::Command};

use inkwell::targets::FileType;

use super::super::stdout_write::{self, StandardStream};
use super::*;

#[test]
fn file_write_classifies_write_errno_before_closing() {
    let (triple, machine) = crate::llvm::native_target_machine().expect("native target");
    let context = Context::create();
    let llvm = context.create_module("file-write");
    crate::llvm::configure_module(&llvm, &triple, &machine);
    let size = context.ptr_sized_int_type(&machine.get_target_data(), None);
    let pointer = context.ptr_type(AddressSpace::default());
    let write = llvm.add_function(
        "test_write",
        size.fn_type(
            &[context.i32_type().into(), pointer.into(), size.into()],
            false,
        ),
        None,
    );
    let helper = |stream| stdout_write::define(&context, &llvm, size, write, stream).unwrap();
    let files = FileRuntime::define(
        &context,
        &llvm,
        size,
        helper(StandardStream::Descriptor),
        false,
    )
    .expect("file runtime");
    llvm.get_function("fstat")
        .unwrap()
        .as_global_value()
        .set_name("test_fstat");
    llvm.get_function("fsync")
        .unwrap()
        .as_global_value()
        .set_name("test_fsync");
    llvm.get_function("lseek")
        .unwrap()
        .as_global_value()
        .set_name("test_lseek");
    llvm.get_function("close")
        .unwrap()
        .as_global_value()
        .set_name("test_close");
    for (name, function) in [
        ("file_write", files.write),
        ("write_at", files.write_at),
        ("sync_file", files.sync),
        ("sync_directory", files.directory_sync),
        ("sink_open", files.sink_open),
        ("sink_write", files.sink_write),
        ("file_close", files.close),
        ("stdout_write", helper(StandardStream::Stdout)),
        ("stderr_write", helper(StandardStream::Stderr)),
    ] {
        function.as_global_value().set_name(name);
        function.set_linkage(Linkage::External);
    }
    llvm.verify().expect("verify file and stream write helpers");

    let directory = crate::native_tests::TestDirectory::create();
    let object = directory.join("file-write.o");
    let driver = directory.join("driver.c");
    let executable = directory.join("file-write");
    machine
        .write_to_file(&llvm, FileType::Object, &object)
        .unwrap();
    fs::write(&driver, include_str!("write_driver.c")).unwrap();
    let linked = Command::new(crate::test_support::clang())
        .args(["-std=c11", "-pthread"])
        .arg(&object)
        .arg(&driver)
        .arg("-o")
        .arg(&executable)
        .output()
        .unwrap();
    assert!(linked.status.success(), "{linked:?}");
    let result = Command::new(executable)
        .current_dir(object.parent().unwrap())
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
}
