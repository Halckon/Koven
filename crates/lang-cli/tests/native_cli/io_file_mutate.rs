//! STD-B1：`File.remove`、`File.rename`、`File.create` 与 `IoErrorReason.AlreadyExists`（Guide 13）。
use std::{
    ffi::OsStr,
    fs,
    os::unix::fs::symlink,
    path::Path,
    process::{Command, Output, Stdio},
};

use super::{TestDirectory, net_timeout::build_both_entries, run};

const PRELUDE: &str = r#"
import koven.io.File
import koven.io.FileSink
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

fun describe(err: IoError): String = err.operation + " " + kindName(err.kind) + " " + reasonName(err.reason)

fun unitText(result: Result<Unit, IoError>): String = when (result) {
    is Ok -> "ok"
    is Err -> describe(result.error)
}

fun readBack(path: String): String {
    val r = File.readText(path, 1024)
    return when (r) {
        is Ok -> r.success
        is Err -> describe(r.error)
    }
}
"#;

fn program(root: &Path, body: &str) -> String {
    let root = root.to_str().expect("UTF-8 test directory");
    format!("{PRELUDE}\nconst val ROOT: String = \"{root}\"\n{body}")
}

fn for_both_entries(
    body: &str,
    prepare: impl Fn(&Path),
    expected_stdout: &str,
    check: impl Fn(&str, &Path),
) {
    let directory = TestDirectory::create();
    let data = directory.join("data");
    let entries = build_both_entries(&directory, &program(&data, body));
    for (label, executable) in entries {
        if data.exists() {
            fs::remove_dir_all(&data).unwrap();
        }
        fs::create_dir(&data).unwrap();
        prepare(&data);
        let output: Output = Command::new(&executable)
            .stdin(Stdio::null())
            .output()
            .expect("program must start");
        assert_eq!(output.status.code(), Some(0), "{label}: {output:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected_stdout,
            "{label}"
        );
        assert!(output.stderr.is_empty(), "{label}: {output:?}");
        check(label, &data);
    }
}

/// `File.create` 独占创建新文件并返回可写 `FileSink`；已存在时报 `Other + AlreadyExists`。
#[test]
fn file_create_is_exclusive_and_returns_sink_in_both_entries() {
    for_both_entries(
        r#"
fun main() {
    val path = ROOT + "/new.txt"
    val first = File.create(path)
    when (first) {
        is Ok -> {
            val sink = first.success
            val w = sink.write("created")
            val c = sink.close()
            println(unitText(w) + " " + unitText(c))
        }
        is Err -> println(describe(first.error))
    }
    println(readBack(path))
    val second = File.create(path)
    when (second) {
        is Ok -> println("unexpected ok")
        is Err -> println(describe(second.error))
    }
    val nul = File.create(ROOT + "/bad\0name")
    when (nul) {
        is Ok -> println("unexpected ok")
        is Err -> println(describe(nul.error))
    }
}
"#,
        |_| {},
        "ok ok\ncreated\nFile.create Other AlreadyExists\nFile.create InvalidInput Unspecified\n",
        |label, data| {
            assert_eq!(
                fs::read_to_string(data.join("new.txt")).unwrap(),
                "created",
                "{label}"
            )
        },
    );
}

/// `File.rename` 在 `replace = false` 时原子拒绝覆盖，在 `replace = true` 时覆盖目标。
#[test]
fn file_rename_replace_and_no_replace_in_both_entries() {
    for_both_entries(
        r#"
fun main() {
    val a = ROOT + "/a.txt"
    val b = ROOT + "/b.txt"
    val c = ROOT + "/c.txt"
    println(unitText(File.rename(a, b, false)))
    println(readBack(a) + "|" + readBack(b))
    println(unitText(File.rename(a, c, false)))
    println(readBack(c))
    println(unitText(File.rename(c, b, true)))
    println(readBack(b))
    println(unitText(File.rename(ROOT + "/missing.txt", ROOT + "/d.txt", true)))
    println(unitText(File.rename(ROOT + "/a\0x", b, true)))
    println(unitText(File.rename(b, ROOT + "/b\0x", false)))
}
"#,
        |data| {
            fs::write(data.join("a.txt"), "alpha").unwrap();
            fs::write(data.join("b.txt"), "beta").unwrap();
        },
        "File.rename Other AlreadyExists\nalpha|beta\nok\nalpha\nok\nalpha\n\
         File.rename NotFound NotFound\nFile.rename InvalidInput Unspecified\n\
         File.rename InvalidInput Unspecified\n",
        |label, data| {
            assert!(!data.join("a.txt").exists(), "{label}");
            assert!(!data.join("c.txt").exists(), "{label}");
            assert_eq!(
                fs::read_to_string(data.join("b.txt")).unwrap(),
                "alpha",
                "{label}"
            );
        },
    );
}

/// `File.remove` 删除普通文件与符号链接（不删目标），拒绝目录，重复删除报 NotFound。
#[test]
fn file_remove_unlinks_file_and_symlink_and_rejects_dir_in_both_entries() {
    for_both_entries(
        r#"
fun main() {
    val file = ROOT + "/file.txt"
    val target = ROOT + "/target.txt"
    val link = ROOT + "/link"
    val dir = ROOT + "/dir"
    println(unitText(File.remove(file)))
    println(unitText(File.remove(file)))
    println(unitText(File.remove(link)))
    println(readBack(target))
    val dirResult = File.remove(dir)
    println(if (dirResult is Err) "dir rejected" else "dir removed")
    println(unitText(File.remove(ROOT + "/a\0b")))
}
"#,
        |data| {
            fs::write(data.join("file.txt"), "gone").unwrap();
            fs::write(data.join("target.txt"), "keep").unwrap();
            symlink("target.txt", data.join("link")).unwrap();
            fs::create_dir(data.join("dir")).unwrap();
        },
        "ok\nFile.remove NotFound NotFound\nok\nkeep\ndir rejected\n\
         File.remove InvalidInput Unspecified\n",
        |label, data| {
            assert!(!data.join("file.txt").exists(), "{label}");
            assert!(!data.join("link").exists(), "{label}");
            assert!(data.join("target.txt").exists(), "{label}");
            assert!(data.join("dir").is_dir(), "{label}");
        },
    );
}

/// 私有原语不可从用户源码直接调用。
#[test]
fn mutate_primitives_are_private_at_compile_time() {
    let directory = TestDirectory::create();
    let cases = [
        ("val s = fileRemove(path)", "error[L0164]"),
        ("val s = fileRename(path, path, 0)", "error[L0164]"),
        ("val s = fileCreate(path)", "error[L0164]"),
    ];
    for (index, (statement, code)) in cases.iter().enumerate() {
        let body =
            format!("fun f(path: String): Unit {{\n    {statement}\n}}\nfun main(): Unit {{}}\n");
        let source = directory.join(&format!("case{index}.ko"));
        fs::write(&source, program(&directory.join("data"), &body)).unwrap();
        let checked = run([OsStr::new("check"), source.as_os_str()]);
        let stderr = String::from_utf8_lossy(&checked.stderr);
        assert_eq!(checked.status.code(), Some(1), "{statement}: {checked:?}");
        assert!(stderr.contains(code), "{statement}: {stderr}");
    }
}
