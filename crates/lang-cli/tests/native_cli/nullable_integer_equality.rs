use super::assert_both_native_entries;
use std::fmt::Write as _;

#[test]
fn nullable_integer_equality_compares_presence_and_payload_at_each_width() {
    let mut source = String::new();
    let mut cases = String::new();
    for (ty, zero, distinct) in [
        ("Byte", "0", "-128"),
        ("Short", "0", "-32768"),
        ("Int", "0", "-2147483648"),
        ("Long", "0L", "-9223372036854775808L"),
        ("UByte", "0u", "255u"),
        ("UShort", "0u", "65535u"),
        ("UInt", "0u", "4294967295u"),
        ("ULong", "0uL", "18446744073709551615uL"),
    ] {
        writeln!(
            source,
            r#"fun equal{ty}(a: {ty}?, b: {ty}?): Boolean = a == b
fun verify{ty}(a: {ty}?, b: {ty}?, zero: {ty}, distinct: {ty}): Unit {{
    if (a == zero || zero == a) {{ error("{ty} null vs zero") }}
    if (a != null || !equal{ty}(a, null)) {{ error("{ty} absent pair") }}
    if (b == a || a == b) {{ error("{ty} unequal presence") }}
    if (b != zero || zero != b || !equal{ty}(b, zero)) {{ error("{ty} present and equal") }}
    if (b == distinct || distinct == b) {{ error("{ty} distinct payloads") }}
    val other: {ty}? = distinct
    if (b == other || other == b) {{ error("{ty} distinct nullable payloads") }}
    if (b == null) {{ error("{ty} present vs literal null") }}
}}"#,
        )
        .unwrap();
        writeln!(cases, "    verify{ty}(null, {zero}, {zero}, {distinct})").unwrap();
    }
    source.push_str("fun main(): Unit {\n");
    source.push_str(&cases);
    source.push_str("    println(\"nullable integers\")\n}\n");
    assert_both_native_entries(&source, b"nullable integers\n");
}

#[test]
fn nullable_integer_equality_evaluates_in_order_and_snapshots_left_side() {
    assert_both_native_entries(
        r#"fun first(): Int? { println("left"); return 8 }
fun second(): Int { println("right"); return 8 }
fun missing(): Nothing? { println("absent"); return null }
fun early(): Boolean = first() == (return true)
fun main(): Unit {
    if (first() != second()) { error("present comparison") }
    if (first() == missing()) { error("absent comparison") }
    if (!early()) { error("right exit") }
    var value: Int? = 8
    if ((value) != replace(&value, 20)) { error("left value changed") }
    if (value != 20) { error("replacement lost") }
    println("snapshot")
}
"#,
        b"left\nright\nleft\nabsent\nleft\nsnapshot\n",
    );
}

#[test]
fn nullable_integer_equality_preserves_map_presence() {
    assert_both_native_entries(
        r#"fun main(): Unit {
    var map = mutableMapOf<Int, Int>()
    map.put(1, 0)
    val found = map.get(1)
    val missing = map.get(2)
    if (found != 0 || 0 != found || found == missing || missing == 0) {
        error("map presence")
    }
    if (missing != null || missing != missing) { error("both absent") }
    println("map presence")
}
"#,
        b"map presence\n",
    );
}
