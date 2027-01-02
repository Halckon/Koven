use std::{ffi::OsStr, fs, process::Command};

use super::{TestDirectory, assert_both_native_entries, run};

#[test]
fn original_z07_path_join_runs_in_both_entries() {
    assert_both_native_entries(
        include_str!("../../../../conformance/probes/z07_io_path_join.ko"),
        b"io-path\n",
    );
}

#[test]
fn path_join_preserves_bytes_and_owns_error_context() {
    assert_both_native_entries(
        include_str!("../fixtures/io-path/cases.ko"),
        include_bytes!("../fixtures/io-path/cases.stdout"),
    );
}

#[test]
fn matching_io_path_user_source_cannot_read_trusted_text_storage() {
    let directory = TestDirectory::create();
    fs::create_dir_all(directory.join("src/koven/io")).unwrap();
    let source = directory.join("src/koven/io/path.ko");
    fs::write(
        &source,
        "package koven.io\nfun rawLength(value: String): Int = textByteLength(value)\n",
    )
    .unwrap();
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"forged-path\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();

    let single = vec![source.as_os_str()];
    let project = vec![OsStr::new("--project"), manifest.as_os_str()];
    for arguments in [single, project] {
        let output = Command::new(env!("CARGO_BIN_EXE_kovenc"))
            .arg("check")
            .args(arguments)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let stderr = std::str::from_utf8(&output.stderr).unwrap();
        assert_eq!(stderr.lines().count(), 1, "{stderr}");
        assert!(stderr.starts_with("error[L0164] "), "{stderr}");
        assert!(
            stderr.contains("text storage operation requires an authorized standard source"),
            "{stderr}"
        );
    }
}

#[test]
fn path_join_keeps_its_text_primitives_alongside_same_package_functions() {
    let directory = TestDirectory::create();
    fs::create_dir_all(directory.join("src/koven/io")).unwrap();
    fs::write(
        directory.join("src/koven/io/path.ko"),
        r#"package koven.io
public fun textByteLength(text: String): Int = 0
public fun textByteAt(text: String, index: Int): UByte = 0u
"#,
    )
    .unwrap();
    fs::write(
        directory.join("src/koven/io/main.ko"),
        r#"package koven.io

fun main() {
    val zero: UByte = 0u
    if (textByteLength("ordinary") == 0 && textByteAt("ordinary", 0) == zero) {
        println("user functions")
    }
    val joined = Path.join("dir", "file.txt")
    when (joined) {
        is Ok -> println(joined.success)
        is Err -> println("join unexpectedly rejected")
    }
}
"#,
    )
    .unwrap();
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"path-coexistence\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();
    let output = run([
        OsStr::new("run"),
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("koven.io.main"),
    ]);

    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        output.stdout, b"user functions\ndir/file.txt\n",
        "{output:?}"
    );
    assert!(output.stderr.is_empty(), "{output:?}");
}

#[test]
fn path_component_helpers_follow_posix_rules_in_both_entries() {
    assert_both_native_entries(
        r#"
import koven.io.Path

fun opt(own value: String?): String {
    if (value == null) { return "<null>" }
    return value
}

fun main() {
    println("abs=" + "${Path.isAbsolute("/")}" + "," + "${Path.isAbsolute("/a/b")}" + "," + "${Path.isAbsolute("a/b")}" + "," + "${Path.isAbsolute("")}")
    println("parent=" + opt(Path.parent("/a/b/c")) + "|" + opt(Path.parent("/a/b///")) + "|" + opt(Path.parent("/a")) + "|" + opt(Path.parent("///a")) + "|" + opt(Path.parent("/")) + "|" + opt(Path.parent("file")) + "|" + opt(Path.parent("")))
    println("name=" + opt(Path.fileName("/a/b/c.txt")) + "|" + opt(Path.fileName("/a/b///")) + "|" + opt(Path.fileName("file")) + "|" + opt(Path.fileName("/")) + "|" + opt(Path.fileName("")))
    println("ext=" + opt(Path.extension("/a.dir/file")) + "|" + opt(Path.extension("archive.tar.gz")) + "|" + opt(Path.extension(".gitignore")) + "|" + opt(Path.extension(".config.json")) + "|" + opt(Path.extension("trailing.")) + "|" + opt(Path.extension("/a/b/plain.ko/")))
}
"#,
        b"abs=true,true,false,false\n\
          parent=/a/b|/a|/|/|<null>|<null>|<null>\n\
          name=c.txt|b|file|<null>|<null>\n\
          ext=<null>|gz|<null>|json|<null>|ko\n",
    );
}
