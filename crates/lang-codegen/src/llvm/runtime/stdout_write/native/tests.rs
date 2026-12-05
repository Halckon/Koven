use std::{fs, process::Command};

use inkwell::targets::FileType;

use super::*;

#[test]
fn stdout_write_preserves_prefix_status_and_thread_signal_state() {
    let (triple, machine) = crate::llvm::native_target_machine().expect("native target");
    let context = Context::create();
    let llvm = context.create_module("stdout-write");
    crate::llvm::configure_module(&llvm, &triple, &machine);
    let int = context.i32_type();
    let size = context.ptr_sized_int_type(&machine.get_target_data(), None);
    let pointer = context.ptr_type(AddressSpace::default());
    let write = llvm.add_function(
        "write",
        size.fn_type(&[int.into(), pointer.into(), size.into()], false),
        None,
    );
    let helper = define(&context, &llvm, size, write).expect("define stdout write helper");
    assert_eq!(helper.get_linkage(), Linkage::Internal);
    let runtime = RuntimeAbi {
        context: &context,
        size_type: size,
        max_buffer_bytes: i64::MAX as u64,
        malloc: None,
        abort_helpers: None,
        abort_location: RefCell::new(None),
        write: Some(write),
        stdout_write: Some(helper),
        free: None,
        payload_sizes: BTreeMap::new(),
        shared_allocation_sizes: BTreeMap::new(),
        zst_sentinel: None,
        drop_functions: BTreeMap::new(),
    };
    let wrapper = llvm.add_function(
        "koven_test_stdout_write",
        int.fn_type(&[pointer.into(), size.into()], false),
        None,
    );
    let builder = context.create_builder();
    builder.position_at_end(context.append_basic_block(wrapper, "entry"));
    let bytes = wrapper.get_nth_param(0).unwrap().into_pointer_value();
    let len = wrapper.get_nth_param(1).unwrap().into_int_value();
    let result = runtime
        .emit_stdout_write(&builder, wrapper, bytes, len, "result")
        .unwrap();
    builder.build_return(Some(&result)).unwrap();
    llvm.verify().expect("verify helper and its caller");

    let directory = crate::native_tests::TestDirectory::create();
    let object = directory.join("stdout-write.o");
    let driver_source = directory.join("driver.c");
    let executable = directory.join("stdout-write");
    machine
        .write_to_file(&llvm, FileType::Object, &object)
        .unwrap();
    fs::write(&driver_source, include_str!("driver.c")).unwrap();
    let compiler = if cfg!(target_os = "macos") {
        "/usr/bin/clang"
    } else {
        "/usr/bin/cc"
    };
    let link = Command::new(compiler)
        .arg("-std=c11")
        .arg(&object)
        .arg(&driver_source)
        .arg("-o")
        .arg(&executable)
        .output()
        .unwrap();
    assert!(link.status.success(), "{link:?}");
    for (mode, stdout) in [
        ("bytes", "北\0é".as_bytes()),
        ("closed", b""),
        ("nonblocking-pipe", b""),
        ("pipe", b""),
        ("pipe-ignored", b""),
        ("pipe-pending", b""),
        ("limit", b""),
        ("limit-pending", b""),
    ] {
        let output = Command::new(&executable)
            .current_dir(object.parent().unwrap())
            .arg(mode)
            .output()
            .unwrap();
        assert!(output.status.success(), "{mode}: {output:?}");
        assert_eq!(output.stdout, stdout, "{mode}: {output:?}");
        assert!(output.stderr.is_empty(), "{mode}: {output:?}");
    }
}
