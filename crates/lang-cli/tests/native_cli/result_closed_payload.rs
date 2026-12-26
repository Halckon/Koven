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

/// SPEC-1382：传播移动句柄本身，不改变 `Rc` 的计数，也不移动 `Box` 的堆内容。
#[test]
fn owned_handles_propagate_on_both_sides_and_release_once() {
    let item = "class Item(val n: Int) { deinit() { println(\"drop item ${this.n}\") } }\nvalue class P(val x: Int)";
    assert_both_native_entries(
        &program(
            item,
            "Rc<Item>",
            "String",
            "Rc<Item>(Item(5))",
            "\"bad\"",
            "payload.value.n",
        ),
        b"source\ncontinued\ndrop item 5\ndrop live\nok 5\nsource\ndrop live\nerr\n",
    );
    assert_both_native_entries(
        &program(
            item,
            "Box<P>",
            "String",
            "Box<P>(P(6))",
            "\"bad\"",
            "payload.value.x",
        ),
        b"source\ncontinued\ndrop live\nok 6\nsource\ndrop live\nerr\n",
    );
    for (error, err, tail) in [
        ("Rc<Item>", "Rc<Item>(Item(7))", "drop item 7\n"),
        ("Box<P>", "Box<P>(P(8))", ""),
    ] {
        let expected =
            format!("source\ncontinued\ndrop live\nok 4\nsource\ndrop live\nerr\n{tail}");
        assert_both_native_entries(
            &program(item, "Int", error, "4", err, "payload"),
            expected.as_bytes(),
        );
    }
}

/// 传播出来的 `Rc` 与原来的共享同一个对象，最后一个持有者释放时才析构。
#[test]
fn a_propagated_rc_shares_its_target() {
    assert_both_native_entries(
        r#"class Item(val n: Int) { deinit() { println("drop item ${this.n}") } }
fun share(rc: Rc<Item>, ok: Boolean): Result<Rc<Item>, String> {
    if (!ok) { return Err("bad") }
    return Ok(rc.share())
}
fun pass(own r: Result<Rc<Item>, String>): Result<Rc<Item>, String> { return Ok(r?) }
fun read(rc: Rc<Item>, ok: Boolean): Result<Int, String> {
    val copy = pass(share(rc, ok))?
    return Ok(copy.value.n)
}
fun main(): Unit {
    val rc = Rc<Item>(Item(2))
    for (i in 0..<2) {
        when (read(rc, i == 0)) {
            is Ok -> println("ok")
            is Err -> println("err")
        }
    }
    println("last ${rc.value.n}")
}
"#,
        b"ok\nerr\nlast 2\ndrop item 2\n",
    );
}

/// `Box` 的内容带析构时，成功侧连续两次传播、错误侧一次传播都只释放一次。
#[test]
fn a_propagated_box_releases_its_content_once() {
    assert_both_native_entries(
        r#"class Item(val n: Int) { deinit() { println("drop ${this.n}") } }
value class Slot(val item: Item)
fun load(ok: Boolean, n: Int): Result<Box<Slot>, String> { if (!ok) { return Err("bad") }
    return Ok(Box<Slot>(Slot(Item(n)))) }
fun relay(ok: Boolean, n: Int): Result<Box<Slot>, String> { val b = load(ok, n)?
    println("relay")
    return Ok(b) }
fun success(ok: Boolean, n: Int): Result<Int, String> { val live = Item(100)
    val b = relay(ok, n)?
    println("have")
    return Ok(n) }
fun fail(ok: Boolean, n: Int): Result<Int, Box<Slot>> { if (ok) { return Ok(n) }
    return Err(Box<Slot>(Slot(Item(n)))) }
fun error(ok: Boolean, n: Int): Result<String, Box<Slot>> { val live = Item(200)
    val value = fail(ok, n)?
    return Ok("v${value}") }
fun main(): Unit { for (i in 0..<2) { val r = success(i == 0, i + 1)
        when (r) { is Ok -> println("ok ${r.success}")
            is Err -> println("err ${r.error}") } }
    for (i in 0..<2) { val r = error(i == 0, i + 3)
        when (r) { is Ok -> println("ok ${r.success}")
            is Err -> println("err") } }
    println("end") }
"#,
        b"relay\nhave\ndrop 1\ndrop 100\nok 1\ndrop 100\nerr bad\ndrop 200\nok v3\ndrop 200\nerr\ndrop 4\nend\n",
    );
}

/// 错误侧的 `Rc`：来源在传播途中释放后，`Err` 独自持有目标；仍有来源时由最后的持有者析构。
#[test]
fn a_propagated_error_rc_keeps_one_count() {
    assert_both_native_entries(
        r#"class Item(val n: Int) { deinit() { println("drop ${this.n}") } }
fun load(ok: Boolean, rc: Rc<Item>): Result<Int, Rc<Item>> { if (ok) { return Ok(1) }
    return Err(rc.share()) }
fun relay(ok: Boolean, rc: Rc<Item>): Result<String, Rc<Item>> { val n = load(ok, rc)?
    return Ok("v${n}") }
fun only(own rc: Rc<Item>): Result<Int, Rc<Item>> { return Ok(load(false, rc)?) }
fun main(): Unit { val rc = Rc<Item>(Item(1))
    for (i in 0..<2) { val r = relay(i == 0, rc)
        when (r) { is Ok -> println("ok ${r.success}")
            is Err -> println("err ${r.error.value.n}") } }
    println("shared ${rc.value.n}")
    val last = only(Rc<Item>(Item(2)))
    println("alone")
    when (last) { is Ok -> println("ok")
        is Err -> println("err ${last.error.value.n}") } }
"#,
        b"ok v1\nerr 1\nshared 1\nalone\nerr 2\ndrop 2\ndrop 1\n",
    );
}

/// 字段、枚举与 `Result` 载荷、判空视图里的 `Box` 都就地借用；读取不移出，也不提前释放。
#[test]
fn a_box_inside_another_owner_is_read_and_lent_in_place() {
    assert_both_native_entries(
        r#"value class P(val x: Int)
class Holder(val item: Box<P>) { deinit() { println("drop holder") } }
enum class E { A(b: Box<P>), B(k: Int) }
fun show(p: P): Int { return p.x * 10 }
fun find(found: Boolean): Box<P>? { if (!found) { return null }
    return Box<P>(P(3)) }
fun load(ok: Boolean): Result<Box<P>, String> { if (!ok) { return Err("bad") }
    return Ok(Box<P>(P(4))) }
fun optional(found: Boolean): Unit { val b = find(found)
    if (b == null) { println("none")
        return }
    println("${b.value.x} ${show(b.value)} ${b.value.x}") }
fun result(ok: Boolean): Unit { val r = load(ok)
    when (r) { is Ok -> println("${r.success.value.x} ${show(r.success.value)}")
        is Err -> println(r.error) } }
fun main(): Unit { val holder = Holder(Box<P>(P(1)))
    println("${holder.item.value.x} ${show(holder.item.value)}")
    val e: E = E.A(Box<P>(P(2)))
    when (e) { is E.A -> println("${e.b.value.x} ${show(e.b.value)}")
        is E.B -> println("${e.k}") }
    optional(true)
    optional(false)
    result(true)
    result(false) }
"#,
        b"1 10\n2 20\n3 30 3\nnone\n4 40\nbad\ndrop holder\n",
    );
}
