//! SPEC-0896：`<T : Equatable>` 上界经真实 project 构建验收：可比较类型实参原生运行，普通 class 报 L0161。
use super::*;

/// 构建并运行，返回 (构建结果, 运行标准输出)。
fn build_and_run(project: &Project, source: &str) -> Vec<u8> {
    let built = project.build(source);
    assert!(built.status.success(), "{built:?}");
    let run = Command::new(project.0.join("program")).output().unwrap();
    assert_eq!(run.status.code(), Some(0), "{run:?}");
    assert!(run.stderr.is_empty(), "{run:?}");
    run.stdout
}

#[test]
fn user_equatable_bound_accepts_equatable_arguments_and_rejects_classes() {
    let project = Project::new();
    let stdout = build_and_run(
        &project,
        "package app\n\
fun <T : Equatable> same(left: T, right: T): Boolean = left == right\n\
value class Point(val x: Int, val y: Int)\n\
fun main(): Unit {\n\
    println(\"${same(1, 1)} ${same(\"a\", \"b\")} ${same(Point(1, 2), Point(1, 2))}\")\n\
}\n",
    );
    assert_eq!(stdout, b"true false true\n");

    let rejected = Project::new().build(
        "package app\n\
fun <T : Equatable> same(left: T, right: T): Boolean = left == right\n\
class Plain(val x: Int)\n\
fun main(): Unit { println(\"${same(Plain(1), Plain(1))}\") }\n",
    );
    assert!(!rejected.status.success(), "{rejected:?}");
    let stderr = String::from_utf8_lossy(&rejected.stderr);
    assert!(stderr.contains("error[L0161]"), "{stderr}");
    assert!(stderr.contains("Equatable"), "{stderr}");
}
