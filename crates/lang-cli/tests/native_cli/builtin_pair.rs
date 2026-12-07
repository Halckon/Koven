use std::{ffi::OsStr, fs};

use super::{TestDirectory, assert_both_native_entries, run};

#[test]
fn standard_pair_and_to_agree_with_ordinary_value_construction() {
    assert_both_native_entries(
        r#"fun left(): String {
    println("left")
    return "owned".clone()
}
fun right(): Long {
    println("right")
    return 4294967297L
}
fun main(): Unit {
    val direct = Pair(1, 2)
    if (direct.first != 1 || direct.second != 2) { error("constructor") }
    val inferred = 1 + 2 to 3 + 4 to true
    val numbers = inferred.first
    if (!inferred.second || numbers.first != 3 || numbers.second != 7) { error("precedence") }
    val expected: Pair<Long, Boolean> = 41 to true
    if (expected.first != 41L) { error("context") }
    val (first, second) = left() to right()
    if (second != 4294967297L) { error("wide field") }
    println(first)
}
"#,
        b"left\nright\nowned\n",
    );
}

#[test]
fn standard_to_keeps_its_pair_identity_under_constructor_shadowing() {
    assert_both_native_entries(
        r#"value class Pair(val mine: Int)
fun main(): Unit {
    val local = Pair(9)
    val canonical = 1 to 2
    if (local.mine != 9 || canonical.first != 1 || canonical.second != 2) {
        error("pair identity")
    }
    println("shadow")
}
"#,
        b"shadow\n",
    );
}

#[test]
fn standard_to_keeps_the_constructor_cleanup_on_an_operand_return() {
    assert_both_native_entries(
        r#"fun left(): String {
    println("left")
    return "kept".clone()
}
fun test(stop: Boolean): Unit {
    val (first, second) =
        left() to (if (stop) { println("return"); return } else { 7 })
    if (second != 7) { error("right payload") }
    println(first)
}
fun main(): Unit {
    test(true)
    test(false)
}
"#,
        b"left\nreturn\nleft\nkept\n",
    );
}

#[test]
fn standard_pair_keeps_the_ownership_and_package_diagnostics() {
    for (relative_path, text, code) in [
        (
            "src/main.ko",
            "fun reject(value: String): Pair<String, Int> = value to 1",
            "L0133",
        ),
        (
            "src/koven/core/main.ko",
            "package koven.core\nvalue class Pair(val different: Boolean)",
            "L0147",
        ),
    ] {
        let directory = TestDirectory::create();
        let source = directory.join(relative_path);
        let source_root = directory.join("src");
        fs::create_dir_all(source.parent().unwrap()).unwrap();
        let manifest = directory.join("project.toml");
        fs::write(
            &manifest,
            "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"pair-check\"\nsource-roots = [\"src\"]\n",
        )
        .unwrap();
        fs::write(&source, text).unwrap();
        for output in [
            run([
                OsStr::new("check"),
                source.as_os_str(),
                OsStr::new("--source-root"),
                source_root.as_os_str(),
            ]),
            run([
                OsStr::new("check"),
                OsStr::new("--project"),
                manifest.as_os_str(),
            ]),
        ] {
            assert_eq!(output.status.code(), Some(1), "{output:?}");
            assert!(output.stdout.is_empty(), "{output:?}");
            let diagnostics = String::from_utf8(output.stderr).unwrap();
            assert!(
                diagnostics.contains(&format!("error[{code}]")),
                "{diagnostics}"
            );
        }
    }
}
