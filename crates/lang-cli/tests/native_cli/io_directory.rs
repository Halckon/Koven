//! SPEC-0965：`koven.io.Directory.list`（Guide 13 同步 IO 与资源责任）。
//! 每个程序在单文件与项目两种入口各跑一次。结果无顺序保证，因此每次列出的条目行
//! （以两个空格开头）在比较前排序；其余行逐字节比较。
#![cfg(unix)]
use std::{ffi::OsStr, fs, path::Path};

use super::{TestDirectory, run};

/// 公共 helper：`show(path, maxEntries)` 打印条目数与每个条目，失败时打印分类、操作和 path 是否原样。
/// 读取元素只用 for-in 与 helper 函数（索引元素字段读取与 `?:` 是已登记的既有缺口）。
fn program(root: &Path, main_body: &str) -> String {
    let root = root.to_str().expect("UTF-8 test directory");
    format!(
        r#"
import koven.io.Directory
import koven.io.DirectoryEntry
import koven.io.DirectoryEntryKind
import koven.io.IoError
import koven.io.IoErrorKind

const val ROOT: String = "{root}"

fun kindName(kind: IoErrorKind): String {{
    if (kind == IoErrorKind.InvalidInput) {{ return "InvalidInput" }}
    if (kind == IoErrorKind.NotFound) {{ return "NotFound" }}
    if (kind == IoErrorKind.PermissionDenied) {{ return "PermissionDenied" }}
    if (kind == IoErrorKind.InvalidEncoding) {{ return "InvalidEncoding" }}
    if (kind == IoErrorKind.LimitExceeded) {{ return "LimitExceeded" }}
    if (kind == IoErrorKind.Interrupted) {{ return "Interrupted" }}
    return "Other"
}}

fun entryKindName(kind: DirectoryEntryKind): String {{
    if (kind == DirectoryEntryKind.File) {{ return "File" }}
    if (kind == DirectoryEntryKind.Directory) {{ return "Directory" }}
    if (kind == DirectoryEntryKind.Symlink) {{ return "Symlink" }}
    return "Other"
}}

fun sizeText(entry: DirectoryEntry): String {{
    val size = entry.size
    if (size != null) {{ return "${{size}}" }}
    return "-"
}}

fun describe(err: IoError, path: String): String {{
    val samePath = err.path == path
    return kindName(err.kind) + " " + err.operation + " path=${{samePath}}"
}}

fun list(path: String, maxEntries: Int): Result<Array<DirectoryEntry>, IoError> =
    Directory.list(path, maxEntries)

fun show(path: String, maxEntries: Int): Unit {{
    val result = list(path, maxEntries)
    when (result) {{
        is Ok -> {{
            println("ok ${{result.success.size}}")
            for (entry in result.success) {{
                println("  " + entry.name + " " + entryKindName(entry.kind) + " " + sizeText(entry))
            }}
        }}
        is Err -> println(describe(result.error, path))
    }}
}}

fun main(): Unit {{
{main_body}
}}
"#
    )
}

