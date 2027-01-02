//! STD-FOLLOWUP P1：`koven.time` 的 `Duration` 判定/取反与 `Instant` 比较/加减/差值运算。
use super::*;

#[test]
fn time_duration_sign_predicates_and_negate_work_in_both_entries() {
    assert_both_native_entries(
        r#"import koven.time.*

fun main(): Unit {
    val zero = 0.nanoseconds
    val pos = 250.milliseconds
    val neg = (-250).milliseconds

    println("${zero.isZero()} ${zero.isPositive()} ${zero.isNegative()} ${zero.negate().isZero()}")
    println("${pos.isZero()} ${pos.isPositive()} ${pos.isNegative()} ${pos.negate().inWholeMilliseconds}")
    println("${neg.isZero()} ${neg.isPositive()} ${neg.isNegative()} ${neg.negate().inWholeMilliseconds}")
    println("${neg.negate() == pos} ${pos.plus(pos.negate()).isZero()}")
}
"#,
        b"true false false true\nfalse true false -250\nfalse false true 250\ntrue true\n",
    );
}

#[test]
fn time_instant_compare_plus_minus_and_duration_since_normalize_nanos() {
    assert_both_native_entries(
        r#"import koven.time.*

fun main(): Unit {
    val t0 = systemNow()
    val t1 = t0.plus(1500.milliseconds)
    val t2 = t1.minus(1500.milliseconds)
    println("${t1.compareTo(t0)} ${t0.compareTo(t1)} ${t2.compareTo(t0)} ${t2 == t0}")
    println("${t1.durationSince(t0).inWholeMilliseconds} ${t0.durationSince(t1).inWholeMilliseconds}")

    // 跨秒进位与借位（含 Epoch 0 与负时间戳边界）
    val epoch = t0.minus(t0.epochSeconds.seconds).minus(t0.nanosecondsOfSecond.nanoseconds)
    val beforeEpoch = epoch.minus(1.nanoseconds)
    println("${epoch.epochSeconds} ${epoch.nanosecondsOfSecond}")
    println("${beforeEpoch.epochSeconds} ${beforeEpoch.nanosecondsOfSecond}")
    println("${beforeEpoch.plus(1.nanoseconds) == epoch} ${epoch.durationSince(beforeEpoch).inWholeNanoseconds}")

    val carry = beforeEpoch.plus(2.seconds.plus(500.milliseconds))
    println("${carry.epochSeconds} ${carry.nanosecondsOfSecond}")
    println("${carry.durationSince(beforeEpoch).inWholeMilliseconds}")

    val borrow = carry.minus(3.seconds)
    println("${borrow.epochSeconds} ${borrow.nanosecondsOfSecond}")
    println("${beforeEpoch.durationSince(borrow).inWholeMilliseconds}")
}
"#,
        b"1 -1 0 true\n1500 -1500\n0 0\n-1 999999999\ntrue 1\n2 499999999\n2500\n-1 499999999\n500\n",
    );
}

#[test]
fn time_instant_duration_since_handles_long_extremes_without_intermediate_overflow() {
    assert_both_native_entries(
        r#"import koven.time.*

fun main(): Unit {
    val now = systemNow()
    val half = now.minus(now.epochSeconds.seconds).minus(now.nanosecondsOfSecond.nanoseconds).plus(500.milliseconds)
    val maxDur = 9223372036854775807L.nanoseconds
    val minDur = (-9223372036854775807L - 1L).nanoseconds

    val hi = half.plus(maxDur)
    val lo = half.plus(minDur)
    println("${hi.durationSince(half) == maxDur} ${half.durationSince(hi).inWholeNanoseconds == -9223372036854775807L}")
    println("${lo.durationSince(half) == minDur}")
}
"#,
        b"true true\ntrue\n",
    );
}

#[test]
fn time_instant_duration_since_aborts_on_out_of_range_difference() {
    let directory = TestDirectory::create();
    let source = directory.join("duration_since_overflow.ko");
    fs::write(
        &source,
        r#"import koven.time.*

fun main(): Unit {
    val now = systemNow()
    val epoch = now.minus(now.epochSeconds.seconds).minus(now.nanosecondsOfSecond.nanoseconds)
    val far = epoch.plus(9223372036L.seconds).plus(900.milliseconds)
    val d = far.durationSince(epoch)
    println("${d.inWholeNanoseconds}")
}
"#,
    )
    .expect("source write");

    let executed = run([OsStr::new("run"), source.as_os_str()]);
    assert!(!executed.status.success(), "{executed:?}");
    assert!(
        String::from_utf8_lossy(&executed.stderr)
            .contains("Instant.durationSince: duration out of Long range"),
        "{executed:?}"
    );
}
