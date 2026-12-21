//! Native integer conversions, including the nullable failure path.
use super::{OsStr, TestDirectory, fs, run};
use std::fmt::Write as _;

#[test]
fn integer_conversions_or_null_preserve_bounds_and_evaluate_once() {
    let integers = [
        ("Byte", "1"),
        ("Short", "1"),
        ("Int", "1"),
        ("Long", "1L"),
        ("UByte", "1u"),
        ("UShort", "1u"),
        ("UInt", "1u"),
        ("ULong", "1uL"),
    ];
    let mut source = String::new();
    let mut cases = String::new();
    for (from, input) in integers {
        for (to, expected) in integers {
            let convert = format!("from{from}To{to}");
            writeln!(
                source,
                "fun {convert}(value: {from}): {to}? = value.to{to}OrNull()"
            )
            .unwrap();
            writeln!(
                source,
                "fun check{convert}(): Boolean {{\n    val result = {convert}({input})\n    val expected: {to} = {expected}\n    return result != null && result == expected\n}}",
            )
            .unwrap();
            writeln!(
                cases,
                "    if (!check{convert}()) {{ error(\"{from} to {to}\") }}"
            )
            .unwrap();
        }
    }
    source.push_str(
        r#"
fun tick(): Int { println("tick"); return -129 }
fun checkBounds(): Unit {
    val below = tick().toByteOrNull()
    if (below != null) { error("below Byte minimum") }
    val minimum = (-128).toByteOrNull()
    val expectedMinimum: Byte = -128
    if (minimum == null || minimum != expectedMinimum) { error("Byte minimum") }
    val maximum = 127.toByteOrNull()
    val expectedMaximum: Byte = 127
    if (maximum == null || maximum != expectedMaximum) { error("Byte maximum") }
    val above = 128.toByteOrNull()
    if (above != null) { error("above Byte maximum") }
    val zero = 0.toUIntOrNull()
    if (zero == null || zero != 0u) { error("zero must stay present") }
    val negative = (-1).toULongOrNull()
    if (negative != null) { error("negative cannot be unsigned") }
    val half = 9223372036854775808uL.toLongOrNull()
    if (half != null) { error("unsigned upper half cannot be signed") }
    val largest = 18446744073709551615uL.toULongOrNull()
    if (largest == null || largest != 18446744073709551615uL) { error("ULong maximum") }
    println("bounds")
}
fun main(): Unit {
"#,
    );
    source.push_str(&cases);
    source.push_str("    checkBounds()\n}\n");
    super::assert_both_native_entries(&source, b"tick\nbounds\n");
}

#[test]
fn integer_conversion_or_null_shares_a_result_layout_with_map_get() {
    super::assert_both_native_entries(
        r#"fun report(input: Long): Unit {
    var numbers = mutableMapOf<Int, Int>()
    numbers.put(3, 42)
    if (numbers.get(3) == 42) { println("map") }
    val result = input.toIntOrNull()
    if (result != null && result == 42) { println("converted") }
    if (result == null) { println("out of range") }
}
fun main(): Unit { report(42L); report(2147483648L) }
"#,
        b"map\nconverted\nmap\nout of range\n",
    );
}

#[test]
fn single_all_integer_conversion_boundaries_execute() {
    let directory = TestDirectory::create();
    let source = directory.join("conversion.ko");
    let executable = directory.join("conversion");
    fs::write(
        &source,
        include_str!("../fixtures/checked-integer-conversion-0327/success.ko"),
    )
    .unwrap();
    let built = run([
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        executable.as_os_str(),
    ]);
    assert_eq!(built.status.code(), Some(0), "{built:?}");
    assert!(
        built.stdout.is_empty() && built.stderr.is_empty(),
        "{built:?}"
    );
    let launched = std::process::Command::new(&executable).output().unwrap();
    assert_eq!(launched.status.code(), Some(0), "{launched:?}");
    assert_eq!(
        launched.stdout,
        include_bytes!("../fixtures/checked-integer-conversion-0327/success.stdout")
    );
    assert!(launched.stderr.is_empty(), "{launched:?}");
    super::assert_build_entry_count(&directory.0, &executable, 2);
}

#[path = "../support/checked_integer_conversion_abort.rs"]
mod abort_support;

// CI execution only; do not include in local successful-native exact manifests.
#[test]
fn single_out_of_range_integer_conversions_abort() {
    for (name, source_type, target_type, argument) in abort_support::CASES {
        let directory = TestDirectory::create();
        let source = directory.join("conversion.ko");
        let executable = directory.join("conversion");
        fs::write(
            &source,
            abort_support::source(source_type, target_type, argument),
        )
        .unwrap();
        let built = run([
            OsStr::new("build"),
            source.as_os_str(),
            OsStr::new("-o"),
            executable.as_os_str(),
        ]);
        assert_eq!(built.status.code(), Some(0), "{name}: {built:?}");
        assert!(
            built.stdout.is_empty() && built.stderr.is_empty(),
            "{name}: {built:?}"
        );
        abort_support::assert_abort(&executable, &directory.0);
        super::assert_build_entry_count(&directory.0, &executable, 2);
    }
}

#[test]
fn or_null_conversion_elvis_accepts_checked_scalar_conversion_fallbacks() {
    super::assert_both_native_entries(
        r#"fun main() {
    val fb = 9
    val b = 300.toByteOrNull() ?: 7.toByte()
    val bOk = 42.toByteOrNull() ?: fb.toByte()
    val s = 100000.toShortOrNull() ?: 11.toShort()
    val ub = 300.toUByteOrNull() ?: 13.toUByte()
    val us = 100000.toUShortOrNull() ?: 17.toUShort()
    val g = listOf(1, 2).getOrNull(5) ?: 99
    val p = 2000000000.checkedPlus(2000000000) ?: 19.toInt()
    println("${b},${bOk},${s},${ub},${us},${g},${p}")
}
"#,
        b"7,42,11,13,17,99,19\n",
    );
}

#[test]
fn nullable_scalar_parameter_elvis_accepts_checked_scalar_conversion_fallbacks() {
    super::assert_both_native_entries(
        r#"fun fromLong(a: Int?, b: Long): Int = a ?: b.toInt()
fun fromDouble(a: Int?, b: Double): Int = a ?: b.toInt()
fun fromFloat(a: Long?, b: Float): Long = a ?: b.toLong()
fun fromIntToShort(a: Short?, b: Int): Short = a ?: b.toShort()
fun main() {
    println("${fromLong(null, 42L)} ${fromLong(10, 42L)}")
    println("${fromDouble(null, 3.5)} ${fromDouble(10, 3.5)}")
    println("${fromFloat(null, 8.25f)} ${fromFloat(2L, 8.25f)}")
    println("${fromIntToShort(null, 7)} ${fromIntToShort(1.toShort(), 7)}")
}
"#,
        b"42 10\n3 10\n8 2\n7 1\n",
    );
}