/// 把连续的条目行排序，消除宿主枚举顺序。
fn normalize(stdout: &str) -> String {
    let mut lines = Vec::new();
    let mut group: Vec<&str> = Vec::new();
    for line in stdout.lines() {
        if line.starts_with("  ") {
            group.push(line);
            continue;
        }
        group.sort_unstable();
        lines.append(&mut group);
        lines.push(line);
    }
    group.sort_unstable();
    lines.append(&mut group);
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// 两种入口都以 0 退出、stderr 为空，排序条目行后 stdout 与期望相等。
fn assert_listing(directory: &TestDirectory, source_text: &str, expected: &str) {
    fs::create_dir(directory.join("src")).unwrap();
    let source = directory.join("src/main.ko");
    fs::write(&source, source_text).unwrap();
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"directory-entry\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();
    for label in ["single", "project"] {
        let executable = directory.join(label);
        let built = if label == "single" {
            run([
                OsStr::new("build"),
                source.as_os_str(),
                OsStr::new("-o"),
                executable.as_os_str(),
            ])
        } else {
            run([
                OsStr::new("build"),
                OsStr::new("--project"),
                manifest.as_os_str(),
                OsStr::new("--entry"),
                OsStr::new("main"),
                OsStr::new("-o"),
                executable.as_os_str(),
            ])
        };
        assert_eq!(built.status.code(), Some(0), "{label}: {built:?}");
        let output = std::process::Command::new(&executable)
            .output()
            .expect("directory program starts");
        assert_eq!(output.status.code(), Some(0), "{label}: {output:?}");
        assert!(output.stderr.is_empty(), "{label}: {output:?}");
        let stdout = String::from_utf8(output.stdout).expect("UTF-8 stdout");
        assert_eq!(normalize(&stdout), expected, "{label}");
    }
}

/// 构造覆盖四种 kind 的目录：普通文件带 size，其余为 null；不跟随链接（含悬空链接）；非递归。
fn populate_kinds(root: &Path) {
    fs::create_dir(root).unwrap();
    fs::write(root.join("a.txt"), "abc").unwrap();
    fs::write(root.join("é.txt"), "").unwrap();
    fs::create_dir(root.join("sub")).unwrap();
    fs::write(root.join("sub/inner.txt"), "inner").unwrap();
    std::os::unix::fs::symlink("a.txt", root.join("link")).unwrap();
    std::os::unix::fs::symlink("missing", root.join("dangling")).unwrap();
    // 套接字文件既不是普通文件、目录也不是链接。
    std::os::unix::net::UnixListener::bind(root.join("sock")).unwrap();
}

/// 四种 kind、size 只对普通文件存在、排除 . 与 ..、上限恰等于条目数合法，多一个即 LimitExceeded。
#[test]
fn directory_list_reports_kinds_sizes_and_limits_in_both_entries() {
    let directory = TestDirectory::create();
    let root = directory.join("data");
    populate_kinds(&root);
    let empty = directory.join("empty");
    fs::create_dir(&empty).unwrap();
    let source = program(
        &root,
        r#"    show(ROOT, 6)
    show(ROOT, 5)
    show(ROOT, 0)
    show(ROOT + "/sub", 1)
    show(ROOT + "/../empty", 0)
    val made = DirectoryEntry("made", DirectoryEntryKind.Other, 7L)
    println(made.name + " " + entryKindName(made.kind) + " " + sizeText(made))"#,
    );
    assert_listing(
        &directory,
        &source,
        concat!(
            "ok 6\n",
            "  a.txt File 3\n",
            "  dangling Symlink -\n",
            "  link Symlink -\n",
            "  sock Other -\n",
            "  sub Directory -\n",
            "  é.txt File 0\n",
            "LimitExceeded Directory.list path=true\n",
            "LimitExceeded Directory.list path=true\n",
            "ok 1\n",
            "  inner.txt File 5\n",
            "ok 0\n",
            "made Other 7\n",
        ),
    );
}

/// 条目与名字总量超过宿主缓冲初始容量时走倍增路径，所有条目都完整返回。
#[test]
fn directory_list_grows_past_the_initial_buffer_in_both_entries() {
    let directory = TestDirectory::create();
    let root = directory.join("data");
    fs::create_dir(&root).unwrap();
    let mut expected = String::from("ok 300\n");
    let mut lines = Vec::new();
    for index in 0..300 {
        let name = format!("entry-{index:03}-{}", "n".repeat(40));
        fs::write(root.join(&name), vec![b'x'; index]).unwrap();
        lines.push(format!("  {name} File {index}\n"));
    }
    lines.sort_unstable();
    expected.extend(lines);
    expected.push_str("LimitExceeded Directory.list path=true\n");
    let source = program(&root, "    show(ROOT, 300)\n    show(ROOT, 299)");
    assert_listing(&directory, &source, &expected);
}

/// 检查顺序与宿主分类：NUL、负上限先于宿主访问；不存在与非目录归 NotFound；path 原样保存。
#[test]
fn directory_list_errors_follow_the_classification_contract_in_both_entries() {
    let directory = TestDirectory::create();
    let root = directory.join("data");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("plain.txt"), "x").unwrap();
    let source = program(
        &root,
        r#"    show(ROOT + "/missing", 10)
    show(ROOT + "/plain.txt", 10)
    show(ROOT + "/bad\0name", 10)
    show(ROOT + "/missing", -1)
    show(ROOT, -1)"#,
    );
    assert_listing(
        &directory,
        &source,
        concat!(
            "NotFound Directory.list path=true\n",
            "NotFound Directory.list path=true\n",
            "InvalidInput Directory.list path=true\n",
            "InvalidInput Directory.list path=true\n",
            "InvalidInput Directory.list path=true\n",
        ),
    );
}

/// 宿主拒绝打开目录时为 PermissionDenied；当前进程能读 mode-000 目录（如 root）时跳过。
#[test]
fn directory_list_permission_denied_is_classified_in_both_entries() {
    use std::os::unix::fs::PermissionsExt;
    /// 断言失败时也恢复权限，TestDirectory 才能删除整棵目录。
    struct Restore(std::path::PathBuf);
    impl Drop for Restore {
        fn drop(&mut self) {
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
        }
    }
    let directory = TestDirectory::create();
    let root = directory.join("data");
    fs::create_dir(&root).unwrap();
    let secret = root.join("secret");
    fs::create_dir(&secret).unwrap();
    fs::set_permissions(&secret, fs::Permissions::from_mode(0o000)).unwrap();
    let _restore = Restore(secret.clone());
    if fs::read_dir(&secret).is_ok() {
        eprintln!("skipped: this process can read a mode-000 directory");
        return;
    }
    let source = program(&root, "    show(ROOT + \"/secret\", 10)");
    assert_listing(
        &directory,
        &source,
        "PermissionDenied Directory.list path=true\n",
    );
}

/// 非 UTF-8 文件名使整个调用失败（InvalidEncoding），不跳过、不替换。
/// macOS APFS 拒绝创建非 UTF-8 文件名，因此本用例只在 Linux 上运行。
#[test]
#[cfg(target_os = "linux")]
fn directory_list_rejects_non_utf8_names_in_both_entries() {
    use std::os::unix::ffi::OsStrExt;
    let directory = TestDirectory::create();
    let root = directory.join("data");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("good.txt"), "x").unwrap();
    fs::write(root.join(OsStr::from_bytes(b"bad\xff.txt")), "x").unwrap();
    let source = program(&root, "    show(ROOT, 10)");
    assert_listing(
        &directory,
        &source,
        "InvalidEncoding Directory.list path=true\n",
    );
}

/// 宿主原语只授权给 `koven/io/file.ko`；用户源码直接调用被 L0164 拒绝。
#[test]
fn user_sources_cannot_call_the_directory_primitive() {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(
        &source,
        "fun main(): Unit {\n    val h = directoryLoad(\"x\", 10)\n    println(\"${h}\")\n}\n",
    )
    .unwrap();
    let checked = run([OsStr::new("check"), source.as_os_str()]);
    assert!(!checked.status.success());
    let stderr = String::from_utf8(checked.stderr).unwrap();
    assert_eq!(stderr.matches("error[L0164]").count(), 1, "{stderr}");
}
