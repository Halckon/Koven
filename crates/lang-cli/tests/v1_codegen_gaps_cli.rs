//! V1 编译器代码生成缺口（#15 / #20 / #22 / #23）的端到端 `kovenc run` 回归测试。

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

fn run_koven(source: &str) -> String {
    let dir = TempDir::new();
    let file = dir.path().join("main.ko");
    fs::write(&file, source).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .current_dir(dir.path())
        .args(["run", "main.ko"])
        .output()
        .expect("kovenc run must launch");
    assert_eq!(
        out.status.code(),
        Some(0),
        "kovenc run failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    assert!(
        out.stderr.is_empty(),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("utf-8 stdout")
}

#[test]
fn gap_15_captured_result_success_iteration_inside_build_string() {
    let source = r#"
import koven.text.*

fun join(path: String): String {
    val parts = path.split("/")
    if (parts is Err) return ""
    return buildString { b ->
        for (part in parts.success) {
            b.append(part)
        }
    }
}

fun main(): Unit {
    println(join("a/b/c"))
}
"#;
    assert_eq!(run_koven(source), "abc\n");
}

#[test]
fn gap_20_array_and_list_initializers_capturing_local_and_outer_char_in_build_string() {
    let source = r#"
import koven.text.*

fun main(): Unit {
    val outer = 'a'
    println(buildString { b ->
        val local = 'b'
        val a = Array<Char>(1) { _ -> outer }
        val l = List<Char>(1) { _ -> local }
        b.append(a[0])
        b.append(l[0])
    })
}
"#;
    assert_eq!(run_koven(source), "ab\n");
}

#[test]
fn gap_22_while_for_with_result_local_and_borrowed_success_payload() {
    let source = r#"
fun run_result_local(): Unit {
    val scan: Result<Int, Int> = Ok(1)
    if (scan is Err) return
    val entries = arrayOf(1, 2)
    var j = 0
    while (j < 1) {
        for (entry in entries) {
            println(entry.toString())
        }
        j = j + 1
    }
}

fun run_borrowed_success(): Unit {
    val scan: Result<Array<Int>, Int> = Ok(arrayOf(3, 4))
    if (scan is Err) return
    borrow val entries = scan.success
    var j = 0
    while (j < 1) {
        for (entry in entries) {
            println(entry.toString())
        }
        j = j + 1
    }
}

fun main(): Unit {
    run_result_local()
    run_borrowed_success()
}
"#;
    assert_eq!(run_koven(source), "1\n2\n3\n4\n");
}

#[test]
fn gap_23_temporary_lines_and_list_iteration_with_shared_field_concat() {
    let source = r#"
import koven.text.*

class Value(val text: String)

fun main(): Unit {
    val part = Value("!")
    for (line in "a\nb".lines()) {
        println(line + part.text)
    }
    for (line in listOf("c", "d")) {
        println(line + part.text)
    }
}
"#;
    assert_eq!(run_koven(source), "a!\nb!\nc!\nd!\n");
}

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "koven-v1-codegen-gaps-cli-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.path());
    }
}
