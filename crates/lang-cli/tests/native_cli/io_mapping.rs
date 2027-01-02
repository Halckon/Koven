//! STD-MAP：`File.mapping` 与只读 `FileMapping`（`PROT_READ | MAP_PRIVATE`）。
//! 覆盖：不存在文件、目录、非普通文件、零字节文件、普通文件切片/边界/关闭、以及原语私有性。
use std::{ffi::OsStr, fs, process::Command};

use super::{TestDirectory, net_timeout::build_both_entries, run};

const PROGRAM: &str = r#"
import koven.io.File
import koven.io.FileMapping
import koven.io.IoError
import koven.io.IoErrorKind
import koven.io.IoErrorReason

fun kindName(kind: IoErrorKind): String = when (kind) {
    IoErrorKind.InvalidInput -> "InvalidInput"
    IoErrorKind.NotFound -> "NotFound"
    IoErrorKind.PermissionDenied -> "PermissionDenied"
    IoErrorKind.InvalidEncoding -> "InvalidEncoding"
    IoErrorKind.LimitExceeded -> "LimitExceeded"
    IoErrorKind.Interrupted -> "Interrupted"
    IoErrorKind.Other -> "Other"
}

fun reasonName(reason: IoErrorReason): String = when (reason) {
    IoErrorReason.Unspecified -> "Unspecified"
    IoErrorReason.NotFound -> "NotFound"
    IoErrorReason.NotADirectory -> "NotADirectory"
    IoErrorReason.LinkLoop -> "LinkLoop"
    IoErrorReason.NameTooLong -> "NameTooLong"
    IoErrorReason.WouldBlock -> "WouldBlock"
    IoErrorReason.BadHandle -> "BadHandle"
    IoErrorReason.NotSeekable -> "NotSeekable"
    IoErrorReason.AlreadyExists -> "AlreadyExists"
    IoErrorReason.IsDirectory -> "IsDirectory"
    IoErrorReason.NoSpace -> "NoSpace"
    IoErrorReason.ReadOnlyFilesystem -> "ReadOnlyFilesystem"
    IoErrorReason.CrossDevice -> "CrossDevice"
    IoErrorReason.DirectoryNotEmpty -> "DirectoryNotEmpty"
    IoErrorReason.BrokenPipe -> "BrokenPipe"
}

fun errText(err: IoError): String =
    err.operation + " " + kindName(err.kind) + " " + reasonName(err.reason)

fun checkSlice(result: Result<Array<UByte>, IoError>, own label: String): Unit {
    when (result) {
        is Ok -> {
            var out = label + " ok " + result.success.size.toString()
            var i = 0
            while (i < result.success.size) {
                out = out + " " + result.success[i].toInt().toString()
                i = i + 1
            }
            println(out)
        }
        is Err -> println(label + " err " + errText(result.error))
    }
}

