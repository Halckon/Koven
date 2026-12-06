//! SPEC-0887：Guide v0.63 同步的 Box 访问面（Guide 11）与 `is E.Case` 类型实参推断（Guide 06）。
//! 这些行为已由既有实现交付，本文件把 Guide 新写明的边界固定为回归：只读投影、消费拆箱与
//! 无实参 case 测试从 subject 取实参、显式实参必须与 subject 一致。
use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};

/// `check` 单文件，返回 (退出码, stderr)。
fn check(text: &str) -> (Option<i32>, String) {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(&source, text).unwrap();
    let output = run([OsStr::new("check"), source.as_os_str()]);
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn box_value_is_read_only_projection_and_unbox_consumes_the_box() {
    assert_both_native_entries(
        r#"
value class Cell(val n: Int)

fun main(): Unit {
    val boxed = Box(Cell(7))
    val seen: Cell = boxed.value
    val back: Cell = boxed.unbox()
    if (seen.n == 7 && back.n == 7) { println("box ok") }
}
"#,
        b"box ok\n",
    );
    let (code, stderr) = check(
        "value class Cell(val n: Int)\nfun main(): Unit {\n    var boxed = Box(Cell(7))\n    boxed.value = Cell(8)\n}\n",
    );
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("error[L0134]"), "{stderr}");
    let (code, stderr) = check(
        "value class Cell(val n: Int)\nfun bump(inout c: Cell): Unit {}\nfun main(): Unit {\n    var boxed = Box(Cell(7))\n    bump(&boxed.value)\n}\n",
    );
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("error[L0134]"), "{stderr}");
    let (code, stderr) = check(
        "value class Cell(val n: Int)\nfun main(): Unit {\n    val boxed = Box(Cell(7))\n    val a = boxed.unbox()\n    val b = boxed.value\n}\n",
    );
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("error[L0131]"), "{stderr}");
}

#[test]
fn case_test_infers_type_arguments_from_subject() {
    assert_both_native_entries(
        r#"
fun main(): Unit {
    val r: Result<Int, String> = Ok(1)
    if (r is Ok) { println("inferred ${r.success}") }
    if (r is Ok<Int, String>) { println("explicit") }
}
"#,
        b"inferred 1\nexplicit\n",
    );
    let (code, stderr) = check(
        "fun main(): Unit {\n    val r: Result<Int, String> = Ok(1)\n    if (r is Ok<Long, String>) { println(\"x\") }\n}\n",
    );
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("error[L0106]"), "{stderr}");
}
