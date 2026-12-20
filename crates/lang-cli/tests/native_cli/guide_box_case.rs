//! SPEC-0887：Guide v0.63 同步的 Box 访问面（Guide 11）与 `is E.Case` 类型实参推断（Guide 06）。
//! 这些行为已由既有实现交付，本文件把 Guide 新写明的边界固定为回归：只读投影、消费拆箱与
//! 无实参 case 测试从 subject 取实参、显式实参必须与 subject 一致。
use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};

/// `check` 单文件，返回 (退出码, stderr)。
fn check(text: &str) -> (Option<i32>, String) {
    let directory = TestDirectory::create();
    let source = directory.join("main.ko");
    fs::write(&source, text).unwrap();
    let output = run([OsStr::new("check"), source.as_os_str()]);
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn box_value_is_read_only_projection_and_unbox_consumes_the_box() {
    assert_both_native_entries(
        r#"
value class Cell(val n: Int)

fun main(): Unit {
    val boxed = Box(Cell(7))
    val seen: Cell = boxed.value
    val back: Cell = boxed.unbox()
    if (seen.n == 7 && back.n == 7) { println("box ok") }
}
"#,
        b"box ok\n",
    );
    let (code, stderr) = check(
        "value class Cell(val n: Int)\nfun main(): Unit {\n    var boxed = Box(Cell(7))\n    boxed.value = Cell(8)\n}\n",
    );
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("error[L0134]"), "{stderr}");
    let (code, stderr) = check(
        "value class Cell(val n: Int)\nfun bump(inout c: Cell): Unit {}\nfun main(): Unit {\n    var boxed = Box(Cell(7))\n    bump(&boxed.value)\n}\n",
    );
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("error[L0134]"), "{stderr}");
    let (code, stderr) = check(
        "value class Cell(val n: Int)\nfun main(): Unit {\n    val boxed = Box(Cell(7))\n    val a = boxed.unbox()\n    val b = boxed.value\n}\n",
    );
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("error[L0131]"), "{stderr}");
}

/// 未移动的 Box 可反复借出同一字段，读取结束后仍能拆箱。
#[test]
fn box_payload_field_can_be_read_before_unbox() {
    assert_both_native_entries(
        r#"value class Cell(val n: Int)
fun read(boxed: Box<Cell>): Int = boxed.value.n
fun main() {
    val boxed = Box(Cell(7))
    val n = boxed.value.n
    val m = read(boxed)
    val cell = boxed.unbox()
    println("${n} ${m} ${cell.n}")
}
"#,
        b"7 7 7\n",
    );
}

/// 只复制可空字段，区分存在的零与空值，回退只在空边执行。
#[test]
fn box_payload_field_preserves_zero_and_distinguishes_absence() {
    assert_both_native_entries(
        r#"value class Item(val score: Int?)
fun read(boxed: Box<Item>): Int? = (boxed).value.score
fun fallback(): Int { println("fallback"); return -1 }
fun main() {
    val boxed = Box(Item(0))
    val result = read(boxed)
    println("${result ?: -1}")
    println("${(boxed.value).score ?: fallback()}")
    val item = boxed.unbox()
    val n = item.score
    println("${n ?: -1}")
    val empty = Box(Item(null))
    println("${empty.value.score ?: fallback()}")
    println("done")
}
"#,
        b"0\n0\n0\nfallback\n-1\ndone\n",
    );
}

/// 载荷整体不可复制时也只读取标量字段，保留相邻资源到拆箱后的局部析构。
#[test]
fn box_payload_field_keeps_the_resource_until_its_owner_drops() {
    assert_both_native_entries(
        r#"class Guard { deinit() { println("drop guard") } }
value class Item(val score: Int, val guard: Guard)
fun read(boxed: Box<Item>): Int = boxed.value.score
fun main() {
    val boxed = Box(Item(0, Guard()))
    println("${read(boxed)}")
    val n = boxed.value.score
    println("${n}")
    val item = boxed.unbox()
    val x = item.score
    println("${x}")
    println("done")
}
"#,
        b"0\n0\n0\ndone\ndrop guard\n",
    );
}

/// 可空字段与资源共存时，Elvis 复制字段，保留载荷供后续拆箱。
#[test]
fn box_payload_field_elvis_preserves_move_only_siblings() {
    assert_both_native_entries(
        r#"class Guard { deinit() { println("drop guard") } }
value class Item(val score: Int?, val guard: Guard)
fun points(boxed: Box<Item>): Int = boxed.value.score ?: -1
fun last(own boxed: Box<Item>): Int = (((boxed)).value).score ?: -3
fun main() {
    val some = Box(Item(0, Guard()))
    val none = Box(Item(null, Guard()))
    println("${points(some)} ${points(none)}")
    println("${some.value.score ?: -2} ${none.value.score ?: -2}")
    val item = some.unbox()
    val result = last(none)
    println("${result}")
    println("done")
}
"#,
        b"0 -1\n0 -2\ndrop guard\n-3\ndone\ndrop guard\n",
    );
}

/// 按空值分支借用 Box 载荷里的普通类，读取不移出该字段。
#[test]
fn box_payload_field_lends_nullable_class_for_safe_member() {
    assert_both_native_entries(
        r#"class User(val score: Int) { deinit() { println("drop user") } }
value class Holder(val user: User?)
fun points(boxed: Box<Holder>): Int = boxed.value.user?.score ?: -1
fun main() {
    val some = Box(Holder(User(7)))
    val none = Box(Holder(null))
    println("${points(some)}")
    println("${points(none)}")
    println("${some.value.user?.score ?: -1}")
    println("done")
}
"#,
        b"7\n-1\n7\ndone\ndrop user\n",
    );
}

#[test]
fn box_payload_field_access_keeps_type_move_and_write_rejections() {
    for (source, diagnostic) in [
        (
            "fun invalid(boxed: Box<Int>): Unit {}\nfun main() {}",
            "L0117",
        ),
        (
            "class Guard\nvalue class Item(val n: Int?, val g: Guard)\n\
             fun main() { val b = Box(Item(1, Guard())); val escaped = b.value }",
            "L0132",
        ),
        (
            "class Guard\nvalue class Item(val n: Int?, val g: Guard)\n\
             fun main() { val b = Box(Item(1, Guard())); val escaped = b.value.g }",
            "L0132",
        ),
        (
            "value class Item(var n: Int?)\nfun main() { var b = Box(Item(1)); b.value.n = 2 }",
            "L0134",
        ),
        (
            "value class Item(val n: Int?)\n\
             fun main() { val b = Box(Item(1)); val item = b.unbox(); val n = b.value.n }",
            "L0131",
        ),
    ] {
        let (code, stderr) = check(source);
        assert_eq!(code, Some(1), "{stderr}");
        assert!(stderr.contains(&format!("error[{diagnostic}]")), "{stderr}");
    }
}

#[test]
fn case_test_infers_type_arguments_from_subject() {
    assert_both_native_entries(
        r#"
fun main(): Unit {
    val r: Result<Int, String> = Ok(1)
    if (r is Ok) { println("inferred ${r.success}") }
    if (r is Ok<Int, String>) { println("explicit") }
}
"#,
        b"inferred 1\nexplicit\n",
    );
    let (code, stderr) = check(
        "fun main(): Unit {\n    val r: Result<Int, String> = Ok(1)\n    if (r is Ok<Long, String>) { println(\"x\") }\n}\n",
    );
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("error[L0106]"), "{stderr}");
}
