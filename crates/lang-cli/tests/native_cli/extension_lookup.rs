//! SPEC-1332：真实标准源上的扩展查找。同名绑定不遮蔽扩展，多个 wildcard package 按 receiver 区分。
use std::{ffi::OsStr, fs};

use super::{TestDirectory, assert_both_native_entries, run};

#[test]
fn shadowed_and_multi_package_extensions_run_on_both_entries() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
import koven.math.*
import koven.text.*

fun sign(n: Int): Int = n * 100

fun size(text: String?, contains: Int): Int {
    val trimmed = text?.trim()
    return (trimmed?.byteLength() ?: contains)
}

fun main(): Unit {
    val a = "  hi  "
    val trim = a.trim()
    val again = a.trim()
    println("[${trim}] [${again}]")
    val xs = listOf(1, 2, 3)
    val contains = xs.contains(3)
    println("${contains} ${xs.contains(9)} ${again.contains("h")} ${again.contains("z")}")
    println("${sign(2)} ${(-5).sign} ${2.5.sign}")
    println("${size(" abc ", 7)} ${size(null, 7)}")
    val total = xs.fold(0) { acc, trim -> acc + trim + a.trim().byteLength() }
    println("${total}")
}
"#,
        b"[hi] [hi]\ntrue false true false\n200 -1 1.0\n3 7\n12\n",
    );
}

/// 未 import 的扩展仍不可见；同名 local 的普通调用不会落到扩展。
#[test]
fn unimported_extensions_and_ordinary_calls_are_still_rejected() {
    for (name, program, code) in [
        (
            "hidden",
            "fun main(): Unit { val s = \" a \".trim() }\n",
            "L0080",
        ),
        (
            "unmatched",
            "import koven.algorithms.*\nimport koven.text.*\nfun main(): Unit { val s = 1.contains(1) }\n",
            "L0080",
        ),
        (
            "ordinary",
            "import koven.text.*\nfun main(): Unit { val trim = 1\n    val s = trim() }\n",
            "L0119",
        ),
    ] {
        let directory = TestDirectory::create();
        let source = directory.join("main.ko");
        fs::write(&source, program).unwrap();
        let checked = run([OsStr::new("check"), source.as_os_str()]);
        let stderr = String::from_utf8_lossy(&checked.stderr);
        assert_eq!(checked.status.code(), Some(1), "{name}: {stderr}");
        assert!(stderr.contains(code), "{name}: {stderr}");
    }
}
