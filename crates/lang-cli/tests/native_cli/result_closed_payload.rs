//! SPEC-1319 (N08)：`?` 传播任意闭合自有载荷，两侧析构各发生一次。
use super::assert_both_native_entries;

/// `declarations` 提供载荷类型；每例都让局部 `live` 跨过 `?`，以便核对失败边清理顺序。
fn program(
    declarations: &str,
    success: &str,
    error: &str,
    ok: &str,
    err: &str,
    used: &str,
) -> String {
    format!(
        r#"class Live(val label: String) {{ deinit() {{ println("drop ${{this.label}}") }} }}
{declarations}
fun source(ok: Boolean): Result<{success}, {error}> {{
    println("source")
    if (!ok) {{ return Err({err}) }}
    return Ok({ok})
}}
fun forward(ok: Boolean): Result<Int, {error}> {{
    val live = Live("live")
    val payload = source(ok)?
    println("continued")
    return Ok({used})
}}
fun show(own result: Result<Int, {error}>): Unit {{
    when (result) {{
        is Ok -> println("ok ${{result.success}}")
        is Err -> println("err")
    }}
}}
fun main(): Unit {{
    show(forward(true))
    show(forward(false))
}}
"#
    )
}

#[test]
fn closed_success_payloads_propagate_and_clean_up_once() {
    let holder = "class Item(val n: Int) { deinit() { println(\"drop item ${this.n}\") } }\nclass Holder<T>(val value: T)\nvalue class Cell<T>(val value: T)";
    for (success, ok, used, continued) in [
        (
            "Map<String, Int>",
            "mapOf(\"a\" to 1)",
            "payload.size",
            "ok 1",
        ),
        ("Cell<Int>", "Cell(3)", "payload.value", "ok 3"),
        ("Holder<Int>", "Holder(4)", "payload.value", "ok 4"),
        (
            "List<Int>?",
            "listOf(1)",
            "if (payload == null) { 0 } else { 1 }",
            "ok 1",
        ),
    ] {
        let expected =
            format!("source\ncontinued\ndrop live\n{continued}\nsource\ndrop live\nerr\n");
        assert_both_native_entries(
            &program(holder, success, "String", ok, "\"bad\"", used),
            expected.as_bytes(),
        );
    }
    // MoveOnly 载荷在本地晚于 `live` 声明，成功边先析构载荷再析构 `live`。
    assert_both_native_entries(
        &program(
            holder,
            "Holder<Item>",
            "String",
            "Holder(Item(5))",
            "\"bad\"",
            "payload.value.n",
        ),
        b"source\ncontinued\ndrop item 5\ndrop live\nok 5\nsource\ndrop live\nerr\n",
    );
}

#[test]
fn closed_error_payloads_move_to_the_caller_and_clean_up_once() {
    let holder = "class Item(val n: Int) { deinit() { println(\"drop item ${this.n}\") } }\nclass Holder<T>(val value: T)";
    for (error, err, tail) in [
        ("String?", "null", ""),
        ("List<String>", "listOf(\"q\")", ""),
        ("Map<String, Int>", "mapOf(\"q\" to 1)", ""),
        ("Holder<Item>", "Holder(Item(7))", "drop item 7\n"),
    ] {
        let expected =
            format!("source\ncontinued\ndrop live\nok 4\nsource\ndrop live\nerr\n{tail}");
        assert_both_native_entries(
            &program(holder, "Int", error, "4", err, "payload"),
            expected.as_bytes(),
        );
    }
}
