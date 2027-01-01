//! SPEC-1595：元数据与目录创建 helper 的原生合同。`fstatat`、`fstat`、`mkdir` 改名为 C 驱动里的
//! 注入桩，覆盖 EINTR、§3.4 时间边界、描述符位置不变、逐级创建与复核失败、失败不回滚。

use std::{fs, process::Command};

use inkwell::{context::Context, module::Linkage, targets::FileType};

use super::super::super::stdout_write::{self, StandardStream};
use super::super::FileRuntime;

#[test]
fn metadata_and_directory_create_follow_the_host_contract() {
    let (triple, machine) = crate::llvm::native_target_machine().expect("native target");
    let context = Context::create();
    let llvm = context.create_module("file-metadata");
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
    for native in ["fstatat", "fstat", "mkdir"] {
        llvm.get_function(native)
            .unwrap_or_else(|| panic!("missing {native}"))
            .as_global_value()
            .set_name(&format!("test_{native}"));
    }
    for (name, function) in [
        ("file_metadata", files.metadata),
        ("handle_metadata", files.handle_metadata),
        ("directory_create", files.directory_create),
    ] {
        function.as_global_value().set_name(name);
        function.set_linkage(Linkage::External);
    }
    llvm.verify().expect("verify metadata helpers");

    let directory = crate::native_tests::TestDirectory::create();
    let object = directory.join("file-metadata.o");
    let driver = directory.join("driver.c");
    let executable = directory.join("file-metadata");
    let work = directory.join("work");
    fs::create_dir(&work).unwrap();
    machine
        .write_to_file(&llvm, FileType::Object, &object)
        .unwrap();
    fs::write(&driver, include_str!("metadata_driver.c")).unwrap();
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
