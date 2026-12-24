//! SPEC-1323/1324/1325：判空证明在 `?: return` 与闭包捕获之后仍可用；MoveOnly 判等的右侧可以
//! 提前离开；循环前已不再使用的值只在离开循环时析构一次。
use super::{TestDirectory, assert_both_native_entries, run};
use std::{ffi::OsStr, fs};

/// 右侧必定离开时，继续执行就证明左侧变量非空；重新赋值后不得沿用旧载荷。
#[test]
fn leaving_elvis_narrows_the_original_binding() {
    assert_both_native_entries(
        r#"fun twice(value: Int?): Int {
    val held = value ?: return 0
    return value + held
}
fun reset(value: Int?): Int {
    var current = value
    val held = current ?: return 0
    current = null
    return if (current == null) held else 9
}
fun main(): Unit {
    println("${twice(3)} ${twice(null)} ${reset(4)}")
    for (index in 0..<3) {
        val item: Int? = if (index == 1) null else index + 1
        val held = item ?: continue
        println("${item + held}")
    }
}
"#,
        b"6 0 4\n2\n6\n",
    );
}

/// 闭包体没有自己的判空边，但外层证明仍成立；闭包内自行判空时不受影响。
#[test]
fn borrowed_callbacks_read_captures_narrowed_outside() {
    assert_both_native_entries(
        r#"import koven.algorithms.map
fun shift(values: List<Int>, offset: Int?): Int {
    if (offset == null) { return 0 }
    val moved = values.map { it + offset * offset }
    return moved[0]
}
fun inside(values: List<Int>, offset: Int?): Int {
    val moved = values.map { if (offset != null) it + offset else it }
    return moved[0]
}
fun main(): Unit {
    val values = listOf(1, 2)
    println("${shift(values, 3)} ${shift(values, null)}")
    println("${inside(values, 3)} ${inside(values, null)}")
}
"#,
        b"10 0\n4 1\n",
    );
}

#[test]
fn elvis_call_arguments_accept_signed_literals_and_arithmetic() {
    assert_both_native_entries(
        r#"fun positive(value: Int): Int? = if (value > 0) value else null
fun main(): Unit {
    val step = 1
    println("${positive(1 + 2) ?: 0} ${positive(-7) ?: 0} ${positive(step + 2) ?: 0}")
}
"#,
        b"3 0 3\n",
    );
}

/// 左侧无论是临时值还是局部，都由右侧的 `return`、`break` 或 `?` 出口析构一次。
#[test]
fn move_only_equality_operands_can_leave_early() {
    assert_both_native_entries(
        r#"value class Label(val text: String)
enum class Mark { Named(text: String), Empty }
fun temporary(keep: Boolean): Boolean {
    val same = Label("a" + "b") == Label(if (keep) "ab" else return false)
    return same
}
fun local(keep: Boolean): Boolean {
    val label = Label("a" + "b")
    val same = label == Label(if (keep) "ab" else return false)
    return same
}
fun grouped(keep: Boolean): Boolean {
    val label = Label("a" + "b")
    val same = (label) == Label("ab") && (Label("a" + "b")) == (Label(if (keep) "ab" else return false))
    return same
}
fun marks(keep: Boolean): Boolean {
    val same = Mark.Named("a" + "b") == Mark.Named(if (keep) "ab" else return false)
    return same
}
fun source(keep: Boolean): Result<Label, Int> = if (keep) Ok(Label("ab")) else Err(1)
fun propagated(keep: Boolean): Result<Boolean, Int> {
    val label = Label("a" + "b")
    return Ok(label == source(keep)?)
}
fun main(): Unit {
    println("${temporary(true)} ${temporary(false)}")
    println("${local(true)} ${local(false)}")
    println("${grouped(true)} ${grouped(false)}")
    println("${marks(true)} ${marks(false)}")
    val label = Label("a" + "b")
    for (index in 0..<3) {
        val same = label == Label(if (index < 1) "ab" else break)
        println("${same}")
    }
    println("${label.text}")
    when (propagated(false)) {
        is Ok -> println("ok")
        is Err -> println("err")
    }
}
"#,
        b"true false\ntrue false\ntrue false\ntrue false\ntrue\nab\nerr\n",
    );
}

/// 左侧借用持续到右侧求值结束，右侧不能把它移走。
#[test]
fn move_only_equality_keeps_the_left_operand_borrowed() {
    let directory = TestDirectory::create();
    let path = directory.join("main.ko");
    fs::write(
        &path,
        "value class Label(val text: String)\nfun pass(own label: Label): Label = label\nfun main(): Unit {\n    val label = Label(\"a\" + \"b\")\n    println(\"${label == pass(label)}\")\n}\n",
    )
    .unwrap();
    let output = run([OsStr::new("check"), path.as_os_str()]);
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_ne!(output.status.code(), Some(0), "{text}");
    assert!(text.contains("L0135"), "{text}");
}

