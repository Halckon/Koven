use super::assert_both_native_entries;

#[test]
fn result_propagation_transfers_mutable_list_success_once() {
    assert_both_native_entries(
        r#"class Entry(val label: String) {
    deinit() { println(this.label) }
}
fun produce(ok: Boolean): Result<MutableList<Entry>, String> {
    println("produce")
    if (!ok) return Err("config error".clone())
    var values: MutableList<Entry> = mutableListOf()
    values.add(Entry("drop first"))
    values.add(Entry("drop second"))
    return Ok(values)
}
fun relay(ok: Boolean): Result<MutableList<Entry>, String> {
    val guard = Entry("drop relay")
    var values = produce(ok)?
    values.add(Entry("drop third"))
    println("relay continued")
    return Ok(values)
}
fun count(ok: Boolean): Result<Int, String> {
    val guard = Entry("drop count")
    val values = relay(ok)?
    println("count continued")
    return Ok(values.size)
}
fun report(ok: Boolean): Unit {
    val result = count(ok)
    when (result) {
        is Ok -> println("ok ${result.success}")
        is Err -> println(result.error)
    }
}
fun main(): Unit {
    report(true)
    report(false)
}
"#,
        b"produce\nrelay continued\ndrop relay\ncount continued\ndrop third\ndrop second\ndrop first\ndrop count\nok 3\nproduce\ndrop relay\ndrop count\nconfig error\n",
    );
}

#[test]
fn result_propagation_delivers_array_and_list_values() {
    assert_both_native_entries(
        r#"fun fixed(): Result<Array<Int>, Int> = Ok(arrayOf(7, 11))
fun immutable(): Result<List<Int>, Int> = Ok(listOf(13, 17))
fun sum(): Result<Int, Int> {
    val array = fixed()?
    val list = immutable()?
    return Ok(array[0] + array[1] + list[0] + list[1])
}
fun main(): Unit {
    val total = sum()
    when (total) {
        is Ok -> println("${total.success}")
        is Err -> error("unexpected error")
    }
}
"#,
        b"48\n",
    );
}

#[test]
fn result_success_field_iteration_borrows_the_owner_through_early_return() {
    assert_both_native_entries(
        r#"class Entry(val label: String, val value: Int) {
    deinit() { println("drop " + this.label) }
}
fun make(): Result<MutableList<Entry>, String> {
    var entries: MutableList<Entry> = mutableListOf()
    entries.add(Entry("first", 7))
    entries.add(Entry("second", 11))
    return Ok(entries)
}
fun search(early: Boolean): Int {
    val outer = Entry("outer", 0)
    val parsed = make()
    when (parsed) {
        is Ok -> {
            var sum = 0
            for (entry in (parsed.success)) {
                val inner = Entry("body", entry.value)
                if (early) {
                    return inner.value
                }
                sum = sum + inner.value
            }
            println("size: ${parsed.success.size}")
            return sum + outer.value
        }
        is Err -> error(parsed.error)
    }
}
fun main(): Unit {
    println("early: ${search(true)}")
    println("full: ${search(false)}")
}
"#,
        b"drop body\ndrop second\ndrop first\ndrop outer\nearly: 7\ndrop body\ndrop body\nsize: 2\ndrop second\ndrop first\ndrop outer\nfull: 18\n",
    );
}

#[test]
fn result_success_array_and_list_fields_remain_available_after_loop_exit() {
    assert_both_native_entries(
        r#"fun arrayResult(): Result<Array<Int>, String> = Ok(arrayOf(1, 2, 3))
fun listResult(): Result<List<Int>, String> = Ok(listOf(4, 5, 6))
fun sum(): Int {
    val array = arrayResult()
    val list = listResult()
    var total = 0
    when (array) {
        is Ok -> {
            for (item in array.success) {
                if (item == 1) continue
                total = total + item
            }
            total = total + array.success.size
        }
        is Err -> error(array.error)
    }
    when (list) {
        is Ok -> {
            for (item in list.success) {
                total = total + item
                break
            }
            total = total + list.success.size
        }
        is Err -> error(list.error)
    }
    return total
}
fun main(): Unit {
    println("${sum()}")
}
"#,
        b"15\n",
    );
}

#[test]
fn result_sequence_element_string_field_can_be_borrowed_before_early_return() {
    assert_both_native_entries(
        r#"class Trace(val label: String) {
    deinit() { println("drop " + this.label) }
}
value class Entry(val key: String, val trace: Trace)
fun rows(): Result<MutableList<Entry>, String> {
    var values: MutableList<Entry> = mutableListOf()
    values.add(Entry("first", Trace("first")))
    values.add(Entry("second", Trace("second")))
    return Ok(values)
}
fun printKeys(early: Boolean): Int {
    val result = rows()
    when (result) {
        is Ok -> {
            for (row in result.success) {
                println((row.key))
                if (early) { return 7 }
                println(row.key)
            }
            return result.success.size
        }
        is Err -> error(result.error)
    }
}
fun main(): Unit {
    println("early: ${printKeys(true)}")
    println("full: ${printKeys(false)}")
}
"#,
        b"first\ndrop second\ndrop first\nearly: 7\nfirst\nfirst\nsecond\nsecond\ndrop second\ndrop first\nfull: 2\n",
    );
}
