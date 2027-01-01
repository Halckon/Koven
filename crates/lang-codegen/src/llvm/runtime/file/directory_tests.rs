//! SPEC-0965 复审：`koven.directory.load` 的 EINTR 重试与零长度追加的 IR 结构检查。
//!
//! 宿主 `readdir` 的 EINTR 无法在原生测试中确定性触发，这里直接核对 helper 的控制流：
//! 读到 NULL 且 errno 为 EINTR 必须回到同一读取循环，而不是进入错误分类。

use inkwell::context::Context;

use super::super::super::stdout_write::{self, StandardStream};
use super::super::FileRuntime;

/// 返回 `function` 的 IR 文本中名为 `label` 的基本块（到下一个空行为止）。
fn block_text<'a>(function_ir: &'a str, label: &str) -> &'a str {
    let start = function_ir
        .find(&format!("\n{label}:"))
        .unwrap_or_else(|| panic!("缺少基本块 {label}：\n{function_ir}"));
    let rest = &function_ir[start + 1..];
    &rest[..rest.find("\n\n").unwrap_or(rest.len())]
}

fn with_file_runtime(check: impl FnOnce(&str, &str)) {
    let context = Context::create();
    let llvm = context.create_module("directory-helper");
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
    let runtime =
        FileRuntime::define(&context, &llvm, size, descriptor_write, false).expect("file runtime");
    llvm.verify().expect("helper module verifies");
    let module = llvm.print_to_string().to_string();
    let function = |name: &str| {
        let start = module
            .find(&format!("@{name}("))
            .and_then(|at| module[..at].rfind("\ndefine "))
            .unwrap_or_else(|| panic!("缺少函数 {name}"));
        let body = &module[start..];
        body[..body.find("\n}\n").expect("函数结尾")].to_owned()
    };
    let _ = runtime;
    let (load, push) = (
        function("koven.directory.load"),
        function("koven.directory.push"),
    );
    check(&load, &push);
}

#[test]
fn readdir_eintr_retries_the_same_read_instead_of_failing() {
    with_file_runtime(|load, _| {
        let ended = block_text(load, "ended");
        assert!(ended.contains("label %read_errno"), "{ended}");
        let read_errno = block_text(load, "read_errno");
        let eintr = "%read_eintr = icmp eq i32 ";
        let compare = read_errno
            .lines()
            .find(|line| line.trim_start().starts_with(eintr))
            .unwrap_or_else(|| panic!("缺少 EINTR 比较：{read_errno}"));
        assert!(
            compare.ends_with(&format!(", {}", libc::EINTR)),
            "{compare}"
        );
        assert!(
            read_errno.contains("label %next, label %read_failed"),
            "EINTR 必须回到读取循环：{read_errno}"
        );
    });
}

#[test]
fn zero_length_push_returns_before_touching_the_buffer() {
    with_file_runtime(|_, push| {
        let entry = block_text(push, "entry");
        assert!(entry.contains("label %nothing, label %nonempty"), "{entry}");
        let nothing = block_text(push, "nothing");
        assert!(nothing.contains("ret i32 0"), "{nothing}");
        assert!(!nothing.contains("memcpy"), "{nothing}");
    });
}