/// `items` 只在另一支使用。循环体内的分支出口若析构它，下一轮就会再析构一次。
#[test]
fn values_unused_by_a_loop_are_dropped_once_when_it_ends() {
    assert_both_native_entries(
        r#"class Token(val name: String) { deinit() { println("drop ${this.name}") } }
fun counted(first: Boolean): Unit {
    val items: MutableList<Int> = mutableListOf(1)
    if (first) {
        for (item in items) { println("${item}") }
    } else {
        var index = 0
        loop {
            index = index + 1
            if (index > 2) { break }
            println("loop ${index}")
        }
    }
}
fun nested(first: Boolean): Unit {
    val text = "a" + "b"
    if (first) { println(text) } else {
        for (outer in 0..<2) {
            for (inner in 0..<2) {
                if (inner == 0) { continue }
                println("${outer}${inner}")
            }
        }
    }
}
fun leaving(first: Boolean): Int {
    val token = Token("t")
    if (first) { println(token.name) } else {
        for (index in 0..<3) { if (index == 1) { return index } }
    }
    return 9
}
fun main(): Unit {
    counted(false)
    counted(true)
    nested(false)
    nested(true)
    println("${leaving(false)}")
    println("${leaving(true)}")
}
"#,
        b"loop 1\nloop 2\n1\n01\n11\nab\ndrop t\n1\nt\ndrop t\n9\n",
    );
}

/// SPEC-1318：回退分支里的最后一次借用不能让跳过它的那条路径漏掉析构。
#[test]
fn values_last_used_by_an_elvis_fallback_are_dropped_on_both_paths() {
    assert_both_native_entries(
        r#"fun found(present: Boolean): Int? {
    if (present) { return 3 }
    return null
}
fun known(present: Boolean): Boolean? {
    if (present) { return false }
    return null
}
fun choice(present: Boolean): Int {
    val text = "a" + "b"
    return found(present) ?: (if (text == "ab") 5 else 7)
}
fun comparison(present: Boolean): Boolean {
    val text = "a" + "b"
    return known(present) ?: (text == "ab")
}
fun early(inside: Boolean): Int {
    val text = "a" + "b"
    if (inside) {
        val value = found(false) ?: (if (inside) 5 else 7)
        return value
    }
    println(text)
    return 9
}
fun main(): Unit {
    println("${choice(true)} ${choice(false)}")
    println("${comparison(true)} ${comparison(false)}")
    println("${early(true)} ${early(false)}")
}
"#,
        b"3 5\nfalse true\nab\n5 9\n",
    );
}

/// 内层 `for` 的 `break` 仍在外层循环体内，不能替外层析构它从未提到的值。
#[test]
fn breaking_an_inner_for_keeps_outer_values_for_the_enclosing_exit() {
    assert_both_native_entries(
        r#"fun text(id: Int): String = "s${id}"
fun first_element(first: Boolean): Unit {
    val value = text(1)
    if (first) { println(value) } else {
        for (outer in 0..<3) {
            for (inner in 0..<2) { println("j${inner}"); break }
            return
        }
    }
}
fun repeated(first: Boolean): Unit {
    val value = text(2)
    if (first) { println(value) } else {
        for (outer in 0..<2) {
            for (inner in 0..<3) {
                if (inner == 1) { break }
                println("${outer}${inner}")
            }
        }
    }
    println("end")
}
fun main(): Unit {
    first_element(false)
    first_element(true)
    repeated(false)
    repeated(true)
}
"#,
        b"j0\ns1\n00\n10\nend\ns2\nend\n",
    );
}

/// 判等右侧整体发散时没有比较可做，但左侧已经求值的临时值仍要在出口析构。
#[test]
fn move_only_equality_with_a_diverging_right_side_cleans_the_left() {
    assert_both_native_entries(
        r#"value class Label(val text: String)
enum class Mark { Named(text: String), Empty }
fun make(): Label = Label("a" + "b")
fun temporary(): Int {
    val same = make() == return 7
    return 1
}
fun owned(own label: Label): Int {
    val same = label != return 8
    return 1
}
fun mark(): Int {
    if (Mark.Named("a" + "b") == return 9) { return 2 }
    return 1
}
fun looped(): Int {
    while (true) { val same = make() == break }
    return 10
}
fun main(): Unit { println("${temporary()} ${owned(make())} ${mark()} ${looped()}") }
"#,
        b"7 8 9 10\n",
    );
}
