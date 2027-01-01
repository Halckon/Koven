//! SPEC-0962：`<T : Comparable>` 的 `Char`、`Float`、`Double`、`String` 实例原生运行，以及
//! `String` 的 `< > <= >=`。语义来自 Guide 03 值语义能力：浮点按 IEEE 754（含 `NaN` 的比较均为
//! `false`，`-0.0` 与 `0.0` 相等），`String` 按 UTF-8 字节序列字典序（等价 Unicode 标量序）。
//! 两个入口（单文件与 `package` 项目）的输出必须逐字节相同。
use super::assert_both_native_entries;

/// 四个泛型排序 helper；体内只用 `<`/`>`/`<=`/`>=`，参数按默认 Borrow 读取。
const ORDERING: &str = "
fun <T : Comparable> isBefore(a: T, b: T): Boolean = a < b
fun <T : Comparable> isAfter(a: T, b: T): Boolean = a > b
fun <T : Comparable> notAfter(a: T, b: T): Boolean = a <= b
fun <T : Comparable> notBefore(a: T, b: T): Boolean = a >= b
fun <T : Comparable> countAbove(limit: T, values: List<T>): Int {
    var count = 0
    for (value in values) { if (value > limit) { count = count + 1 } }
    return count
}
";

#[test]
fn comparable_bound_orders_char_arguments_by_code_point() {
    assert_both_native_entries(
        &format!(
            "{ORDERING}
fun main(): Unit {{
    println(\"${{isBefore('a', 'z')}} ${{isAfter('a', 'z')}} ${{notAfter('b', 'b')}} ${{notBefore('a', 'b')}}\")
    println(\"${{isAfter('中', 'z')}} ${{countAbove('m', listOf('a', 'n', 'z'))}}\")
}}
"
        ),
        b"true false true false\ntrue 2\n",
    );
}

#[test]
fn comparable_bound_orders_floating_arguments_by_ieee_754() {
    assert_both_native_entries(
        &format!(
            "{ORDERING}
fun main(): Unit {{
    val zero = 0.0
    val nan = zero / zero
    println(\"${{isBefore(2.5, 1.0)}} ${{isAfter(2.5, 1.0)}} ${{isBefore(-0.0, 0.0)}} ${{notAfter(-0.0, 0.0)}}\")
    println(\"${{isBefore(nan, 1.0)}} ${{isAfter(nan, 1.0)}} ${{notAfter(nan, nan)}} ${{notBefore(nan, nan)}}\")
    val zeroF = 0.0f
    val nanF = zeroF / zeroF
    println(\"${{isBefore(1.5f, 2.5f)}} ${{notBefore(1.5f, 2.5f)}} ${{notAfter(nanF, 1.0f)}} ${{countAbove(1.0f, listOf(0.5f, 1.5f, 2.5f))}}\")
}}
"
        ),
        b"false true false true\nfalse false false false\ntrue false false 2\n",
    );
}

#[test]
fn comparable_bound_orders_string_arguments_by_utf8_bytes() {
    assert_both_native_entries(
        &format!(
            "{ORDERING}
fun main(): Unit {{
    println(\"${{isBefore(\"apple\", \"banana\")}} ${{isAfter(\"b\", \"abc\")}} ${{isBefore(\"\", \"a\")}} ${{notAfter(\"abc\", \"abc\")}}\")
    println(\"${{isBefore(\"ab\", \"abc\")}} ${{notBefore(\"ab\", \"abc\")}} ${{isAfter(\"é\", \"z\")}} ${{isBefore(\"中\", \"😀\")}}\")
    println(\"${{countAbove(\"b\", listOf(\"a\", \"ba\", \"c\"))}}\")
}}
"
        ),
        b"true true true true\ntrue false true true\n2\n",
    );
}

#[test]
fn string_operands_order_directly_by_utf8_bytes() {
    assert_both_native_entries(
        r#"
fun earlier(a: String, b: String): String = if (a < b) "first" else "second"
fun main(): Unit {
    val left = "kotlin"
    val right = "koven"
    println("${left < right} ${left > right} ${left <= left} ${right >= left}")
    println("${"Z" < "a"} ${"a" < "Z"} ${earlier(left, right)} ${earlier(right, left)}")
    // 拼接产生的临时 String 只在比较期间被读取，比较后释放；具名操作数仍可继续使用。
    println("${left + "s" > right} ${left + right >= left} ${left}")
}
"#,
        b"true false true true\ntrue false first second\nfalse true kotlin\n",
    );
}

/// 复审负例：可空 String 不是 Comparable，也不接受 `<`/`>`/`<=`/`>=`（Guide 03 只给非空 String
/// 排序）；直接比较与泛型实参分别报 L0085 与 L0161，都是结构化诊断。
#[test]
fn nullable_string_ordering_is_rejected() {
    use std::{ffi::OsStr, fs};
    let directory = super::TestDirectory::create();
    for (name, body, code) in [
        (
            "direct",
            "fun pick(): String? = null\nfun main() {\n    val a = pick()\n    val b = a < \"x\"\n    println(\"${b}\")\n}\n",
            "L0085",
        ),
        (
            "generic",
            "fun pick(): String? = null\nfun main() {\n    val a = pick()\n    println(\"${isBefore(a, a)}\")\n}\n",
            "L0161",
        ),
    ] {
        let source = directory.join(&format!("{name}.ko"));
        fs::write(&source, format!("{ORDERING}{body}")).unwrap();
        let output = super::run([OsStr::new("check"), source.as_os_str()]);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{name}: {output:?}");
        assert!(
            stderr.contains(&format!("error[{code}]")),
            "{name}: {stderr}"
        );
    }
}

#[test]
fn generic_owned_copyable_selection_for_char_and_double() {
    assert_both_native_entries(
        r#"
fun <T> pick(own a: T, own b: T, flag: Boolean): T = if (flag) a else b
fun <T : Comparable> minOf2(own a: T, own b: T): T = if (a <= b) a else b
fun main(): Unit {
    val c1 = pick('a', 'z', true)
    val c2 = minOf2('z', 'b')
    val d1 = pick(1.5, 2.5, false)
    val d2 = minOf2(3.5, 1.25)
    println("${c1} ${c2} ${d1} ${d2}")
}
"#,
        b"a b 2.5 1.25\n",
    );
}
