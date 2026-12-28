//! SPEC-1430：复合赋值与普通赋值一样得到 `Unit`，因此可作 lambda 的尾 expression。
use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};

/// 五种运算符与宽度不同的标量在 `forEach` 尾部更新捕获变量。
#[test]
fn compound_assignment_ends_a_callback() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
fun twice(f: () -> Unit): Unit { f(); f() }
fun main(): Unit {
    val xs = listOf(1, 2, 3)
    var t = 0
    xs.forEach { t += it }
    println("${t}")
    xs.forEach { x -> t -= x }
    println("${t}")
    var p = 1L
    xs.forEach { p *= it.toLong() }
    println("${p}")
    var d = 60
    xs.forEach { d /= it }
    println("${d}")
    xs.forEach { d %= 4 }
    println("${d}")
    var f = 0.5
    xs.forEach { f += 1.0 }
    println("${f}")
    twice { t += 2 }
    println("${t}")
}
"#,
        b"6\n0\n6\n10\n2\n3.5\n4\n",
    );
}

/// `map` 与 `fold` 的回调体内同样可用；分支尾部也按 `Unit` 处理。
#[test]
fn compound_assignment_is_unit_in_other_value_positions() {
    assert_both_native_entries(
        r#"import koven.algorithms.*
fun main(): Unit {
    val xs = listOf(1, 2, 3)
    var t = 0
    val us = xs.map { x -> t += x }
    println("${us.size} ${t}")
    val s = xs.fold(0) { a, x ->
        t += x
        a + x
    }
    println("${s} ${t}")
    xs.forEach { if (it > 1) { t += it } else { t -= 1 } }
    println("${t}")
}
"#,
        b"3 6\n6 12\n16\n",
    );
}

/// 结果是 `Unit` 不放宽其余规则：类型、只读捕获与所需返回类型仍逐项检查。
#[test]
fn compound_assignment_keeps_operand_rules() {
    let directory = TestDirectory::create();
    let source = directory.join("boundary.ko");
    for (body, expected) in [
        (
            "val xs = listOf(1L); var t = 0; xs.forEach { t += it }",
            "L0084",
        ),
        (
            "val xs = listOf(1); val t = 0; xs.forEach { t += it }",
            "L0134",
        ),
        (
            "val xs = listOf(1); var t = 0; val s = xs.fold(0) { a, x -> t += x }",
            "L0084",
        ),
    ] {
        fs::write(
            &source,
            format!("import koven.algorithms.*\nfun main(): Unit {{ {body} }}\n"),
        )
        .unwrap();
        let output = run([OsStr::new("check"), source.as_os_str()]);
        assert_eq!(output.status.code(), Some(1), "{body}\n{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(expected),
            "{body}\n{output:?}"
        );
    }
}