fun main(args: Array<String>) {
    val rMissing = File.mapping(args[0])
    when (rMissing) {
        is Ok -> println("missing ok")
        is Err -> println("missing " + errText(rMissing.error))
    }
    val rDir = File.mapping(args[1])
    when (rDir) {
        is Ok -> println("dir ok")
        is Err -> println("dir " + errText(rDir.error))
    }
    val rDevNull = File.mapping("/dev/null")
    when (rDevNull) {
        is Ok -> println("devnull ok")
        is Err -> println("devnull " + errText(rDevNull.error))
    }

    val rEmpty = File.mapping(args[2])
    when (rEmpty) {
        is Ok -> {
            val m = rEmpty.success
            println("empty size " + m.size().toString())
            checkSlice(m.readSlice(0L, 0), "empty_0_0")
            checkSlice(m.readSlice(0L, 1), "empty_0_1")
            val rc = m.close()
            when (rc) {
                is Ok -> println("empty close ok")
                is Err -> println("empty close err " + errText(rc.error))
            }
        }
        is Err -> println("empty open err " + errText(rEmpty.error))
    }

    val rData = File.mapping(args[3])
    when (rData) {
        is Ok -> {
            val m = rData.success
            println("data size " + m.size().toString())
            checkSlice(m.readSlice(0L, 5), "slice_0_5")
            checkSlice(m.readSlice(5L, 6), "slice_5_6")
            checkSlice(m.readSlice(11L, 0), "slice_11_0")
            checkSlice(m.readSlice(-1L, 1), "slice_neg_off")
            checkSlice(m.readSlice(0L, -1), "slice_neg_cnt")
            checkSlice(m.readSlice(10L, 2), "slice_oob")
            checkSlice(m.readSlice(12L, 0), "slice_past_end")
            val rc = m.close()
            when (rc) {
                is Ok -> println("data close ok")
                is Err -> println("data close err " + errText(rc.error))
            }
        }
        is Err -> println("data open err " + errText(rData.error))
    }

    val shrinkPath = args[3] + ".shrink"
    val made = File.writeText(shrinkPath, "hello world")
    when (made) {
        is Ok -> {}
        is Err -> println("shrink setup err " + errText(made.error))
    }
    val rShrink = File.mapping(shrinkPath)
    when (rShrink) {
        is Ok -> {
            val m = rShrink.success
            val shrink = File.writeText(shrinkPath, "hi")
            when (shrink) {
                is Ok -> println("shrunk to 2")
                is Err -> println("shrink err " + errText(shrink.error))
            }
            println("shrunk size " + m.size().toString())
            checkSlice(m.readSlice(0L, 2), "shrunk_0_2")
            checkSlice(m.readSlice(0L, 5), "shrunk_0_5")
            val rc = m.close()
            when (rc) {
                is Ok -> println("shrunk close ok")
                is Err -> println("shrunk close err " + errText(rc.error))
            }
        }
        is Err -> println("shrink open err " + errText(rShrink.error))
    }
}
"#;

#[test]
fn file_mapping_handles_errors_empty_slices_and_close_in_both_entries() {
    let directory = TestDirectory::create();
    let missing = directory.join("missing.bin");
    let dir = directory.join("subdir");
    let empty = directory.join("empty.bin");
    let data = directory.join("data.bin");
    fs::create_dir(&dir).unwrap();
    fs::write(&empty, b"").unwrap();
    fs::write(&data, b"hello world").unwrap();

    let entries = build_both_entries(&directory, PROGRAM);
    for (label, executable) in &entries {
        let out = Command::new(executable)
            .args([
                missing.as_os_str(),
                dir.as_os_str(),
                empty.as_os_str(),
                data.as_os_str(),
            ])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{label}: {out:?}");
        let expected = "\
missing File.mapping NotFound NotFound
dir File.mapping Other IsDirectory
devnull File.mapping InvalidInput Unspecified
empty size 0
empty_0_0 ok 0
empty_0_1 err FileMapping.readSlice InvalidInput Unspecified
empty close ok
data size 11
slice_0_5 ok 5 104 101 108 108 111
slice_5_6 ok 6 32 119 111 114 108 100
slice_11_0 ok 0
slice_neg_off err FileMapping.readSlice InvalidInput Unspecified
slice_neg_cnt err FileMapping.readSlice InvalidInput Unspecified
slice_oob err FileMapping.readSlice InvalidInput Unspecified
slice_past_end err FileMapping.readSlice InvalidInput Unspecified
data close ok
shrunk to 2
shrunk size 11
shrunk_0_2 ok 2 104 105
shrunk_0_5 err FileMapping.readSlice Other Unspecified
shrunk close ok
";
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            expected,
            "{label}: stdout mismatch"
        );
    }
}

#[test]
fn file_mapping_primitives_are_private_to_the_standard_library() {
    let directory = TestDirectory::create();
    for (name, call) in [
        ("private_map_open.ko", "fileMappingOpen(\"x\")"),
        ("private_map_slice.ko", "fileMappingReadSlice(0L, 0L, 0)"),
    ] {
        let source = directory.join(name);
        fs::write(
            &source,
            format!("import koven.io.File\nfun main(): Unit {{ val r = {call} }}\n"),
        )
        .unwrap();
        let checked = run([OsStr::new("check"), source.as_os_str()]);
        let stderr = String::from_utf8_lossy(&checked.stderr);
        assert_eq!(checked.status.code(), Some(1), "{name}: {checked:?}");
        assert!(stderr.contains("error[L0164]"), "{name}: {stderr}");
    }
}

