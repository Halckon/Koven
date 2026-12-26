//! Projected reads and writes must preserve their parent storage in both entry paths.
use super::resource_exchange_tests::run_unit;
use crate::native_tests::{boxed_enum_tests::assert_success, emit_link_and_run};

fn assert_projection(source: &str, expected: &[u8]) {
    let output = emit_link_and_run("projection.ko", source, "main");
    assert_success(&output, expected);
    let (output, _) = run_unit(
        &format!("package p\n{source}"),
        "package q\nfun entry(): Unit { p.main() }",
        false,
    );
    assert_success(&output, expected);
}

#[test]
fn map_projection_inout_argument_updates_the_parent_storage() {
    assert_projection(
        r#"
fun write(inout items: MutableMap<String, Int>, own k: String): Unit { items[k] = 9 }
class Store(var items: MutableMap<String, Int>) {
    inout fun first(): Unit { write(&this.items, "x") }
}
fun second(inout s: Store): Unit { write(&s.items, "y") }
fun main(): Unit {
    var s = Store(mutableMapOf())
    s.first()
    second(&s)
    if (s.items.size == 2) println("two")
}
"#,
        b"two\n",
    );
}

#[test]
fn map_projection_updates_field_after_argument_evaluation() {
    assert_projection(
        r#"
class Store(var items: MutableMap<String, Int>) {
    inout fun add(own k: String): Unit { this.items[k] = 9 }
}
fun main(): Unit {
    var s = Store(mutableMapOf())
    s.add("x")
    s.items.put("y", s.items.size)
    if (s.items.size == 2) println("two")
}
"#,
        b"two\n",
    );
}

#[test]
fn map_projection_borrows_the_map_and_key_without_moving_either() {
    assert_projection(
        r#"
class Store(val items: MutableMap<String, Int>) {
    fun has(k: String): Boolean = this.items.contains(k)
}
class Key(val text: String)
fun lookup(s: Store, k: Key): Int = s.items[k.text] ?: 0
fun main(): Unit {
    var ids = mutableMapOf<String, Int>()
    ids["x"] = 9
    val s = Store(ids)
    val k = Key("x".clone())
    if (s.has(k.text) && lookup(s, k) == 9) println("hit")
    if (s.items.contains(k.text)) println("present")
    println(k.text)
}
"#,
        b"hit\npresent\nx\n",
    );
}

#[test]
fn map_projection_element_key_remains_owned_by_the_list() {
    assert_projection(
        r#"
fun main(): Unit {
    var ids = mutableMapOf<String, Int>()
    ids["x"] = 7
    val keys = listOf("x".clone())
    val n = ids[keys[0]] ?: -1
    if (n == 7) println("hit")
    val fresh = ids[(listOf("x".clone())[0])] ?: -1
    if (fresh == 7) println("fresh")
    println(keys[0])
}
"#,
        b"hit\nfresh\nx\n",
    );
}

#[test]
fn string_inout_comparison_releases_reborrow_before_replacement() {
    let source = r#"
fun update(inout last: String, own current: String): Unit {
    if ((last) != current) println("changed")
    if (current == last) println("same")
    last = current
}
fun main(): Unit {
    var value = "old".clone()
    update(&value, "new".clone())
    update(&value, "new".clone())
    println(value)
}
"#;
    assert_projection(source, b"changed\nsame\nnew\n");
}

#[test]
fn string_projection_clones_a_receiver_element_without_consuming_the_list() {
    assert_projection(
        r#"
class Args(val entries: MutableList<String>) {
    fun file(i: Int): String = this.entries[i].clone()
}
fun main(): Unit {
    val args = Args(mutableListOf("x"))
    println(args.file(0))
    println(args.file(0))
}
"#,
        b"x\nx\n",
    );
}
