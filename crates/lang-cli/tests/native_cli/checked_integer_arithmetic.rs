//! SPEC-0819: typed integer members exercised through public check/build/run.
use super::{OsStr, TestDirectory, assert_both_native_entries, fs, run};
use std::fmt::Write as _;

#[test]
fn checked_integer_arithmetic_eight_widths_and_boundaries() {
    let mut source = String::new();
    let mut calls = String::new();
    for (name, suffix, min, max) in [
        ("Byte", "", "-128", "127"),
        ("Short", "", "-32768", "32767"),
        ("Int", "", "-2147483648", "2147483647"),
        ("Long", "L", "-9223372036854775808L", "9223372036854775807L"),
        ("UByte", "u", "0u", "255u"),
        ("UShort", "u", "0u", "65535u"),
        ("UInt", "u", "0u", "4294967295u"),
        ("ULong", "uL", "0uL", "18446744073709551615uL"),
    ] {
        let signed_checks = if suffix.starts_with('u') {
            String::new()
        } else {
            format!(
                r#"    val minusOne: {name} = -1{suffix}
    val negative: {name} = -5{suffix}
    if (minimum.checkedDiv(minusOne) != null) {{ error("{name} signed minimum division") }}
    val minimumRemainder = minimum.checkedRem(minusOne)
    val negativeRemainder = negative.checkedRem(right)
    if (minimumRemainder == null || minimumRemainder != zero) {{ error("{name} signed minimum remainder") }}
    if (negativeRemainder == null || negativeRemainder != minusOne) {{ error("{name} negative remainder") }}
"#
            )
        };
        writeln!(
            source,
            r#"fun verify{name}(left: {name}, right: {name}, minimum: {name}, maximum: {name}): Unit {{
    val sum: {name} = 10{suffix}
    val difference: {name} = 6{suffix}
    val product: {name} = 16{suffix}
    val quotient: {name} = 4{suffix}
    val zero: {name} = 0{suffix}
    val one: {name} = 1{suffix}
    val added = left.checkedPlus(other = right)
    val subtracted = left.checkedMinus(right)
    val multiplied = left.checkedTimes(right)
    val divided = left.checkedDiv(right)
    val remainder = left.checkedRem(right)
    if (added == null || added != sum) {{ error("{name} addition") }}
    if (subtracted == null || subtracted != difference) {{ error("{name} subtraction") }}
    if (multiplied == null || multiplied != product) {{ error("{name} multiplication") }}
    if (divided == null || divided != quotient) {{ error("{name} division") }}
    if (remainder == null || remainder != zero) {{ error("{name} remainder") }}
    if (maximum.checkedPlus(one) != null) {{ error("{name} addition overflow") }}
    if (minimum.checkedMinus(one) != null) {{ error("{name} subtraction overflow") }}
    if (maximum.checkedTimes(right) != null) {{ error("{name} multiplication overflow") }}
    if (left.checkedDiv(zero) != null) {{ error("{name} division by zero") }}
    if (left.checkedRem(zero) != null) {{ error("{name} remainder by zero") }}
{signed_checks}}}
"#,
        )
        .unwrap();
        writeln!(
            calls,
            "    verify{name}(8{suffix}, 2{suffix}, {min}, {max})"
        )
        .unwrap();
    }
    source.push_str("fun main(): Unit {\n");
    source.push_str(&calls);
    source.push_str("    println(\"checked widths\")\n}\n");
    assert_both_native_entries(&source, b"checked widths\n");
}

#[test]
fn checked_integer_arithmetic_evaluation_order_and_early_exit() {
    assert_both_native_entries(
        r#"fun left(): Int { println("left"); return 8 }
fun right(): Int { println("right"); return 2 }
fun verify(stop: Boolean): Unit {
    val value = left().checkedMinus(if (stop) { println("return"); return } else { right() })
    if (value != null && value == 6) { println("done") }
}
fun rebind(): Unit {
    var value = 8
    val result = (value).checkedMinus(replace(&value, 20))
    if (result != null && result == 0) { println("snapshot") }
    if (value == 20) { println("changed") }
}
fun main(): Unit { verify(true); verify(false); rebind() }
"#,
        b"left\nreturn\nleft\nright\ndone\nsnapshot\nchanged\n",
    );
}

#[test]
fn checked_integer_arithmetic_shares_the_nullable_map_layout() {
    assert_both_native_entries(
        r#"fun report(left: Int, right: Int): Unit {
    var numbers = mutableMapOf<Int, Int>()
    numbers.put(3, 42)
    if (numbers.get(3) == 42) { println("map") }
    val result = left.checkedTimes(right)
    if (result == 42) { println("product") }
    if (result == null) { println("overflow") }
}
fun main(): Unit { report(21, 2); report(2147483647, 2) }
"#,
        b"map\nproduct\nmap\noverflow\n",
    );
}

#[test]
fn checked_integer_arithmetic_rejects_mismatches_in_both_check_entries() {
    let directory = TestDirectory::create();
    fs::create_dir(directory.join("src")).unwrap();
    let source = directory.join("src/main.ko");
    let phase_two = r#"class Custom { fun checkedPlus(other: Int): Int = other }
fun nominal(): Int { return Custom().checkedPlus(3) }
fun mixed(left: Int, right: Long): Int? = left.checkedPlus(right)
fun noninteger(left: Float, right: Float): Int? = left.checkedPlus(right)
fun badArity(left: Int): Int? = left.checkedMinus()
fun badNamed(left: Int): Int? = left.checkedTimes(value = 2)
"#;
    let unresolved = "fun independentFailure(left: Int): Int? = left.checkedDiv(doesNotExist)\n";
    let manifest = directory.join("project.toml");
    fs::write(
        &manifest,
        "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"checked-arithmetic\"\nsource-roots = [\"src\"]\n",
    )
    .unwrap();
    for (text, expected) in [
        (phase_two, &["L0080", "L0084", "L0120", "L0121"][..]),
        (unresolved, &["L0080"][..]),
    ] {
        fs::write(&source, text).unwrap();
        for checked in [
            run([
                OsStr::new("--message-format=json"),
                OsStr::new("check"),
                source.as_os_str(),
            ]),
            run([
                OsStr::new("--message-format=json"),
                OsStr::new("check"),
                OsStr::new("--project"),
                manifest.as_os_str(),
            ]),
        ] {
            assert_eq!(checked.status.code(), Some(1), "{checked:?}");
            assert!(checked.stdout.is_empty(), "{checked:?}");
            let stderr = String::from_utf8(checked.stderr).unwrap();
            let mut codes = stderr
                .lines()
                .map(|line| {
                    let record: serde_json::Value = serde_json::from_str(line).unwrap();
                    record["code"].as_str().unwrap().to_owned()
                })
                .collect::<Vec<_>>();
            codes.sort_unstable();
            assert_eq!(codes, expected, "{stderr}");
        }
    }
}

#[test]
fn checked_integer_arithmetic_keeps_legacy_remainder_abort() {
    let directory = TestDirectory::create();
    let source = directory.join("remainder.ko");
    fs::write(
        &source,
        "fun remainder(a: Int, b: Int): Int = a % b\n\
         fun main(): Unit { val value = remainder(-2147483648, -1); println(\"after\") }\n",
    )
    .unwrap();
    let launched = run([OsStr::new("run"), source.as_os_str()]);
    assert_eq!(launched.status.code(), Some(134), "{launched:?}");
    assert!(launched.stdout.is_empty(), "{launched:?}");
    assert!(
        launched
            .stderr
            .starts_with(b"abort: integer overflow in %\n"),
        "{launched:?}"
    );
}