#[cfg(unix)]
#[test]
fn file_mapping_rejects_fifo_without_blocking() {
    use std::ffi::CString;

    let directory = TestDirectory::create();
    let fifo = directory.join("input.fifo");
    let c_fifo = CString::new(fifo.to_str().unwrap()).unwrap();
    // SAFETY: valid NUL-terminated path in an owned temp directory.
    assert_eq!(unsafe { libc::mkfifo(c_fifo.as_ptr(), 0o600) }, 0);

    let program = r#"
import koven.io.File

fun main(args: Array<String>) {
    when (File.mapping(args[0])) {
        is Ok -> println("unexpected-ok")
        is Err -> println("err")
    }
}
"#;
    let entries = build_both_entries(&directory, program);
    for (label, executable) in &entries {
        let out = Command::new(executable)
            .arg(fifo.as_os_str())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{label}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "err\n",
            "{label}: stdout mismatch"
        );
    }
}

/// SPEC-1598：用户代码不能伪造 `FileMapping`：构造器要求私有释放凭据，伪造的整数不能代替它。
#[test]
fn file_mapping_cannot_be_forged_from_user_code() {
    let directory = TestDirectory::create();
    for (name, body, diagnostic) in [
        (
            "forge_slot.ko",
            "val m = FileMapping(4096L, \"x\")",
            "error[L0121]",
        ),
        (
            "forge_three.ko",
            "val m = FileMapping(4096L, 0L, \"x\")",
            "expected FileHandle, found Long",
        ),
    ] {
        let source = directory.join(name);
        fs::write(
            &source,
            format!("import koven.io.FileMapping\nfun main(): Unit {{ {body} }}\n"),
        )
        .unwrap();
        let checked = run([OsStr::new("check"), source.as_os_str()]);
        let stderr = String::from_utf8_lossy(&checked.stderr);
        assert_eq!(checked.status.code(), Some(1), "{name}: {checked:?}");
        assert!(stderr.contains(diagnostic), "{name}: {stderr}");
    }
}

/// SPEC-1598：未显式 close 的 FileMapping 在作用域结束时由析构关闭描述符。重复打开远多于默认的
/// 描述符上限（Linux 1024、macOS 256），并在前后比较 `/dev/fd` 的条目数；任何一次泄漏都会
/// 先让打开失败，或让条目数增长。
#[test]
fn file_mapping_drop_closes_its_descriptor_in_both_entries() {
    let directory = TestDirectory::create();
    let data = directory.join("data.bin");
    fs::write(&data, b"hello world").unwrap();
    let data = data.to_str().expect("UTF-8 path");
    let source = format!(
        r#"
import koven.io.Directory
import koven.io.File

fun openCount(): Int {{
    val entries = Directory.list("/dev/fd", 100000)
    return when (entries) {{
        is Ok -> entries.success.size
        is Err -> -1
    }}
}}

fun touch(index: Int): Boolean {{
    val mapped = File.mapping("{data}")
    return when (mapped) {{
        is Ok -> {{
            val slice = mapped.success.readSlice((index % 11).toLong(), 0)
            slice is Ok
        }}
        is Err -> false
    }}
}}

fun main() {{
    val before = openCount()
    var index = 0
    var failed = 0
    while (index < 3000) {{
        if (!touch(index)) {{ failed = failed + 1 }}
        index = index + 1
    }}
    val after = openCount()
    println("failed " + failed.toString())
    println(if (before > 0 && before == after) "descriptors stable" else "descriptors " + before.toString() + " -> " + after.toString())
}}
"#
    );
    for (label, executable) in build_both_entries(&directory, &source) {
        let output = Command::new(&executable)
            .output()
            .expect("program must start");
        assert!(output.status.success(), "{label}: {output:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "failed 0\ndescriptors stable\n",
            "{label}"
        );
    }
}
