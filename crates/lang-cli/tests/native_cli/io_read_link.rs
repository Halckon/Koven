//! SYS-OTHER：`File.readLink` 真实 native CLI 集成测试。

use super::{TestDirectory, assert_both_native_entries};
use std::os::unix::fs::symlink;

#[test]
fn read_link_returns_raw_target_and_maps_errors() {
    let directory = TestDirectory::create();
    let target = directory.join("target.txt");
    std::fs::write(&target, b"hello").expect("target write");

    let rel_link = directory.join("rel-link");
    symlink("target.txt", &rel_link).expect("relative symlink");

    let chain_link = directory.join("chain-link");
    symlink("rel-link", &chain_link).expect("chain symlink");

    let missing = directory.join("missing-link");

    let rel_s = rel_link.to_str().expect("utf8 path");
    let chain_s = chain_link.to_str().expect("utf8 path");
    let target_s = target.to_str().expect("utf8 path");
    let missing_s = missing.to_str().expect("utf8 path");

    let source = format!(
        r#"import koven.io.*

fun checkOk(result: Result<String, IoError>, expected: String): String = when (result) {{
    is Ok -> if (result.success == expected) "ok" else "bad:" + result.success
    is Err -> "err:" + result.error.description
}}

fun kindName(kind: IoErrorKind): String {{
    if (kind == IoErrorKind.InvalidInput) {{ return "InvalidInput" }}
    if (kind == IoErrorKind.NotFound) {{ return "NotFound" }}
    if (kind == IoErrorKind.PermissionDenied) {{ return "PermissionDenied" }}
    if (kind == IoErrorKind.InvalidEncoding) {{ return "InvalidEncoding" }}
    if (kind == IoErrorKind.LimitExceeded) {{ return "LimitExceeded" }}
    return "Other"
}}

fun reasonName(reason: IoErrorReason): String {{
    if (reason == IoErrorReason.NotFound) {{ return "NotFound" }}
    if (reason == IoErrorReason.NotADirectory) {{ return "NotADirectory" }}
    if (reason == IoErrorReason.LinkLoop) {{ return "LinkLoop" }}
    if (reason == IoErrorReason.NameTooLong) {{ return "NameTooLong" }}
    if (reason == IoErrorReason.WouldBlock) {{ return "WouldBlock" }}
    if (reason == IoErrorReason.BadHandle) {{ return "BadHandle" }}
    return "Unspecified"
}}

fun checkErr(result: Result<String, IoError>): String = when (result) {{
    is Ok -> "unexpected-ok:" + result.success
    is Err -> kindName(result.error.kind) + " " + reasonName(result.error.reason)
}}

fun main(): Unit {{
    println(checkOk(File.readLink("{rel_s}"), "target.txt"))
    println(checkOk(File.readLink("{chain_s}"), "rel-link"))
    println(checkErr(File.readLink("{target_s}")))
    println(checkErr(File.readLink("{missing_s}")))
    println(checkErr(File.readLink("bad\0link")))
}}
"#
    );

    assert_both_native_entries(
        &source,
        b"ok\nok\nOther Unspecified\nNotFound NotFound\nInvalidInput Unspecified\n",
    );
}

#[test]
fn create_symbolic_link_round_trips_and_maps_errors() {
    let directory = TestDirectory::create();
    let target = directory.join("target.txt");
    std::fs::write(&target, b"hello").expect("target write");

    let created = directory.join("created-link");
    let missing_parent = directory.join("no-such-dir").join("link");

    let target_s = target.to_str().expect("utf8 path");
    let created_s = created.to_str().expect("utf8 path");
    let missing_parent_s = missing_parent.to_str().expect("utf8 path");

    let source = format!(
        r#"import koven.io.*

fun kindName(kind: IoErrorKind): String {{
    if (kind == IoErrorKind.InvalidInput) {{ return "InvalidInput" }}
    if (kind == IoErrorKind.NotFound) {{ return "NotFound" }}
    if (kind == IoErrorKind.PermissionDenied) {{ return "PermissionDenied" }}
    if (kind == IoErrorKind.InvalidEncoding) {{ return "InvalidEncoding" }}
    if (kind == IoErrorKind.LimitExceeded) {{ return "LimitExceeded" }}
    return "Other"
}}

fun reasonName(reason: IoErrorReason): String {{
    if (reason == IoErrorReason.NotFound) {{ return "NotFound" }}
    if (reason == IoErrorReason.AlreadyExists) {{ return "AlreadyExists" }}
    if (reason == IoErrorReason.NotADirectory) {{ return "NotADirectory" }}
    if (reason == IoErrorReason.LinkLoop) {{ return "LinkLoop" }}
    if (reason == IoErrorReason.NameTooLong) {{ return "NameTooLong" }}
    return "Unspecified"
}}

fun checkUnit(result: Result<Unit, IoError>): String = when (result) {{
    is Ok -> "ok"
    is Err -> kindName(result.error.kind) + " " + reasonName(result.error.reason)
}}

fun checkLink(result: Result<String, IoError>, expected: String): String = when (result) {{
    is Ok -> if (result.success == expected) "ok" else "bad:" + result.success
    is Err -> kindName(result.error.kind) + " " + reasonName(result.error.reason)
}}

fun main(): Unit {{
    println(checkUnit(File.createSymbolicLink("target.txt", "{created_s}")))
    println(checkLink(File.readLink("{created_s}"), "target.txt"))
    println(checkUnit(File.createSymbolicLink("target.txt", "{created_s}")))
    println(checkUnit(File.remove("{created_s}")))
    println(checkUnit(File.createSymbolicLink("target.txt", "{missing_parent_s}")))
    println(checkUnit(File.createSymbolicLink("bad\0target", "{target_s}")))
    println(checkUnit(File.createSymbolicLink("target.txt", "bad\0link")))
}}
"#
    );

    assert_both_native_entries(
        &source,
        b"ok\nok\nOther AlreadyExists\nok\nNotFound NotFound\nInvalidInput Unspecified\nInvalidInput Unspecified\n",
    );
}

#[test]
fn create_symbolic_link_primitive_is_private() {
    let directory = TestDirectory::create();
    let source = directory.join("private_symlink.ko");
    let executable = directory.join("private_symlink");
    std::fs::write(
        &source,
        r#"fun main(): Unit {
    val status = fileCreateSymbolicLink("a", "b")
    if (status == 0) { println("ok") }
}
"#,
    )
    .expect("source write");
    let output = super::build(source.as_os_str(), "main", executable.as_os_str());
    assert!(
        !output.status.success(),
        "fileCreateSymbolicLink must stay private"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("L0164"),
        "expected error[L0164], got: {stderr}"
    );
}
