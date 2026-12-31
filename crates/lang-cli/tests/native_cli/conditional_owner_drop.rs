//! SPEC-1576（ADR-0053）：只在部分路径移走的资源用隐藏的可空槽在作用域出口按声明逆序条件析构。
use super::element_place_internal_errors::run_single_and_project;
use super::*;

const PRELUDE: &str = r#"class P(var n: Int) {
    deinit() { println("~${n}") }
}

fun eat(own p: P): Unit {
    println("eat ${p.n}")
}
"#;

#[test]
fn conditional_owner_branches_values_loops_and_reassign_drop_once() {
    let source = format!(
        "{PRELUDE}{}",
        r#"
fun case_if(c: Boolean): Unit {
    val p = P(1)
    if (c) { eat(p) }
    println("e")
}

fun case_if_else(c: Boolean): Unit {
    val p = P(2)
    if (c) { eat(p) } else { println("keep") }
    println("e")
}

fun case_when(k: Int): Unit {
    val p = P(3)
    when (k) {
        0 -> eat(p)
        else -> println("keep")
    }
    println("e")
}

fun case_branch_value(c: Boolean): Unit {
    val b = P(4)
    val r = if (c) b else P(5)
    println("r=${r.n}")
}

fun case_elvis(flag: Boolean): Unit {
    val a: P? = if (flag) P(6) else null
    val b = P(7)
    val r = a ?: b
    println("r=${r.n}")
}

fun case_loop_break(): Unit {
    val p = P(8)
    var i = 0
    while (i < 3) {
        if (i == 1) {
            eat(p)
            break
        }
        i += 1
    }
    println("after")
}

fun case_var_reassign(c: Boolean): Unit {
    var p = P(9)
    if (c) { eat(p) }
    p = P(10)
    println("after ${p.n}")
}

fun main(): Unit {
    case_if(true)
    case_if(false)
    case_if_else(true)
    case_if_else(false)
    case_when(0)
    case_when(1)
    case_branch_value(true)
    case_branch_value(false)
    case_elvis(true)
    case_elvis(false)
    case_loop_break()
    case_var_reassign(true)
    case_var_reassign(false)
}
"#
    );
    assert_both_native_entries(
        &source,
        b"eat 1\n~1\ne\ne\n~1\neat 2\n~2\ne\nkeep\ne\n~2\neat 3\n~3\ne\nkeep\ne\n~3\nr=4\n~4\nr=5\n~5\n~4\nr=6\n~6\n~7\nr=7\n~7\neat 8\n~8\nafter\neat 9\n~9\nafter 10\n~10\n~9\nafter 10\n~10\n",
    );
}

#[test]
fn conditional_owner_use_after_merge_is_still_rejected_with_l0131() {
    let source = format!(
        "{PRELUDE}{}",
        r#"
fun f(c: Boolean): Unit {
    val p = P(1)
    if (c) { eat(p) }
    eat(p)
}
fun main(): Unit { f(false) }
"#
    );
    for output in run_single_and_project("check", &source) {
        assert_ne!(output.status.code(), Some(0), "{source}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("L0131"), "{stderr}\n{source}");
    }
}
