use super::assert_both_native_entries;

#[test]
fn nullable_map_with_value_keeps_checked_failure_distinct_from_missing() {
    assert_both_native_entries(
        r#"
fun visit(table: Map<Int, Int?>, key: Int): Unit {
    if (table.withValue(key, { item ->
        if (item == null) { println("null") }
        else if (item == 42) { println("42") }
        else { error("incorrect value") }
    })) { println("found") } else { println("missing") }
}
fun main(): Unit {
    var plain = mutableMapOf<Int, Int>()
    plain.put(0, 42)
    val lookedUp = plain[0]
    if (lookedUp != 42) { error("plain query") }

    var table = mutableMapOf<Int, Int?>()
    table.put(0, 2147483647.checkedPlus(1))
    table.put(1, 40.checkedPlus(2))
    table.put(2, null)
    if (!table.withValue(2, { item ->
        if (item != null) { error("null literal") }
        println("null literal")
    })) {
        error("null literal key")
    }
    table.put(2, 42)
    val source = table.consume()
    visit(source, -1)
    visit(source, 0)
    visit(source, 1)
    visit(source, 2)
}
"#,
        b"null literal\nmissing\nnull\nfound\n42\nfound\n42\nfound\n",
    );
}

#[test]
fn nullable_map_with_value_keeps_float_payloads_and_occupancy_independent() {
    assert_both_native_entries(
        r#"
fun main(): Unit {
    var plain = mutableMapOf<Int, Double>()
    plain.put(4, -0.0)
    val query = plain[4]
    if (query != 0.0 || plain[7] != null) { error("plain Double query") }

    var table = mutableMapOf<Int, Double?>()
    table.put(0, null)
    table.put(1, -0.0)
    val zero = 0.0
    table.put(2, zero / zero)
    if (table.withValue(-1, { item -> error("called for missing key") })) { error("missing key") }
    if (!table.withValue(0, { item ->
        if (item != null) { error("null payload") }
        println("null")
    })) {
        error("present null key")
    }
    if (!table.withValue(1, { item ->
        if (item == null) { error("negative zero absent") }
        if (item != 0.0 || !(1.0 / item < 0.0)) { error("negative zero lost") }
        println("negative zero")
    })) { error("negative zero key") }
    if (!table.withValue(2, { item ->
        if (item == null) { error("NaN absent") }
        if (item == item) { error("NaN lost") }
        println("NaN")
    })) { error("NaN key") }
}
"#,
        b"null\nnegative zero\nNaN\n",
    );
}
