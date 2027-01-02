//! STD-FOLLOWUP P4：`koven.math` 的 `clamp` 边界测试。
use super::*;

#[test]
fn math_clamp_int_long_float_double_work_in_both_entries() {
    assert_both_native_entries(
        r#"import koven.math.*

fun main(): Unit {
    println("${clamp(-5, 0, 10)} ${clamp(5, 0, 10)} ${clamp(15, 0, 10)} ${clamp(7, 7, 7)}")
    println("${clamp(-5L, 0L, 10L)} ${clamp(5L, 0L, 10L)} ${clamp(15L, 0L, 10L)} ${clamp(7L, 7L, 7L)}")
    println("${clamp(-1.5f, 0.0f, 1.0f)} ${clamp(0.5f, 0.0f, 1.0f)} ${clamp(2.5f, 0.0f, 1.0f)}")
    println("${clamp(-1.5, 0.0, 1.0)} ${clamp(0.5, 0.0, 1.0)} ${clamp(2.5, 0.0, 1.0)}")
}
"#,
        b"0 5 10 7\n0 5 10 7\n0.0 0.5 1.0\n0.0 0.5 1.0\n",
    );
}

#[test]
fn math_clamp_preserves_nan_in_both_entries() {
    assert_both_native_entries(
        r#"import koven.math.*

fun main(): Unit {
    val fnan = clamp(0.0f / 0.0f, 0.0f, 1.0f)
    val dnan = clamp(0.0 / 0.0, 0.0, 1.0)
    println("${fnan != fnan} ${dnan != dnan}")
}
"#,
        b"true true\n",
    );
}

#[test]
fn math_clamp_rejects_inverted_bounds() {
    let directory = TestDirectory::create();
    let source = directory.join("clamp_bad.ko");
    fs::write(
        &source,
        "import koven.math.*\nfun main(): Unit { val x = clamp(5, 10, 0); println(\"${x}\") }\n",
    )
    .expect("source write");

    let executed = run([OsStr::new("run"), source.as_os_str()]);
    assert!(!executed.status.success(), "{executed:?}");
    assert!(
        String::from_utf8_lossy(&executed.stderr).contains("clamp: minValue > maxValue"),
        "{executed:?}"
    );
}

#[test]
fn big_decimal_parse_accepts_max_scale_and_rejects_overflow_with_invalid_scale() {
    assert_both_native_entries(
        r#"import koven.math.BigDecimal
import koven.math.MathError
import koven.text.buildString

fun main(): Unit {
    val zeros100k = buildString({ sb ->
        var i = 0
        while (i < 100000) {
            sb.append("0")
            i = i + 1
        }
    })
    val okText = "0." + zeros100k
    val okRes = BigDecimal.parse(okText)
    when (okRes) {
        is Ok -> println("${okRes.success.scale()}")
        is Err -> error("expected 100000 scale to succeed")
    }

    val badText = okText + "0"
    val badRes = BigDecimal.parse(badText)
    when (badRes) {
        is Ok -> error("expected 100001 scale to fail")
        is Err -> when (badRes.error) {
            MathError.InvalidScale -> println("InvalidScale")
            else -> error("expected InvalidScale")
        }
    }
}
"#,
        b"100000\nInvalidScale\n",
    );
}
