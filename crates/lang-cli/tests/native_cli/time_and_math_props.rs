//! L6b（Guide v0.94）：`koven.math` 的 `absoluteValue`/`sign` 扩展属性与 `koven.time`
//! （`Duration`、`TimeMark`、`Instant`、`markNow`、`systemNow`、`sleep`、`measureTime`）。
use super::*;

#[test]
fn math_absolute_value_and_sign_extension_properties_match_guide_contract() {
    assert_both_native_entries(
        r#"import koven.math.*

fun main(): Unit {
    val iNeg: Int = -42
    val iZero: Int = 0
    val iPos: Int = 7
    val lNeg: Long = -9000000000L
    val lZero: Long = 0L
    val lPos: Long = 9000000000L
    val fNeg: Float = -3.5f
    val fNegZero: Float = -0.0f
    val fPosZero: Float = 0.0f
    val fNan: Float = 0.0f / 0.0f
    val dNeg: Double = -2.25
    val dNegZero: Double = -0.0
    val dPosZero: Double = 0.0
    val dNan: Double = 0.0 / 0.0

    println("${iNeg.absoluteValue} ${iZero.absoluteValue} ${iPos.absoluteValue}")
    println("${lNeg.absoluteValue} ${lZero.absoluteValue} ${lPos.absoluteValue}")
    println("${iNeg.sign} ${iZero.sign} ${iPos.sign} ${lNeg.sign} ${lZero.sign} ${lPos.sign}")
    println("${fNeg.absoluteValue} ${dNeg.absoluteValue}")
    println("${fNeg.sign} ${(2.0f).sign} ${dNeg.sign} ${(2.0).sign}")
    // 校验 -0.0 / +0.0 在 sign 中保留符号，且 abs(-0.0) 清除符号位。
    val fSignNegZeroInv = 1.0f / fNegZero.sign
    val fSignPosZeroInv = 1.0f / fPosZero.sign
    val fAbsNegZeroInv = 1.0f / fNegZero.absoluteValue
    val dSignNegZeroInv = 1.0 / dNegZero.sign
    val dSignPosZeroInv = 1.0 / dPosZero.sign
    val dAbsNegZeroInv = 1.0 / dNegZero.absoluteValue
    println("${fSignNegZeroInv < 0.0f} ${fSignPosZeroInv > 0.0f} ${fAbsNegZeroInv > 0.0f}")
    println("${dSignNegZeroInv < 0.0} ${dSignPosZeroInv > 0.0} ${dAbsNegZeroInv > 0.0}")
    // NaN.absoluteValue 与 NaN.sign 均保持 NaN（NaN != NaN）。
    val fAbsNan = fNan.absoluteValue
    val fSignNan = fNan.sign
    val dAbsNan = dNan.absoluteValue
    val dSignNan = dNan.sign
    println("${fAbsNan != fAbsNan} ${fSignNan != fSignNan} ${dAbsNan != dAbsNan} ${dSignNan != dSignNan}")
}
"#,
        b"42 0 7\n9000000000 0 9000000000\n-1 0 1 -1 0 1\n3.5 2.25\n-1.0 1.0 -1.0 1.0\ntrue true true\ntrue true true\ntrue true true true\n",
    );
}

