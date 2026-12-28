//! SPEC-1397：容器判等只借用两侧，具名值与临时值各自恰好释放一次。
use super::boxed_enum_tests::{assert_success, lower_to_llvm, run_counted_allocations};

#[test]
fn native_container_equality_releases_named_and_temporary_operands_once() {
    let source = r#"
value class Name(val text: String)
value class Row(val items: List<String>)
enum class Choice { Many(items: Array<String>), None }
fun text(value: String): String = value.clone()
fun make(value: String): List<String> = listOf(text(value))
fun early(stop: Boolean): Boolean = make("a") == (if (stop) return false else make("a"))
fun entry(): Unit {
    val first = make("a")
    if (first != make("a") || make("b") == first) { error("temporary") }
    if (make("a") != make("a")) { error("temporaries") }
    if (early(true) || !early(false)) { error("early exit") }
    if (Row(make("a")) != Row(make("a"))) { error("value class") }
    if (Choice.Many(arrayOf(text("a"))) == Choice.None) { error("payload") }
    if (Box(Name(text("a"))) != Box(Name(text("a")))) { error("box") }
    println("container equality")
}
"#;
    let llvm = lower_to_llvm("container_equality_drops.ko", source);
    // `make` 十次（first、2、2、1、2、2）各分配缓冲区与一个 String；数组载荷两次；两个 Box 各两次。
    let run = run_counted_allocations(&llvm, 26);
    assert_success(&run, b"container equality\n");
}

#[test]
fn native_container_equality_shares_one_helper_per_type() {
    let source = r#"
value class Row(val left: List<Int>, val right: List<Int>)
fun entry(): Unit {
    val rows = listOf(Row(listOf(1), listOf(2)))
    if (rows != listOf(Row(listOf(1), listOf(2))) || rows == listOf<Row>()) { error("rows") }
    println("rows")
}
"#;
    let llvm = lower_to_llvm("container_equality_helpers.ko", source);
    // 元素比较按类型共享：`List<Row>` 与 `List<Int>` 各一个，不随字段或比较次数增加。
    let helpers = llvm
        .lines()
        .filter(|line| line.starts_with("define ") && line.contains("@koven.value.equal."))
        .count();
    assert_eq!(helpers, 2, "{llvm}");
}
