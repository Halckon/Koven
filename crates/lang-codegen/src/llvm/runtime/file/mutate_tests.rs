//! SPEC-1598：删除、改名、同句柄 sync、定位读与 FileMapping 切片 helper 的原生合同。`unlink`、`rename`、不替换改名
//! （Linux `syscall`、macOS `renamex_np`）、`fstatat`、`fsync`、`pread` 改名为 C 驱动里的注入桩，
//! 覆盖 EINTR、macOS 目录 EPERM 复核、不替换改名不支持时明确失败、非空目录与 ESPIPE。

use std::{fs, process::Command};

use inkwell::{context::Context, module::Linkage, targets::FileType};

use super::super::stdout_write::{self, StandardStream};
use super::FileRuntime;

#[cfg(target_os = "linux")]
const NO_REPLACE: &str = "syscall";
#[cfg(target_os = "macos")]
const NO_REPLACE: &str = "renamex_np";

#[test]
fn remove_rename_sync_read_at_and_slices_follow_the_host_contract() {
    let (triple, machine) = crate::llvm::native_target_machine().expect("native target");
    let context = Context::create();
    let llvm = context.create_module("file-mutation");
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
    for native in ["unlink", "rename", NO_REPLACE, "fstatat", "fsync", "pread"] {
        llvm.get_function(native)
            .unwrap_or_else(|| panic!("missing {native}"))
            .as_global_value()
            .set_name(&format!("test_{native}"));
    }
    for (name, function) in [
        ("file_remove", files.remove),
        ("file_rename", files.rename),
        ("handle_sync", files.sink_sync),
        ("read_at", files.read_chunk_at),
        ("read_slice", files.mapping_read_slice),
        ("file_create", files.create),
    ] {
        function.as_global_value().set_name(name);
        function.set_linkage(Linkage::External);
    }
    llvm.verify().expect("verify mutation helpers");

    let directory = crate::native_tests::TestDirectory::create();
    let object = directory.join("file-mutation.o");
    let driver = directory.join("driver.c");
    let executable = directory.join("file-mutation");
    let work = directory.join("work");
    fs::create_dir(&work).unwrap();
    machine
        .write_to_file(&llvm, FileType::Object, &object)
        .unwrap();
    fs::write(&driver, include_str!("mutate_driver.c")).unwrap();
    let linked = Command::new(crate::test_support::clang())
        .args(["-std=c11"])
        .arg(&object)
        .arg(&driver)
        .arg("-o")
        .arg(&executable)
        .output()
        .unwrap();
    assert!(linked.status.success(), "{linked:?}");
    let result = Command::new(executable)
        .current_dir(&work)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(result.stdout, b"ok\n");
}