#[test]
fn time_duration_units_conversions_and_operations_match_guide_contract() {
    assert_both_native_entries(
        r#"import koven.time.*

fun main(): Unit {
    val a = 2.seconds.plus(500.milliseconds)
    val b = 1500.milliseconds
    val diff = b.minus(a)
    println("${a.inWholeNanoseconds} ${a.inWholeMicroseconds} ${a.inWholeMilliseconds} ${a.inWholeSeconds}")
    println("${diff.inWholeMilliseconds} ${diff.isNegative()} ${diff.absoluteValue.inWholeMilliseconds}")
    println("${a.compareTo(b)} ${b.compareTo(a)} ${a.compareTo(2500.milliseconds)} ${a == 2500.milliseconds}")

    // 负时长向零截断
    val neg = (-1500).milliseconds
    println("${neg.inWholeSeconds} ${(-90).seconds.inWholeMinutes}")

    // 长单位换算
    val day = 1.days
    println("${day.inWholeHours} ${day.inWholeMinutes} ${day.inWholeSeconds} ${day.inWholeDays}")
    val fromLong = 3L.minutes.plus(2L.hours).plus(4L.microseconds).plus(5L.nanoseconds)
    println("${fromLong.inWholeHours} ${fromLong.inWholeMinutes} ${fromLong.inWholeNanoseconds}")

    // Double ties-to-even 舍入到纳秒
    println("${2.5.nanoseconds.inWholeNanoseconds} ${3.5.nanoseconds.inWholeNanoseconds} ${(-2.5).nanoseconds.inWholeNanoseconds}")
    println("${1.5.seconds.inWholeMilliseconds} ${0.25.hours.inWholeMinutes} ${0.5.days.inWholeHours}")
}
"#,
        b"2500000000 2500000 2500 2\n-1000 true 1000\n1 -1 0 true\n-1 -1\n24 1440 86400 1\n2 123 7380000004005\n2 4 -2\n1500 15 12\n",
    );
}

#[test]
fn time_clocks_measure_time_and_sleep_satisfy_monotonic_and_wall_contracts() {
    assert_both_native_entries(
        r#"import koven.time.*

fun main(): Unit {
    // 非正时长 sleep 立即返回
    sleep(0.nanoseconds)
    sleep((-5).milliseconds)

    // 单调时钟不回退且 sleep 至少前进指定时长
    val t0 = markNow()
    val e0 = t0.elapsedNow()
    sleep(15.milliseconds)
    val e1 = t0.elapsedNow()
    val monoOk = !e0.isNegative() && e1.compareTo(e0) >= 0 && e1.inWholeNanoseconds >= 15000000L

    // measureTime 同步执行一次 Borrow 回调并返回非负耗时
    val measured = measureTime {
        println("tick")
        sleep(5.milliseconds)
    }
    val measureOk = !measured.isNegative() && measured.inWholeNanoseconds >= 5000000L

    // systemNow 墙钟范围：epochSeconds 在 2023 年之后且 nanosecondsOfSecond 在 [0, 1e9)
    val wall = systemNow()
    val wallOk = wall.epochSeconds > 1700000000L && wall.nanosecondsOfSecond >= 0 && wall.nanosecondsOfSecond < 1000000000

    println("${monoOk} ${measureOk} ${wallOk}")
}
"#,
        b"tick\ntrue true true\n",
    );
}

#[test]
fn math_and_time_overflow_and_invalid_double_durations_abort() {
    let cases = [
        (
            "int_min_abs",
            "import koven.math.*\nfun main(): Unit { val x: Int = -2147483648\n println(\"${x.absoluteValue}\") }\n",
        ),
        (
            "long_min_abs",
            "import koven.math.*\nfun main(): Unit { val x: Long = -9223372036854775807L - 1L\n println(\"${x.absoluteValue}\") }\n",
        ),
        (
            "long_days_overflow",
            "import koven.time.*\nfun main(): Unit { val d = 9223372036854775807L.days\n println(\"${d.inWholeNanoseconds}\") }\n",
        ),
        (
            "duration_min_abs_overflow",
            "import koven.time.*\nfun main(): Unit { val d = (-9223372036854775807L - 1L).nanoseconds\n println(\"${d.absoluteValue.inWholeNanoseconds}\") }\n",
        ),
        (
            "duration_plus_overflow",
            "import koven.time.*\nfun main(): Unit { val d = 9223372036854775807L.nanoseconds.plus(1.nanoseconds)\n println(\"${d.inWholeNanoseconds}\") }\n",
        ),
        (
            "double_nan_duration",
            "import koven.time.*\nfun main(): Unit { val d = (0.0 / 0.0).seconds\n println(\"${d.inWholeNanoseconds}\") }\n",
        ),
        (
            "double_inf_duration",
            "import koven.time.*\nfun main(): Unit { val d = (1.0 / 0.0).seconds\n println(\"${d.inWholeNanoseconds}\") }\n",
        ),
        (
            "double_range_overflow",
            "import koven.time.*\nfun main(): Unit { val d = (9223372036854775807.0 * 100.0).seconds\n println(\"${d.inWholeNanoseconds}\") }\n",
        ),
    ];
    let directory = TestDirectory::create();
    for (name, source_text) in cases {
        let source = directory.join(&format!("{name}.ko"));
        fs::write(&source, source_text).expect("abort source");
        let output = run([OsStr::new("run"), source.as_os_str()]);
        assert_eq!(
            output.status.code(),
            Some(134),
            "{name} should abort with SIGABRT: {output:?}"
        );
    }
}

