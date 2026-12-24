//! 资源变量重新赋值时，右侧里的 `?` 提前离开函数。
use super::assert_both_native_entries;

/// 旧值在提前返回时析构一次；完成赋值时先析构旧值。此前所有权规划在这里不终止。
#[test]
fn a_propagating_replacement_drops_the_old_value_once() {
    assert_both_native_entries(
        r#"class Token(val id: Int) { deinit() { println("free ${this.id}") } }
fun check(n: Int): Result<Int, String> { if (n > 2) { return Err("big") }
    return Ok(n) }
fun run(n: Int): Result<Int, String> {
    var held = Token(8)
    held = Token(check(n)?)
    println("held ${held.id}")
    return Ok(n) }
fun show(r: Result<Int, String>): Unit { when (r) { is Ok -> println("ok")
    is Err -> println(r.error) } }
fun main(): Unit {
    show(run(1))
    show(run(5))
}
"#,
        b"free 8\nheld 1\nfree 1\nok\nfree 8\nbig\n",
    );
}
