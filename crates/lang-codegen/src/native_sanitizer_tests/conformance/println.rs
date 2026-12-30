//! SPEC-1424：短行写入不依赖线程调度。另用宿主 iovec ABI 模拟只写完正文时的短写。
use std::{os::unix::process::ExitStatusExt, process::Command};

use super::{ExportKind, TestDirectory, export_unit_ir, fs};

#[test]
fn threaded_println_requires_the_full_body_and_line_feed_in_one_write() {
    let directory = TestDirectory::create();
    let root = directory.join("print");
    fs::create_dir(&root).unwrap();
    export_unit_ir(
        &root,
        "threaded-print",
        "single",
        "main.ko",
        r#"import koven.concurrent.*

fun emit(s: String) {
    var i = 0
    while (i < 1000) {
        println(s)
        i = i + 1
    }
}

fun main() {
    val other = thread(move { emit("a\0b") })
    emit("c\0d")
    other.join()
}"#,
        ExportKind::Concurrent,
    );
    let program = root.join("raw.ll");
    let ir = fs::read_to_string(&program).unwrap();
    assert_eq!(ir.matches("call i64 @writev(i32 1, ptr").count(), 1);
    assert!(!ir.contains("call i64 @write(i32 1, ptr"));
    let executable = root.join("output");
    let run = |short: bool| {
        let mut link = Command::new(crate::test_support::ir_clang());
        if short {
            let shim = root.join("short.c");
            fs::write(&program, ir.replace("@writev(", "@short_writev(")).unwrap();
            fs::write(
                &shim,
                r#"#include <stdlib.h>
#include <string.h>
#include <sys/uio.h>

ssize_t short_writev(int fd, const struct iovec *v, int count) {
    if (fd != 1 || count != 2 || v[1].iov_len != 1 || memcmp(v[1].iov_base, "\n", 1))
        _Exit(42);
    if (v[0].iov_len == 0) return 0;
    if (v[0].iov_len != 3) _Exit(42);
    if (!memcmp(v[0].iov_base, "a\0b", 3)) return 4;
    if (!memcmp(v[0].iov_base, "c\0d", 3)) return 3;
    _Exit(43);
}
"#,
            )
            .unwrap();
            link.arg(shim);
        }
        let linked = link
            .arg(&program)
            .arg("-pthread")
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(linked.status.success(), "{linked:?}");
        Command::new(&executable).output().unwrap()
    };
    let output = run(false);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty());
    let mut lines = output
        .stdout
        .split_inclusive(|&byte| byte == b'\n')
        .collect::<Vec<_>>();
    lines.sort_unstable();
    assert_eq!(lines.len(), 2000);
    assert!(lines[..1000].iter().all(|line| *line == b"a\0b\n"));
    assert!(lines[1000..].iter().all(|line| *line == b"c\0d\n"));

    let output = run(true);
    assert_eq!(output.status.signal(), Some(libc::SIGABRT), "{output:?}");
    assert!(output.stdout.is_empty());
    assert!(
        output.stderr.starts_with(b"abort: stdout write failed\n"),
        "{output:?}"
    );
}
