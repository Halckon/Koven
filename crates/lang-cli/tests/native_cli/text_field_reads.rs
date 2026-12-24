//! 插值、字段读取与可空回退的原生回归入口（SPEC-1370 起），公共断言集中在此。
use super::{TestDirectory, assert_both_native_entries, run};
use std::{ffi::OsStr, fs};

mod elvis_branch_local_calls;
mod nested_string_field;
mod nullable_field_clone;
mod result_payload_value_field;
mod value_field_reads;

/// 前端接受、原生未实现：必须是结构化的 `UnsupportedNode`，而不是内部模型错误。
fn assert_build_unsupported(source_text: &str) {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(&source, source_text).expect("写入源文件");
    let output = directory.join("out");
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        output.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(2), "{built:?}");
    let stderr = String::from_utf8_lossy(&built.stderr);
    assert!(stderr.contains("UnsupportedNode"), "{built:?}");
}
