//! SPEC-0900：`<T : Comparable>` 上界。整数类型实参原生运行；`Char`/浮点按 Guide 03 通过前端
//! 检查（其原生运行由 SPEC-0962 的 `native_cli/comparable_scalar_text.rs` 覆盖）；不可排序的类型实参报
//! L0161，未约束的 `T` 不能使用 `<`。
use super::*;

/// 构建并运行，返回运行标准输出。
fn build_and_run(project: &Project, source: &str) -> Vec<u8> {
    let built = project.build(source);
    assert!(built.status.success(), "{built:?}");
    let run = Command::new(project.0.join("program")).output().unwrap();
    assert_eq!(run.status.code(), Some(0), "{run:?}");
    assert!(run.stderr.is_empty(), "{run:?}");
    run.stdout
}

/// 只跑前端检查（`kovenc check --project`）。
fn check(source: &str) -> std::process::Output {
    let project = Project::new();
    fs::write(project.0.join("src/app/Main.ko"), source).unwrap();
    Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .arg("check")
        .arg("--project")
        .arg(project.0.join("project.toml"))
        .output()
        .unwrap()
}

/// 断言构建失败并报出指定诊断码，且消息提到 `mention`。
fn assert_rejected(source: &str, code: &str, mention: &str) {
    let rejected = Project::new().build(source);
    assert!(!rejected.status.success(), "{rejected:?}");
    let stderr = String::from_utf8_lossy(&rejected.stderr);
    assert!(stderr.contains(&format!("error[{code}]")), "{stderr}");
    assert!(stderr.contains(mention), "{stderr}");
}

const IS_BEFORE: &str =
    "package app\nfun <T : Comparable> isBefore(left: T, right: T): Boolean = left < right\n";

#[test]
fn user_comparable_bound_orders_integer_arguments_natively() {
    let project = Project::new();
    let stdout = build_and_run(
        &project,
        "package app\n\
fun <T : Comparable> isBefore(left: T, right: T): Boolean = left < right\n\
fun <T : Comparable> ordered(a: T, b: T, c: T): Boolean = a <= b && b <= c\n\
fun <T : Comparable> countAbove(limit: T, values: List<T>): Int {\n\
    var count = 0\n\
    for (value in values) { if (value > limit) { count = count + 1 } }\n\
    return count\n\
}\n\
fun main(): Unit {\n\
    val big: Long = 5000000000L\n\
    println(\"${isBefore(3, 7)} ${isBefore(big, 1L)} ${ordered(1, 2, 2)} ${ordered(3, 2, 1)}\")\n\
    println(\"${countAbove(2, listOf(1, 3, 5))}\")\n\
}\n",
    );
    assert_eq!(stdout, b"true false true false\n2\n");
}

#[test]
fn user_comparable_bound_admits_char_and_floating_arguments_in_the_frontend() {
    let checked = check(&format!(
        "{IS_BEFORE}fun main(): Unit {{\n\
    println(\"${{isBefore('a', 'z')}} ${{isBefore(2.5, 1.0)}} ${{isBefore(1.5f, 2.5f)}}\")\n}}\n"
    ));
    assert_eq!(checked.status.code(), Some(0), "{checked:?}");
}

#[test]
fn user_comparable_bound_rejects_types_without_ordering() {
    assert_rejected(
        &format!(
            "{IS_BEFORE}value class Point(val x: Int)\n\
fun main(): Unit {{ println(\"${{isBefore(Point(1), Point(2))}}\") }}\n"
        ),
        "L0161",
        "Comparable",
    );
    assert_rejected(
        &format!("{IS_BEFORE}fun main(): Unit {{ println(\"${{isBefore(true, false)}}\") }}\n"),
        "L0161",
        "Comparable",
    );
    assert_rejected(
        "package app\n\
fun <T : Equatable> isBefore(left: T, right: T): Boolean = left < right\n\
fun main(): Unit { println(\"${isBefore(1, 2)}\") }\n",
        "L0085",
        "operator",
    );
}
