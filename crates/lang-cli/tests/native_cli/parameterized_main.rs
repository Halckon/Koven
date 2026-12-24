//! SPEC-0194 带 `args: Array<String>` 的 `main` 经 `kovenc build/run` 的参数传递验收。

use std::{ffi::OsStr, fs, process::Command};

#[cfg(unix)]
use std::{ffi::OsString, os::unix::ffi::OsStringExt};

use super::{TestDirectory, run};

#[test]
fn parameterized_main_preserves_argument_bytes_and_order_for_build_and_run() {
    let directory = TestDirectory::create();
    let source = directory.join("arguments.ko");
    let executable = directory.join("arguments");
    fs::write(
        &source,
        "fun main(args: Array<String>): Unit {\n\
             val first = println(args[0])\n\
             val empty = println(args[1])\n\
             val unicode = println(args[2])\n\
             val last = println(args[3])\n\
         }\n\
         fun selected(): Unit { println(\"explicit\") }\n",
    )
    .expect("parameterized source write");

    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "{built:?}");
    assert!(built.stdout.is_empty(), "{built:?}");
    assert!(built.stderr.is_empty(), "{built:?}");
    let launched = Command::new(&executable)
        .args(["first", "", "你好", "last"])
        .output()
        .expect("parameterized executable launch");
    assert_eq!(launched.status.code(), Some(0), "{launched:?}");
    assert_eq!(launched.stdout, "first\n\n你好\nlast\n".as_bytes());
    assert!(launched.stderr.is_empty(), "{launched:?}");

    let ordered = run([
        OsStr::new("run"),
        source.as_os_str(),
        OsStr::new("--"),
        OsStr::new("first"),
        OsStr::new(""),
        OsStr::new("你好"),
        OsStr::new("last"),
    ]);
    assert_eq!(ordered.status.code(), Some(0), "{ordered:?}");
    assert_eq!(ordered.stdout, "first\n\n你好\nlast\n".as_bytes());
    assert!(ordered.stderr.is_empty(), "{ordered:?}");

    let explicit = run([
        OsStr::new("run"),
        source.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("selected"),
        OsStr::new("--"),
        OsStr::new("ignored-first"),
        OsStr::new(""),
        OsStr::new("忽略"),
    ]);
    assert_eq!(explicit.status.code(), Some(0), "{explicit:?}");
    assert_eq!(explicit.stdout, b"explicit\n");
    assert!(explicit.stderr.is_empty(), "{explicit:?}");
}

#[test]
fn parameterized_main_accepts_an_empty_argument_array() {
    let directory = TestDirectory::create();
    let source = directory.join("empty-arguments.ko");
    fs::write(
        &source,
        "fun main(args: Array<String>): Unit { println(\"empty\") }\n",
    )
    .expect("empty parameterized source write");

    let empty = run([OsStr::new("run"), source.as_os_str(), OsStr::new("--")]);
    assert_eq!(empty.status.code(), Some(0), "{empty:?}");
    assert_eq!(empty.stdout, b"empty\n");
    assert!(empty.stderr.is_empty(), "{empty:?}");
}

#[cfg(unix)]
#[test]
fn parameterized_main_rejects_invalid_utf8_before_entering_koven() {
    let directory = TestDirectory::create();
    let source = directory.join("invalid-utf8.ko");
    fs::write(
        &source,
        "fun main(args: Array<String>): Unit { println(\"entered\") }\n",
    )
    .expect("parameterized source write");
    let invalid = OsString::from_vec(vec![b'v', 0xff, b'x']);

    let rejected = run([
        OsStr::new("run"),
        source.as_os_str(),
        OsStr::new("--"),
        invalid.as_os_str(),
    ]);
    assert_eq!(rejected.status.code(), Some(1), "{rejected:?}");
    assert!(rejected.stdout.is_empty(), "{rejected:?}");
    assert!(rejected.stderr.is_empty(), "{rejected:?}");
}
