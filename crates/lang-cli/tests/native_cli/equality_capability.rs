//! SPEC-0897：Guide 03 的 `==`/`!=` 要求操作数满足 Equatable。确定不满足的类型（普通 class、
//! 无 Equatable/Hashable 上界的类型参数、Rc、Map、函数类型）报 L0085；与 `null` 比较始终允许。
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
fn equality_rejects_operands_that_are_never_equatable() {
    for source in [
        "class Plain(val x: Int)\nfun main(): Unit { val a = Plain(1)\n val b = Plain(1)\n if (a == b) { println(\"same\") } }\n",
        "class Plain(val x: Int)\nfun main(): Unit { val a = Plain(1)\n val b = Plain(2)\n if (a != b) { println(\"diff\") } }\n",
        "fun <T> same(left: T, right: T): Boolean = left == right\nfun main(): Unit { println(\"${same(1, 1)}\") }\n",
        "fun <T : Copyable> same(left: T, right: T): Boolean = left == right\nfun main(): Unit { println(\"${same(1, 1)}\") }\n",
    ] {
        let (code, stderr) = check(source);
        assert_eq!(code, Some(1), "{source}\n{stderr}");
        assert!(stderr.contains("error[L0085]"), "{source}\n{stderr}");
    }
}

#[test]
fn equality_keeps_equatable_operands_and_null_comparisons() {
    assert_both_native_entries(
        r#"
class Plain(val x: Int)
value class Point(val x: Int, val y: Int)

fun <T : Equatable> same(left: T, right: T): Boolean = left == right

fun find(flag: Boolean): Plain? = if (flag) Plain(1) else null

fun main(): Unit {
    val missing = find(false)
    val present = find(true)
    println("${missing == null} ${present != null}")
    println("${Point(1, 2) == Point(1, 2)} ${same(3, 3)} ${same("a", "b")}")
}
"#,
        b"true true\ntrue true false\n",
    );
}

#[test]
fn equatable_bound_preserves_nullable_scalar_presence_and_payload() {
    assert_both_native_entries(
        r#"
fun <T : Equatable> same(left: T, right: T): Boolean = left == right
fun <T : Equatable> different(left: T, right: T): Boolean = left != right

fun inferred(left: Int?, right: Int?): Boolean = same(left, right)
fun token(id: Int): String? = "token${id}"

fun main(): Unit {
    if (!inferred(null, null) || inferred(null, 0) || !inferred(1, 1) || inferred(1, 2)) {
        error("inferred Int? presence or payload")
    }
    if (same<Byte?>(null, 0) || !same<Short?>(-32768, -32768) ||
        !different<Int?>(0, null) || !different<Long?>(0L, 4294967296L) ||
        !same<UByte?>(255u, 255u) || !different<UShort?>(65535u, null) ||
        !different<UInt?>(0u, 4294967295u) || !same<ULong?>(null, null)) {
        error("nullable integer width")
    }
    if (same<Boolean?>(false, null) || !different<Char?>('𐀀', '𠀀') ||
        !same<Float?>(0.0f, -0.0f) || !different<Double?>(null, 0.0)) {
        error("nullable scalar equality")
    }
    val word = token(7)
    if (!same(word, token(7)) || !different(word, token(8)) || !different<String?>(word, null)) {
        error("nullable text equality")
    }
    println("nullable scalar equality")
}
"#,
        b"nullable scalar equality\n",
    );
}

/// SPEC-1203 (L1)：`Unit` 直接与泛型 `<T : Equatable>` 等值比较均按 `ValueEquality::Always` 降级，并按序求值两侧。
#[test]
fn equatable_unit_equality_and_generic_bound_work() {
    super::assert_both_native_entries(
        r#"
fun mark(tag: String): Unit {
    println(tag)
}

fun <T : Equatable> same(a: T, b: T): Boolean = a == b

fun <T : Equatable> diff(a: T, b: T): Boolean = a != b

fun main(): Unit {
    val a = same(mark("L"), mark("R"))
    println("${a}")
    val b = diff(mark("A"), mark("B"))
    println("${b}")
    val c = mark("X") == mark("Y")
    val d = mark("P") != mark("Q")
    println("${c} ${d}")
}
"#,
        b"L\nR\ntrue\nA\nB\nfalse\nX\nY\nP\nQ\ntrue false\n",
    );
}

/// SPEC-1204 (L1)：`IntRange` 与 `LongRange` 支持泛型 `<T : Equatable>` 与直接 `==` / `!=` 降级（含半开与空区间）。
#[test]
fn equatable_integer_range_equality_and_generic_bound_work() {
    super::assert_both_native_entries(
        r#"
fun <T : Equatable> same(a: T, b: T): Boolean = a == b

fun <T : Equatable> diff(a: T, b: T): Boolean = a != b

fun main(): Unit {
    println("${same(1..3, 1..3)} ${same(1..3, 1..<4)} ${same(1..3, 1..4)} ${diff(1..3, 1..4)}")
    println("${same(1L..3L, 1L..3L)} ${same(1L..3L, 1L..<4L)} ${same(1L..3L, 1L..4L)}")
    println("${same(3..1, 5..2)} ${same(3L..1L, 5L..2L)}")
}
"#,
        b"true true false true
true true false
true true
",
    );
}
