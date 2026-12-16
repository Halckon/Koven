//! SPEC-0945：在 `is Ok` / `is Err` 分支里直接对 `Result` 的活动 `String?` 载荷判空。
//!
//! 回归点：`l.success == null` 走 nullable String 的字段借用判空路径，接收者是 owned 局部
//! `Result` 的活动 case，而不是 class 字段；修复前 Refine 构建报 `MissingFact`。
use super::*;

/// 用户报告的最小复现；`{k}` 决定载荷是否为 null。
fn minimal(k: i32) -> String {
    format!(
        r#"fun line(k: Int): Result<String?, String> {{ if (k == 0) {{ return Ok(null) }}; return Ok("x") }}
fun main(): Unit {{ val l = line({k}); when (l) {{ is Ok -> {{ if (l.success == null) {{ println("eof") }} else {{ println("line") }} }}; is Err -> println("err") }} }}
"#
    )
}

/// 同类形态：`!= null`、判空后的分支再按值读取载荷、`Err` 侧的 `String?` 载荷。
const COMPANIONS: &str = r#"fun line(k: Int): Result<String?, String> {
    if (k == 0) { return Ok(null) }
    return Ok("x${k}")
}
fun fail(k: Int): Result<Int, String?> {
    if (k == 0) { return Err(null) }
    return Err("bad${k}")
}
fun echo(k: Int): Unit {
    val l = line(k)
    when (l) {
        is Ok -> {
            if (l.success != null) {
                val t = l.success
                if (t != null) { println(t) }
            } else {
                println("none")
            }
        }
        is Err -> println("err")
    }
}
fun report(k: Int): Unit {
    val f = fail(k)
    when (f) {
        is Ok -> println("ok")
        is Err -> {
            if (f.error == null) {
                println("no msg")
            } else {
                val e = f.error
                if (e != null) { println("msg ${e}") }
            }
        }
    }
}
fun main(): Unit {
    echo(0)
    echo(2)
    report(0)
    report(3)
}
"#;

/// 单文件 `build` 与 `package app` 项目 `build` 两个入口都以 0 退出且 stdout 逐字节相等。
fn assert_single_and_package_project(program: &str, stdout: &[u8]) {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(&source, program).expect("source write");
    let single = directory.join("single");
    let built = build(source.as_os_str(), "main", single.as_os_str());
    assert_eq!(built.status.code(), Some(0), "single: {built:?}");

    let root = directory.join("project");
    fs::create_dir_all(root.join("src/app")).expect("project source root");
    fs::write(
        root.join("src/app/Main.ko"),
        format!("package app\n{program}"),
    )
    .expect("project source write");
    let manifest = root.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n\n[project]\nlanguage-version = \"1\"\nname = \"nullable-payload\"\nsource-roots = [\"src\"]\n",
    )
    .expect("project manifest write");
    let project = directory.join("project-exe");
    let built = run([
        OsStr::new("build"),
        OsStr::new("--project"),
        manifest.as_os_str(),
        OsStr::new("--entry"),
        OsStr::new("app.main"),
        OsStr::new("-o"),
        project.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "project: {built:?}");

    for executable in [single, project] {
        let output = Command::new(&executable).output().expect("run executable");
        assert_eq!(output.status.code(), Some(0), "{executable:?}: {output:?}");
        assert_eq!(output.stdout, stdout, "{executable:?}: {output:?}");
        assert!(output.stderr.is_empty(), "{executable:?}: {output:?}");
    }
}

#[test]
fn ok_nullable_string_payload_null_test_selects_both_branches() {
    assert_single_and_package_project(&minimal(0), b"eof\n");
    assert_single_and_package_project(&minimal(1), b"line\n");
}

#[test]
fn nullable_string_payload_not_null_and_err_side_keep_the_payload_readable() {
    assert_single_and_package_project(COMPANIONS, b"none\nx2\nno msg\nmsg bad3\n");
}
