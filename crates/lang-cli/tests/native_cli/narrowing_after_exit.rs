//! SPEC-1323/1324：判空证明在 `?: return` 与闭包捕获之后仍可用；MoveOnly 判等的右侧可以提前离开。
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