#[test]
fn time_and_math_properties_enforce_imports_hidden_constructors_and_private_primitives() {
    let directory = TestDirectory::create();
    let source = directory.join("negative.ko");
    for (label, text, expected_code) in [
        (
            "math_abs_needs_import",
            "fun main(): Unit { val x = (-1).absoluteValue }\n",
            "L0080",
        ),
        (
            "time_seconds_needs_import",
            "fun main(): Unit { val d = 1.seconds }\n",
            "L0080",
        ),
        (
            "duration_constructor_hidden",
            "import koven.time.*\nfun main(): Unit { val d = Duration(1L) }\n",
            "L0143",
        ),
        (
            "timemark_constructor_hidden",
            "import koven.time.*\nfun main(): Unit { val t = TimeMark(0L) }\n",
            "L0143",
        ),
        (
            "instant_constructor_hidden",
            "import koven.time.*\nfun main(): Unit { val i = Instant(0L, 0) }\n",
            "L0143",
        ),
        (
            "monotonic_primitive_private",
            "fun main(): Unit { val t = timeMonotonicNanos(0) }\n",
            "L0164",
        ),
        (
            "wall_primitive_private",
            "fun main(): Unit { val t = timeWallNanos(0) }\n",
            "L0164",
        ),
        (
            "sleep_primitive_private",
            "fun main(): Unit { val t = timeSleepNanos(1L) }\n",
            "L0164",
        ),
    ] {
        fs::write(&source, text).expect("negative source");
        let result = run([OsStr::new("check"), source.as_os_str()]);
        assert_eq!(result.status.code(), Some(1), "{label}: {result:?}");
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(
            stderr.contains(expected_code),
            "{label} expected {expected_code}, got: {stderr}"
        );
    }
}

#[test]
fn safe_call_extension_properties_short_circuit_and_evaluate_receiver_once() {
    assert_both_native_entries(
        r#"import koven.math.*
import koven.time.*

fun makeInt(flag: Boolean): Int? {
    println("eval-int")
    return if (flag) -7 else null
}

fun makeDuration(flag: Boolean): Duration? {
    println("eval-dur")
    return if (flag) 2500.milliseconds else null
}

fun readIntSign(x: Int?): Int? = x?.sign
fun readDoubleSign(x: Double?): Double? = x?.sign
fun readNonNullSign(x: Int): Int? = x?.sign

fun main(): Unit {
    val a = readIntSign(null)
    val b = readIntSign(-42)
    val c = readDoubleSign(null)
    val d = readDoubleSign(-2.5)
    val e = readNonNullSign(-9)
    val f = makeInt(true)?.sign
    val g = makeInt(false)?.sign
    val h = makeDuration(true)?.inWholeSeconds
    val i = makeDuration(false)?.inWholeSeconds
    println("${a == null} ${b ?: 99} ${c == null} ${d ?: 0.0} ${e ?: 99}")
    println("${f ?: 99} ${g == null} ${h ?: -1L} ${i == null}")
}
"#,
        b"eval-int\neval-int\neval-dur\neval-dur\ntrue -1 true -1.0 -1\n-1 true 2 true\n",
    );
    assert_both_native_entries(
        r#"import koven.math.*

fun readDoubleAbs(x: Double?): Double? = x?.absoluteValue

fun main(): Unit {
    val a = readDoubleAbs(null)
    val b = readDoubleAbs(-2.5)
    println("${a == null} ${b ?: 0.0}")
}
"#,
        b"true 2.5\n",
    );
}
